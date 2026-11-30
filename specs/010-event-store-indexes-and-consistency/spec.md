# Feature Specification: Event Store Indexes and Consistency

- **Feature Branch**: `010-event-store-indexes-and-consistency`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Input**: [NMP vs `fava2` Audit](../../docs/notes/nmp-audit/README.md) (Plan `010` & Part 4 item 20)

## Problem & Goal

`fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, and `fava-events` already own a lean split-owner caching and storage model, but six concrete correctness and scaling defects remain across query indexing, coordinate lookup batching, LRU eviction, addressable version scans, NIP-09 `a`-tag target normalization, and SQLite operational hygiene:

1. **Unindexed tag and author-only ordering in `fava-event-store-sqlite`**: `event_tags` lacks `created_at` in its primary key and `events` lacks an `(pubkey, created_at)` index, so limited tag queries (`#e`, `#p`, `#h`, `#t`, `#d`) and author-only queries (`authors: [...]`) scan all matching rows and sort via `TEMP B-TREE` instead of streaming in `created_at DESC` order. In addition, `records::remove` hydrates a full `Event` (including `content` and `sig`) just to extract tags, `hydrate()` calls `RelayUrl::parse` for every row of `event_relays`, and neither SQLite connection sets `PRAGMA busy_timeout`.
2. **N+1 coordinate lookups in `fava-event-store` (`EventStore::query`)**: For every distinct replaceable or addressable coordinate in a query result, `EventStore::query` takes `self.pending.lock()`, takes `SqliteStoreBackend.reader.lock()`, and runs an autocommit `SELECT` outside `records::read`'s transaction—causing N+1 lock/query overhead and cross-transaction read skew.
3. **Duplicate replaceable versions after LRU eviction in `fava-event-store-memory`**: `Key::Record` and `Key::Coordinate` share one `LruCache`, and `read()` promotes only `Key::Record`. Once `Key::Coordinate(C)` evicts while two versions of `C` remain cached, `EventStore::query`'s `state.latest.is_none_or(...)` admits both versions.
4. **Full author+kind scans in `EventStore::versions`**: `EventStore::versions` queries `(kind, author)` without `.identifier(...)` even for addressable coordinates with a non-empty `d` tag, scanning every addressable event of that kind by that author in Rust.
5. **Unnormalized replaceable and invalid-kind `a` tags in `fava-events::deletion_targets`**: `Coordinate::from_str` accepts any `<u16>:<pubkey>:<identifier>` verbatim while `Event::coordinate()` forces an empty identifier for replaceable kinds and returns `None` for regular and ephemeral kinds. A kind-5 deletion with `["a", "0:<pk>:foo"]` writes an unreachable cutoff row, and `["a", "1:<pk>:foo"]` writes garbage rows into `coordinates`.
6. **Stale documentation in `fava-event-store/README.md`**: Lines 10 and 61–62 still mention removed `EventStoreStatus` diagnostics and read-failure counting (`3daa4fca`), and line 60 describes the loose multi-version eviction behavior being fixed here.

This plan fixes all six items in one pragmatically small, independently landable change with **zero schema migrations** (clean version-1 SQLite schema update per `docs/specs/event-store.md` and Constitution Principle V), while **preserving** the lock-free `is_deleted()` fast path required by `:memory:` SQLite databases and keeping burst write batching deferred per `docs/specs/event-store.md` A51.

## User Scenarios & Testing

### User Story 1 — Stream Tag and Author-Only Queries in Time Order Without Temporary Sorts (Priority: P1)

An app queries recent notes by a single author (`authors: [alice], limit: 50`), recent group messages (`#h: ["pizza"], limit: 50`), or recent replies (`#e: [root_id], limit: 50`) against a `fava-event-store-sqlite` cache holding tens of thousands of events, and gets the newest matches without SQLite scanning all matching rows into a `TEMP B-TREE`.

**Why this priority**: Tag queries (`#h`, `#e`, `#p`, `#t`, `#d`) and author-only timeline queries are the dominant read patterns in every Nostr client.

**Independent Test**: Populate `SqliteStoreBackend` with events spanning multiple authors, kinds, timestamps, and tags; verify both exact returned event sets and `EXPLAIN QUERY PLAN` output confirming zero `TEMP B-TREE` and zero `SCAN events` for single-author and single-value tag limited queries.

**Acceptance Scenarios**:

1. **Given** a `SqliteStoreBackend` with events across multiple authors and timestamps, **When** `read` runs a limited single-author query (`FilterSnapshot::new().author(a).limit(N)`), **Then** it returns the `N` newest events by `a` and `EXPLAIN QUERY PLAN` uses `events_author_time` with no `TEMP B-TREE`.
2. **Given** a `SqliteStoreBackend` with tagged events across timestamps, **When** `read` runs a limited single-value tag query (for example `#t: ["rust"], limit: N` or `#h: ["pizza"], limit: N`, with or without `since`/`until`), **Then** it returns the `N` newest matching events and `EXPLAIN QUERY PLAN` searches `event_tags USING PRIMARY KEY` with no `TEMP B-TREE`.
3. **Given** a `SqliteStoreBackend` with a stored event carrying large `content` and multiple tags, **When** `records::remove` deletes the event by ID, **Then** its rows in `events`, `event_tags`, and `event_relays` are all removed without reading `content` or `sig`.
4. **Given** a file-backed `SqliteStoreBackend` opened while another connection briefly holds a write lock, **When** `open`, `write`, or `read` runs, **Then** both writer and reader connections wait up to `busy_timeout` instead of failing immediately with `SQLITE_BUSY`.
5. **Given** a multi-event read returning hundreds of events associated with a small set of relays, **When** `hydrate` loads `event_relays`, **Then** each distinct relay string is parsed into `RelayUrl` at most once per `read` call.

---

### User Story 2 — Single-Snapshot Batched Coordinate Lookups in `EventStore::query` (Priority: P1)

An app queries hundreds of replaceable or addressable events (for example 500 kind-0 profiles or 500 kind-30023 articles). `EventStore::query` resolves all coordinate states in one batched backend read and one pending-overlay lock instead of issuing N separate queries outside the read transaction.

**Why this priority**: Eliminates both N+1 SQLite query/mutex overhead on every profile/metadata/list query and cross-transaction read skew between `events` and `coordinates`.

**Independent Test**: Populate `SqliteStoreBackend` with 80 distinct kind-0 profiles (each with 2 versions) plus pending unflushed replaceable updates, enable SQLite statement tracing, call `EventStore::query`, and verify exact current-version selection with O(1) SQL `SELECT` statements (independent of coordinate count) and consistent WAL snapshot visibility.

**Acceptance Scenarios**:

1. **Given** an `EventStore<SqliteStoreBackend>` storing 80 authors' kind-0 events (two versions each), **When** `query` runs `FilterSnapshot::new().kind(KIND_METADATA)`, **Then** only the 80 newest versions are returned and SQLite runs a single batched coordinate lookup inside the same read transaction rather than 80 separate queries.
2. **Given** an `EventStore<SqliteStoreBackend>` where a replaceable event `v2` is still unflushed in `pending` and its coordinate `C` already has a persisted `deleted_before` cutoff in SQLite (with no event row in SQLite), **When** `query` runs for `C`, **Then** the batched coordinate lookup includes `C` and respects the persisted `deleted_before` cutoff.
3. **Given** a query where every filter names `ids`, **When** `query` runs, **Then** zero coordinate queries are executed (preserving `docs/specs/event-store.md` A50).
4. **Given** a `SqliteStoreBackend` opened on `:memory:`, **When** `backend.connection` is locked and `backend.is_deleted(id, author)` is called, **Then** `is_deleted` succeeds without acquiring `connection` or `reader` (preserving `ordinary_deletion_check_does_not_acquire_the_database_connection`).

---

### User Story 3 — Deduplicate Replaceable Versions After Memory LRU Eviction (Priority: P1)

An app using `EventStore<MemoryStoreBackend>` fills the LRU enough to evict `Key::Coordinate(C)` while two versions (`v1` and `v2`) of replaceable or addressable coordinate `C` remain in memory. A non-ID query returns only the newest version `v2`, never both `v1` and `v2`.

**Why this priority**: Returning two versions of the same replaceable coordinate from a single query breaks callers' expectations of NIP-01 replacement semantics.

**Independent Test**: Construct a small-capacity `MemoryStoreBackend`, insert two versions of coordinate `C`, force `Key::Coordinate(C)` eviction while keeping both `Key::Record` entries, call `EventStore::query`, and verify only the higher-ranked version is returned (and zero versions if both are at or before a retained cutoff).

**Acceptance Scenarios**:

1. **Given** `MemoryStoreBackend` holding `v1` and `v2` for coordinate `C` with `Key::Coordinate(C)` evicted, **When** `EventStore::query` runs a non-ID filter matching `C`, **Then** only the version with the higher `EventRank` (`created_at` descending, then `id` ascending) is returned.
2. **Given** `MemoryStoreBackend` holding `v1` (seen on relay A) and `v2` (newer, seen only on relay B) with `Key::Coordinate(C)` evicted, **When** `EventStore::query` runs with `admitted_relays = Some({A})`, **Then** `v1` is not promoted as a fallback because `v2` supersedes it globally.
3. **Given** a filter naming `v1.id` explicitly by ID, **When** `EventStore::query` runs, **Then** `v1` is still returned verbatim.

---

### User Story 4 — Narrow `EventStore::versions` and Normalize NIP-09 `a`-Tag Deletion Targets (Priority: P2)

`EventStore::versions` narrows addressable lookups by `d` tag when `identifier` is non-empty, and `fava-events::deletion_targets` normalizes replaceable `a`-tag coordinates and drops regular/ephemeral `a`-tag kinds so stored `coordinates` cutoffs always match `Event::coordinate()`.

**Why this priority**: Prevents O(all addressable events of author+kind) scans during unconfirmed-publication stop/restore and prevents silent NIP-09 coordinate-deletion misses and `coordinates` table pollution.

**Independent Test**:
1. Store multiple addressable events of the same `(author, kind)` with distinct `d` identifiers plus one with an omitted `d` tag; verify `EventStore::versions` uses `#d` for non-empty identifiers and still finds omitted-`d` events for empty identifiers.
2. Submit kind-5 deletions carrying `["a", "0:<pk>:stray"]`, `["a", "30023:<pk>:slug"]`, `["a", "30023:<pk>:"]`, `["a", "1:<pk>:bad"]`, and `["a", "20000:<pk>:bad"]` through `fava-events`; verify replaceable `a` tags apply to `Coordinate { kind: 0, public_key, identifier: "" }`, addressable `a` tags keep their exact identifier, and regular/ephemeral `a` tags produce zero `DeletionTarget::Coordinate` entries.

**Acceptance Scenarios**:

1. **Given** an author with 50 addressable kind-30023 articles having distinct `d` tags, **When** `EventStore::versions(&coord)` is called for `d = "target"`, **Then** `stored` receives a filter with `.identifier("target")` and returns only the versions of `"target"`.
2. **Given** an addressable event of kind `30023` with no `d` tag at all (`identifier == ""`), **When** `EventStore::versions(&Coordinate::new(30023, author))` is called, **Then** `.identifier("")` is NOT added to the filter and the omitted-`d` event is still returned.
3. **Given** a kind-5 deletion by `alice` containing `["a", "0:<alice>:ignored"]`, **When** `fava-events` processes it, **Then** `alice`'s kind-0 profile at or before the deletion's `created_at` is deleted and the cutoff is recorded under `Coordinate { kind: 0, public_key: alice, identifier: "" }`.
4. **Given** a kind-5 deletion by `alice` containing `["a", "1:<alice>:foo"]` or `["a", "20000:<alice>:bar"]`, **When** `fava-events` processes it, **Then** no `DeletionTarget::Coordinate` is produced and no bogus row is written to `coordinates`.

---

### Edge Cases

- **Multi-value or multi-tag filters in SQLite**: When a filter has multiple values in one tag (`#t: ["rust", "nostr"]`) or multiple tag letters (`#x: ["a"], #y: ["b"]`), queries must return the exact same set of events as `matches_filter` (deduplicated per event ID across joins/subqueries), falling back gracefully when no single-value tag drives the order.
- **Addressable events with omitted `d` tag**: `EventStore::versions` must NOT attach `.identifier("")` when `coordinate.identifier.is_empty()`, because omitted-`d` events have no `("d", "")` row in `event_tags`.
- **Same-timestamp ties in `event_tags`**: `event_tags` primary key `(name, value, created_at, event_seq)` orders by `(created_at DESC, event_seq DESC)`, matching `events`'s `ORDER BY created_at DESC, seq DESC` tie-breaking in `StoreBackend::read`.
- **Duplicate `a` tags after replaceable normalization**: If a single kind-5 deletion contains both `["a", "0:<pk>:"]` and `["a", "0:<pk>:extra"]`, both normalize to the same coordinate without duplicating cutoffs.
- **Empty `extra_coordinates` or empty result set in batched coordinate lookup**: Zero SQL queries issued against `coordinates` when no replaceable/addressable coordinates need resolution.
- **SQLite variable limit (`SQLITE_LIMIT_VARIABLE_NUMBER`)**: Batched coordinate lookups and hydration chunks must respect `connection.limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER)` when a single query returns hundreds or thousands of distinct coordinates.
- **`:memory:` SQLite shared connection**: `is_deleted()` must never touch `connection` or `reader`, preserving `ordinary_deletion_check_does_not_acquire_the_database_connection`.
- **Existing SQLite files from before this change**: No migration code or schema version checks are added (`docs/specs/event-store.md:176`: *"it's all version 1 until any of this crap is usable"*).

## Requirements

### Functional Requirements

- **FR-001**: Update `fava-event-store-sqlite`'s version-1 `SCHEMA` (with zero schema migration machinery) to add `created_at BLOB NOT NULL` to `event_tags` with `PRIMARY KEY(name, value, created_at, event_seq) WITHOUT ROWID`, and add `CREATE INDEX IF NOT EXISTS events_author_time ON events(pubkey, created_at)`.
- **FR-002**: Compile single-value tag queries in `fava-event-store-sqlite` to drive from `event_tags` joined to `events` on `events.seq = event_tags.event_seq` ordered by `event_tags.created_at DESC, event_tags.event_seq DESC` so single-value tag queries and single-author queries stream in time order with zero `TEMP B-TREE`.
- **FR-003**: Update `records::remove` in `fava-event-store-sqlite` to query only `(seq, created_at, tags)` instead of all `EVENT_COLUMNS`, deleting `event_tags` entries by full primary key without hydrating `Event`, `content`, or `sig`.
- **FR-004**: Configure `PRAGMA busy_timeout` (5 seconds via `Connection::busy_timeout`) on both `connection` and `reader` in `SqliteStoreBackend::open` before issuing `PRAGMA journal_mode = WAL`.
- **FR-005**: Memoize `RelayUrl::parse` across rows within a `records::read` call in `fava-event-store-sqlite` so each distinct relay string in `event_relays` is parsed once per read.
- **FR-006**: Add batched coordinate retrieval to `StoreBackend` (`latest_many` and/or `read_with_coordinates` with default implementations so existing backends require no boilerplate) and use it in `EventStore::query` so all needed coordinates (including coordinates of matching pending-only events) are resolved in one pending lock and one SQLite WAL read transaction / one `MemoryStoreBackend` lock, while preserving zero coordinate lookups when `names_ids(&filters)` is true.
- **FR-007**: Deduplicate replaceable and addressable events by coordinate in `EventStore::query` when `state.latest` is `None` (selecting only the highest `EventRank` among loaded non-expired versions), and ensure `MemoryStoreBackend` promotes accessed `Key::Coordinate` entries on read.
- **FR-008**: Narrow `EventStore::versions` by chaining `.identifier(&coordinate.identifier)` when `is_addressable(coordinate.kind) && !coordinate.identifier.is_empty()`.
- **FR-009**: Update `fava-events::deletion_targets` to clear `coordinate.identifier` for `is_replaceable(coordinate.kind)`, preserve `coordinate` for `is_addressable(coordinate.kind)`, and ignore `a` tags whose kind is neither replaceable nor addressable.
- **FR-010**: Preserve the lock-free `SqliteStoreBackend::is_deleted` fast path so `ordinary_deletion_check_does_not_acquire_the_database_connection` continues to pass on `:memory:` databases without touching `connection` or `reader`.
- **FR-011**: Fix stale prose in `crates/fava-event-store/README.md` (lines 10, 60–62), update `crates/event-store/sqlite/README.md` (lines 69–70), and reconcile `docs/specs/event-store.md` and `docs/specs/events.md`.
- **FR-012**: Keep burst write batching (`write_batch`) deferred per `docs/specs/event-store.md` A51 and keep background NIP-40 `expires_at` sweeping out of this change.

## Success Criteria

- **SC-001**: `EXPLAIN QUERY PLAN` tests in `fava-event-store-sqlite` pass with zero `TEMP B-TREE` and zero `SCAN events` for global, kind-only, author-only, author+kind, and single-value tag limited queries.
- **SC-002**: SQLite statement-trace tests prove `EventStore::query` over 80 distinct replaceable coordinates executes O(1) SQL `SELECT` statements inside one WAL read snapshot (no N+1 `latest()` calls).
- **SC-003**: A regression test in `fava-event-store` / `fava-event-store-memory` proves evicting `Key::Coordinate(C)` while keeping two versions of `C` never returns duplicate versions from `EventStore::query`.
- **SC-004**: Regression tests prove `EventStore::versions` narrows non-empty addressable identifiers while preserving omitted-`d` addressable events, and `fava-events` normalizes replaceable `a`-tag deletion targets and drops regular/ephemeral `a` tags.
- **SC-005**: `ordinary_deletion_check_does_not_acquire_the_database_connection` and all existing unit, integration, and doc tests in `fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, and `fava-events` pass under both `tools/bazelw test` and `cargo test`.
- **SC-006**: `crates/fava-event-store/README.md` contains zero references to removed diagnostics or read-failure counting, and doctests pass.
