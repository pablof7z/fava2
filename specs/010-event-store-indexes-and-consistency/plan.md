# Implementation Plan: Event Store Indexes and Consistency

- **Branch**: `010-event-store-indexes-and-consistency`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land a surgical, independently verifiable correctness and query-performance PR across `fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, and `fava-events`:

1. Add `created_at` to `event_tags`'s primary key and add `events_author_time` on `events(pubkey, created_at)` (clean version-1 schema update, zero migrations); drive single-value tag queries via `JOIN` for zero `TEMP B-TREE`; slim `records::remove` to read `(seq, created_at, tags)` only; set 5 s `busy_timeout` on writer and reader; memoize `RelayUrl` during SQLite hydration.
2. Add `StoreBackend::read_with_coordinates` (with default impl) so `EventStore::query` resolves records and all needed coordinates in one pending lock and one SQLite WAL snapshot / one memory lock, eliminating N+1 `latest()` queries while keeping the zero-coordinate `names_ids` fast path.
3. Deduplicate replaceable/addressable versions by highest `EventRank` in `EventStore::query` when `CoordinateState.latest` is `None` (covering `MemoryStoreBackend` LRU eviction), and promote accessed `Key::Coordinate` entries in `MemoryStoreBackend`.
4. Narrow `EventStore::versions` with `.identifier(&coordinate.identifier)` for non-empty addressable coordinates.
5. Normalize replaceable `a`-tag coordinates and drop non-replaceable/non-addressable kinds in `fava-events::deletion_targets`.
6. Keep `SqliteStoreBackend::is_deleted` lock-free for `:memory:` compatibility, leave `write_batch` deferred per A51, and clean up stale claims in `crates/fava-event-store/README.md` and `docs/specs/`.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, `fava-events` |
| Schema migrations | None (`docs/specs/event-store.md:176`, Constitution Principle V) |
| Public API delta | One default-implemented method `StoreBackend::read_with_coordinates` (zero breaking changes for existing mock backends; zero UniFFI changes) |
| Validation | `EXPLAIN QUERY PLAN` tests, SQLite `SQLITE_TRACE_STMT` batching tests, WAL snapshot consistency tests, `:memory:` lock-free `is_deleted` test, `MemoryStoreBackend` LRU eviction dedup test, `versions` addressable/omitted-`d` tests, `fava-events` `a`-tag normalization tests, doctests (`tools/bazelw test //crates/fava-event-store:... //crates/event-store/sqlite:... //crates/event-store/memory:... //crates/fava-events:...`) |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Upholds the user's explicit *"all version 1 until usable"* schema rule (`docs/specs/event-store.md:176`), keeps `write_batch` deferred per A51, preserves A50's cheap by-id read path, and records index/batching details in `docs/specs/event-store.md` and `docs/specs/events.md`. |
| II. One Owner per Concern | SQLite index layout, `busy_timeout`, tag deletion, and relay-string memoization stay inside `fava-event-store-sqlite`. Coordinate version selection and fallback dedup stay inside `fava-event-store`. `MemoryStoreBackend` keeps its single-LRU retention. NIP-09 `a`-tag target extraction stays inside `fava-events`. |
| III. One Way to Do a Thing | Every query still flows through `EventCache::query`; `StoreBackend::read_with_coordinates` wraps the single backend read path with coordinate state rather than inventing a second query API. `deletion_targets` matches `Event::coordinate()`'s single canonical coordinate rule. |
| IV. Build the Smallest Sound Design | One default-implemented trait method, zero new crates, zero extra secondary index on `event_tags(event_seq)`, per-read local `HashMap` instead of a new `relays` table, and keeping lock-free `deleted` in `SqliteStoreBackend` rather than adding premature Bloom-filter machinery. |
| V. Prefer Clean Breaks to Technical Debt | Updates `event_tags` PK directly in version-1 `SCHEMA` with zero migration shims or legacy readers; removes stale diagnostics/counting prose from `fava-event-store/README.md`. |

All five constitution principles pass.

## File-by-File Change Plan

### 1. `crates/fava-event-store/src/lib.rs`
- Add `StoreBackend::read_with_coordinates(&self, filters: &[FilterSnapshot], extra_coordinates: &[Coordinate]) -> Result<(Vec<EventWithRelays>, BTreeMap<Coordinate, CoordinateState>), Self::Error>` with default implementation (`lib.rs:35-37`).
- Add helper `apply_pending_coordinate_ops(state: &mut CoordinateState, ops: &[(u64, CoordinateOp)])` shared by `EventStore::latest` and `EventStore::query` (`lib.rs:482-510`).
- In `EventStore::query` (`lib.rs:378-480`):
  - Keep `names_ids(&filters)` on the existing `self.stored(&filters)` zero-coordinate path.
  - For non-ID queries, snapshot both `pending.records` and `pending.coordinates` in one `self.pending.lock()`, extract `extra_coordinates` from matching pending records, call `self.backend.read_with_coordinates(&filters, &extra_coordinates)`, merge pending records, drop/delete expired records, and overlay `pending.coordinates` onto `current`.
  - After sorting `records` newest-first, compute `fallback_latest: BTreeMap<Coordinate, EventId>` for coordinates where `current[&coordinate].latest.is_none()` (first occurrence in sorted `records` wins).
  - Use `state.latest.map(|rank| rank.id).or_else(|| fallback_latest.get(&coordinate).copied())` in the version-selection predicate (`lib.rs:463-472`) so at most one version per coordinate is ever admitted.
- In `EventStore::versions` (`lib.rs:512-528`):
  - Import `is_addressable` from `fava_primitives`.
  - Chain `.identifier(&coordinate.identifier)` when `is_addressable(coordinate.kind) && !coordinate.identifier.is_empty()`.

### 2. `crates/event-store/sqlite/src/lib.rs`
- Update `SCHEMA` (`lib.rs:20-60`):
  - Add `CREATE INDEX IF NOT EXISTS events_author_time ON events(pubkey, created_at);`.
  - Add `created_at BLOB NOT NULL` to `event_tags` and update PK to `PRIMARY KEY(name, value, created_at, event_seq) WITHOUT ROWID`.
- In `SqliteStoreBackend::open` (`lib.rs:99-140`):
  - Set `connection.busy_timeout(Duration::from_secs(5))?;` before `PRAGMA journal_mode = WAL`.
  - Set `reader.busy_timeout(Duration::from_secs(5))?;` after opening the WAL read-only connection.
  - Keep `deleted: Arc<RwLock<HashSet<(EventId, PublicKey)>>>` and `is_deleted` (`lib.rs:95, 109-124, 237-245, 336-342`) unchanged so `ordinary_deletion_check_does_not_acquire_the_database_connection` (`lib.rs:689-698`) stays lock-free.
- Add `latest_many(connection: &Connection, coordinates: &[Coordinate]) -> Result<BTreeMap<Coordinate, CoordinateState>, SqliteStoreError>` using chunked row-value `WHERE (kind, pubkey, identifier) IN (VALUES (?, ?, ?), ...)` respecting `SQLITE_LIMIT_VARIABLE_NUMBER / 3`.
- Implement `StoreBackend::read_with_coordinates` on `SqliteStoreBackend` inside a single `self.reader.lock()` and single `connection.transaction()`.

### 3. `crates/event-store/sqlite/src/records.rs`
- In `write` (`records.rs:33-38`): insert `values::timestamp(event.created_at)` into `event_tags (name, value, created_at, event_seq)`.
- In `query` (`records.rs:118-183`):
  - When `filter.ids.is_none()` and `filter.generic_tags` contains a single-value tag (and the filter is not already a single-author + single-kind or single-author query without tags), drive `FROM event_tags JOIN events ON events.seq = event_tags.event_seq` with `event_tags.name = ? AND event_tags.value = ?`, push `since`/`until` onto `event_tags.created_at`, keep any remaining `events.*` and extra tag conditions in `WHERE`, and emit `ORDER BY event_tags.created_at DESC, event_tags.event_seq DESC LIMIT ?`.
  - Otherwise keep `FROM events` with `events_author_time`, `events_author_kind_time`, `events_kind_time`, or `events_time` serving `ORDER BY created_at DESC, seq DESC LIMIT ?`.
- In `remove` (`records.rs:261-281`):
  - Query `SELECT seq, created_at, tags FROM events WHERE id = ?1` (no `content`, `sig`, `pubkey`, or `kind`).
  - Parse `Tags`, collect distinct `(letter, value)` via `tag.single_letter_tag()` and `tag.content()`, and delete from `event_tags WHERE name = ?1 AND value = ?2 AND created_at = ?3 AND event_seq = ?4`.
- In `read` / `hydrate` (`records.rs:89-92, 283-311`):
  - Maintain a `HashMap<String, RelayUrl>` local to `read()` and pass `&mut relay_cache` into `hydrate()`. Look up `row.get_ref(1)?.as_str()?` before calling `RelayUrl::parse`.
- Extend tests (`records.rs:525-635`):
  - Add `FilterSnapshot::new().author(author).limit(2)` (`events_author_time`, no `TEMP B-TREE`) and `FilterSnapshot::new().hashtag("rust").limit(2)` (`event_tags USING PRIMARY KEY`, no `TEMP B-TREE`) to `limited_reads_return_the_newest_and_use_time_indexes`.
  - Verify tag + `since`/`until` + `kind` combinations against `matches_filter`.
  - Verify `read_with_coordinates` executes O(1) SQL `SELECT` statements over 80 distinct replaceable coordinates via `SQLITE_TRACE_STMT`.

### 4. `crates/event-store/memory/src/lib.rs`
- Override `StoreBackend::read_with_coordinates` on `MemoryStoreBackend` to execute the record read and `Key::Coordinate` lookups under a single `self.entries.lock()`, promoting both `Key::Record` and `Key::Coordinate` in the `LruCache`.
- Add test in `crates/fava-event-store` / `crates/event-store/memory` verifying that forcing `Key::Coordinate(C)` eviction while retaining two versions of `C` still returns only the highest-ranked version (and never promotes a superseded version when the winner is excluded by `admitted_relays`).

### 5. `crates/fava-events/src/lib.rs`
- In `deletion_targets` (`lib.rs:446-466`):
  - Normalize replaceable kinds (`is_replaceable(c.kind)`) by clearing `c.identifier`.
  - Keep addressable kinds (`is_addressable(c.kind)`) unchanged.
  - Drop regular and ephemeral kinds.
  - Deduplicate normalized coordinate targets within the deletion event.
- Add unit tests covering `["a", "0:<pk>:stray"]`, `["a", "10002:<pk>:foo"]`, `["a", "30023:<pk>:slug"]`, `["a", "30023:<pk>:"]`, `["a", "1:<pk>:bad"]`, and `["a", "20000:<pk>:bad"]`.

### 6. Documentation Updates
- `crates/fava-event-store/README.md`:
  - Line 10: remove *"and diagnostics"*.
  - Lines 60–62: update evicted-pointer rule to *"When no current pointer is retained, only the newest matching version newer than the cutoff is eligible."* and remove *"and is counted"*.
- `crates/event-store/sqlite/README.md`:
  - Lines 68–70: note that author-only and single-value tag queries also stream from indexes without a sort.
- `docs/specs/event-store.md`: update A49/A50 notes for `events_author_time`, `event_tags` `created_at` PK, batched `read_with_coordinates`, and LRU fallback coordinate dedup.
- `docs/specs/events.md`: note `deletion_targets` replaceable `a`-tag normalization and kind filtering.
