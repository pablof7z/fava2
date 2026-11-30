# Research & Design Decisions: Event Store Indexes and Consistency

## 1. SQLite Tag and Author-Only Indexes Without Schema Migrations

- **Baseline code verified**:
  - `crates/event-store/sqlite/src/lib.rs:32-40`: existing indexes are `events_author_kind_time(pubkey, kind, created_at)`, `events_kind_time(kind, created_at)`, and `events_time(created_at)`; `event_tags` has `PRIMARY KEY(name, value, event_seq) WITHOUT ROWID`.
  - `crates/event-store/sqlite/src/records.rs:163-181`: tag filters compile to `seq IN (SELECT event_seq FROM event_tags WHERE name = ? AND value IN (...)) ... ORDER BY created_at DESC, seq DESC LIMIT ?`.
  - `crates/event-store/sqlite/src/records.rs:606-634`: `EXPLAIN QUERY PLAN` tests only cover global, kind-only, and author+kind limited queries.
- **Decision**:
  1. Add `CREATE INDEX IF NOT EXISTS events_author_time ON events(pubkey, created_at);` to `SCHEMA`.
  2. Change `event_tags` in `SCHEMA` to carry `created_at BLOB NOT NULL` with `PRIMARY KEY(name, value, created_at, event_seq) WITHOUT ROWID`.
  3. When a `FilterSnapshot` has no `ids`, no `authors`/`kinds` single-key index that already dominates (specifically, when `ids` is absent and at least one generic tag has a single value—or when driving a limited tag query where `authors` is absent or multi-valued), compile the SQL as:
     ```sql
     SELECT events.seq, events.id, events.pubkey, events.created_at, events.kind, events.content, events.sig, events.tags
     FROM event_tags
     JOIN events ON events.seq = event_tags.event_seq
     WHERE event_tags.name = ? AND event_tags.value = ?
       [AND event_tags.created_at >= ?]
       [AND event_tags.created_at <= ?]
       [AND events.pubkey IN (...)]
       [AND events.kind IN (...)]
       [AND remaining tag conditions]
     ORDER BY event_tags.created_at DESC, event_tags.event_seq DESC
     LIMIT ?
     ```
  4. **Zero schema migration code**: `docs/specs/event-store.md:176` records the user's standing rule (*"no more schema versions -- it's all version 1 until any of this crap is usable"*) and Constitution Principle V forbids compatibility shims and migrations for superseded `fava2` layouts.
- **Why `JOIN` instead of `seq IN (SELECT ...)`**:
  - In SQLite, `WHERE seq IN (SELECT event_seq FROM event_tags ...)` materializes the subquery into an ephemeral set, probes `events` by `seq`, and still emits `USE TEMP B-TREE FOR ORDER BY` even when `event_tags` contains `created_at`.
  - Driving from `event_tags JOIN events ON events.seq = event_tags.event_seq` with `ORDER BY event_tags.created_at DESC, event_tags.event_seq DESC` walks the `WITHOUT ROWID` primary key backwards and stops after `LIMIT` matching rows—zero `TEMP B-TREE`, and `since`/`until` push directly into the `event_tags` range scan.
  - Because `(name, value, event_seq)` is unique per event (each event has a fixed `created_at`), joining on one `(name, value)` never duplicates an `events` row.
  - Multi-value tags (`value IN (v1, v2)`) or additional tag letters keep the existing `events.seq IN (SELECT event_seq FROM event_tags WHERE name = ? AND value IN (...))` predicate so filter conjunction semantics stay exact.
- **Impact on `records::remove` (`crates/event-store/sqlite/src/records.rs:261-281`)**:
  - Previously `records::remove` ran `SELECT {EVENT_COLUMNS} FROM events WHERE id = ?1` and parsed a full `Event` (allocating `content`, `pubkey`, `sig`, etc.) only to iterate `PreparedEvent::new(&event).tag_values()`.
  - With `created_at` in `event_tags`'s PK, `records::remove` queries only `SELECT seq, created_at, tags FROM events WHERE id = ?1`, deserializes `tags: Tags`, deduplicates `(letter, value)` pairs via `tag.single_letter_tag()` and `tag.content()`, deletes from `event_tags WHERE name = ?1 AND value = ?2 AND created_at = ?3 AND event_seq = ?4` (exact PK point deletes), and deletes `FROM events WHERE seq = ?1` (cascading `event_relays`).
  - Alternative considered: adding a secondary `INDEX event_tags_seq ON event_tags(event_seq)`. Rejected because it doubles `event_tags` write amplification and index size on every insert just to simplify rare deletes.

## 2. `PRAGMA busy_timeout` on Writer and Reader Connections

- **Baseline code verified**: `crates/event-store/sqlite/src/lib.rs:101-133` configures `journal_mode = WAL`, `synchronous = NORMAL`, and `foreign_keys = ON`, with no `busy_timeout` on either `connection` or `reader`.
- **Decision**: Call `connection.busy_timeout(Duration::from_secs(5))?` immediately after `Connection::open(path)?` (before `PRAGMA journal_mode = WAL`) and `reader.busy_timeout(Duration::from_secs(5))?` immediately after opening the WAL read-only connection.
- **Rationale**: Prevents spurious `SQLITE_BUSY` errors when a second process, test fixture, or WAL checkpoint briefly holds a write lock while opening or reading the database.

## 3. Batched Single-Snapshot Coordinate Lookups (`read_with_coordinates` + `latest_many`)

- **Baseline code verified**:
  - `crates/fava-event-store/src/lib.rs:419-433`: `EventStore::query` loops over every distinct `record.event.coordinate()` when `!names_ids(&filters)` and calls `self.latest(&coordinate)`.
  - Each `self.latest` locks `self.pending`, locks `SqliteStoreBackend.reader`, and runs an autocommit `SELECT` outside `records::read`'s transaction (`crates/event-store/sqlite/src/lib.rs:143-175, 320-334`).
- **Decision**:
  - Extend `StoreBackend` (`crates/fava-event-store/src/lib.rs:17-42`) with one default-implemented method:
    ```rust
    fn read_with_coordinates(
        &self,
        filters: &[FilterSnapshot],
        extra_coordinates: &[Coordinate],
    ) -> Result<(Vec<EventWithRelays>, BTreeMap<Coordinate, CoordinateState>), Self::Error>
    ```
    whose default implementation calls `self.read(filters)` and `self.latest(coord)` for every distinct coordinate in the returned records plus `extra_coordinates`.
  - Override `read_with_coordinates` in `SqliteStoreBackend` to lock `self.reader` once, start one read transaction, run `records::read(&transaction, filters)`, collect the union of `record.event.coordinate()` and `extra_coordinates`, and resolve them via an internal `latest_many(&transaction, &coordinates)` helper inside that same transaction.
  - Override `read_with_coordinates` in `MemoryStoreBackend` to lock `self.entries` once, run the read, and look up all needed `Key::Coordinate` entries under the same lock (automatically promoting them in the LRU).
  - In `EventStore::query`:
    - When `names_ids(&filters)` is true: keep the existing `self.stored(&filters)` path that calls `self.backend.read(&filters)` and performs zero coordinate lookups (`docs/specs/event-store.md` A50).
    - When `names_ids(&filters)` is false: acquire `self.pending.lock()` **once** to snapshot matching `pending.records` and all relevant `pending.coordinates` ops; collect `extra_coordinates` from matching `Some(record)` entries in `pending.records`; call `self.backend.read_with_coordinates(&filters, &extra_coordinates)` once; merge pending records and apply pending `CoordinateOp`s to every coordinate in `current`.
- **SQL shape for `latest_many` in `SqliteStoreBackend`**:
  - Inside the open read transaction, prepare once via `transaction.prepare_cached("SELECT latest_id, latest_at, deleted_before FROM coordinates WHERE kind = ?1 AND pubkey = ?2 AND identifier = ?3")` — or chunked row-value `WHERE (kind, pubkey, identifier) IN (VALUES (?, ?, ?), ...)` respecting `SQLITE_LIMIT_VARIABLE_NUMBER / 3`.
  - Using chunked `WHERE (kind, pubkey, identifier) IN (VALUES (?, ?, ?), ...)` executes **one** SQL `SELECT` statement per chunk (at most 1 statement for <= 333 coordinates on standard SQLite's 999+ limit, or <= 10,922 on SQLite 3.32+'s 32,766 limit) directly against `coordinates`'s `WITHOUT ROWID` primary key, making statement-count tests (`SQLITE_TRACE_STMT`) prove O(1) SQL statements cleanly.
- **Why `extra_coordinates` matters**:
  - Suppose a replaceable event `v2` is currently only in `pending.records` (not yet flushed to SQLite), while its coordinate `C` already has a persisted `deleted_before` cutoff in `coordinates` (and zero event rows in `events`). Passing `C` in `extra_coordinates` ensures `read_with_coordinates` loads `C`'s cutoff in the exact same transaction without a fallback `self.latest(&C)` round-trip.
- **Why default impl on `StoreBackend`**:
  - All three test mock backends (`crates/fava-event-store/tests/support/mod.rs:20`, `crates/fava-observations/src/tests/ingestion.rs:94`, `crates/fava/tests/scoped_sdk.rs:86`) continue compiling with zero boilerplate while `Gated` can forward `read_with_coordinates` to `self.backend` if desired.

## 4. `MemoryStoreBackend` LRU Eviction Duplicate Replaceable Prevention

- **Baseline code verified**:
  - `crates/event-store/memory/src/lib.rs:14-30, 162-166`: `Key::Record(EventId)` and `Key::Coordinate(Coordinate)` share one `LruCache`, and `read()` only promotes `Key::Record(record.id())`.
  - `crates/fava-event-store/src/lib.rs:463-472`: when `state.latest` is `None`, `state.latest.as_ref().is_none_or(|rank| rank.id == record.id())` returns `true` for every stored version of that coordinate.
  - `crates/fava-event-store/README.md:60` currently documents that loose behavior.
- **Decision**:
  1. In `EventStore::query`, after merging pending records and dropping expired events, compute a fallback winning `EventId` per coordinate for any coordinate whose `CoordinateState.latest` is `None`: pick the record with the highest `EventRank` (`created_at` descending, then `id` ascending—matching `EventRank::newer_than` and `records`'s sort order).
  2. When filtering non-ID filters, require `record.id() == winner_id` (where `winner_id` is `state.latest.map(|r| r.id)` if `Some`, otherwise the derived highest-ranked loaded record's ID) AND `state.deleted_before.is_none_or(|at| record.event.created_at > at)`.
  3. Because `MemoryStoreBackend::read_with_coordinates` calls `entries.get(&Key::Coordinate(coord))` under the same lock, hot coordinate pointers are also promoted alongside their hot records in the LRU.
  4. Update `crates/fava-event-store/README.md:60` to state that when no current pointer is retained, only the newest matching version newer than the cutoff is eligible.
- **Why compute the winner globally before `admitted_relays` filtering**:
  - Honors `docs/specs/event-store.md` A53 (replacement is global across the cache; an older superseded version on relay A must not resurface just because the newer version was seen only on relay B).

## 5. `EventStore::versions` Addressable Identifier Narrowing

- **Baseline code verified**:
  - `crates/fava-event-store/src/lib.rs:512-519` queries `FilterSnapshot::new().kind(coordinate.kind).author(coordinate.public_key)` and filters by `record.event.coordinate().as_ref() == Some(coordinate)` in Rust.
  - `crates/fava-primitives/src/lib.rs:58-72`: `Event::coordinate()` returns `identifier: mapping::identifier(self).unwrap_or_default()` for addressable kinds (`30000..=39999`), and `identifier: String::new()` for replaceable kinds (`0`, `3`, `10000..=19999`).
- **Decision**: Chain `.identifier(&coordinate.identifier)` when `is_addressable(coordinate.kind) && !coordinate.identifier.is_empty()`.
- **Why skip empty `identifier`**: An addressable event with no `d` tag at all has `coordinate.identifier == ""` but no `("d", "")` row in `event_tags`. Leaving `.identifier(...)` unset when `identifier.is_empty()` guarantees omitted-`d` addressable events are never missed.

## 6. `fava-events::deletion_targets` Replaceable Normalization & Kind Filtering

- **Baseline code verified**:
  - `crates/fava-events/src/lib.rs:446-466`: maps every `a` tag whose `coordinate.public_key == event.pubkey` directly into `DeletionTarget::Coordinate`.
  - `crates/fava-primitives/src/coordinate.rs:52-63`: `Coordinate::from_str` accepts any `<u16>:<pubkey>:<identifier>` without checking kind class or clearing `identifier` on replaceable kinds.
- **Decision**: In `fava-events::deletion_targets`:
  - If `is_replaceable(coordinate.kind)`: clear `coordinate.identifier` (`String::new()`).
  - If `is_addressable(coordinate.kind)`: keep `coordinate` as parsed.
  - Otherwise (regular or ephemeral kind): drop it (`filter_map` returns `None`).
  - Deduplicate normalized coordinate targets within one deletion event (e.g., via `BTreeSet` or `.dedup()`).
- **Rationale**: Ensures every `DeletionTarget::Coordinate` written to `coordinates` matches `Event::coordinate()`'s exact domain, closing the silent deletion miss on `["a", "0:<pk>:stray"]` and preventing bogus rows from `["a", "1:<pk>:foo"]`.

## 7. `RelayUrl` Memoization During SQLite Hydration

- **Baseline code verified**: `crates/event-store/sqlite/src/records.rs:283-311` calls `RelayUrl::parse(&relay)` on every row of `event_relays` in `hydrate()`.
- **Decision**: Pass a `&mut HashMap<String, RelayUrl>` local to `records::read` into each `hydrate()` chunk, reading `row.get_ref(1)?.as_str()?` so cache hits perform zero `String` allocations and zero `url::Url::parse` calls.
- **Alternatives considered**: Adding a normalized `relays(relay_id, url)` table. Rejected for `010` because per-read memoization eliminates ~95%+ of parse overhead with zero extra table, zero join, and minimal diff.

## 8. Explicit Deferrals & Guardrails Preserved

- **Lock-free `SqliteStoreBackend::is_deleted` (`sqlite/src/lib.rs:95, 336-342, 689-698`)**:
  - `ordinary_deletion_check_does_not_acquire_the_database_connection` locks `backend.connection` on an `:memory:` DB (where `reader == connection`) and asserts `backend.is_deleted(...)` returns `Ok(false)` without deadlocking.
  - Keep `deleted: Arc<RwLock<HashSet<(EventId, PublicKey)>>>` untouched in `010`. If disk-backed `deleted_ids` is ever introduced later for huge deletion sets, it must retain an in-memory negative fast path (such as `AtomicBool` or a fixed-size Bloom filter) so ordinary non-deleted checks still never lock `connection`/`reader`.
- **Burst write batching (`write_batch`)**: Remains deferred per `docs/specs/event-store.md:975-985` (A51) until a capture or `fava-delivery-bench` run saturates the single-commit writer.
- **Cold NIP-40 `expires_at` background sweeper**: Kept out of `010` to keep the schema and behavioral diff minimal; `docs/specs/event-store.md` A49 read-time deletion remains unchanged.
- **Stale README cleanup**: Remove *"and diagnostics"* (`crates/fava-event-store/README.md:10`) and *"and is counted"* (`README.md:61-62`), which became stale when `EventStoreStatus` was removed in `3daa4fca`.
