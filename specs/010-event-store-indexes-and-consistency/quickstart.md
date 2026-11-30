# Quickstart: Event Store Indexes and Consistency

## Verification Commands

Run the affected crate tests and doctests under Bazel:

```bash
tools/bazelw test \
  //crates/fava-event-store:... \
  //crates/event-store/sqlite:... \
  //crates/event-store/memory:... \
  //crates/fava-events:...
```

And under Cargo:

```bash
cargo test -p fava-event-store -p fava-event-store-sqlite -p fava-event-store-memory -p fava-events
```

## Key Behaviors to Confirm

1. **Zero `TEMP B-TREE` on tag & author-only limited reads (`fava-event-store-sqlite`)**:
   - `FilterSnapshot::new().author(alice).limit(20)` uses `events_author_time`.
   - `FilterSnapshot::new().hashtag("rust").limit(20)` (and `#h`, `#e`, `#p`, `#d`) uses `event_tags USING PRIMARY KEY` joined to `events USING INTEGER PRIMARY KEY`.
2. **Batched single-snapshot coordinate lookup (`fava-event-store` + `fava-event-store-sqlite`)**:
   - Querying 80 distinct kind-0 profiles via `EventStore::query` runs O(1) SQL `SELECT` statements inside one WAL read transaction.
   - Querying by `ids` still issues zero coordinate queries.
   - Pending-only replaceable events still consult persisted `deleted_before` cutoffs.
3. **Lock-free `:memory:` deletion check (`fava-event-store-sqlite`)**:
   - `ordinary_deletion_check_does_not_acquire_the_database_connection` passes without touching `connection` or `reader`.
4. **LRU eviction dedup (`fava-event-store` + `fava-event-store-memory`)**:
   - Evicting `Key::Coordinate(C)` while two versions of `C` remain returns only the newest `EventRank` (and never surfaces a superseded version on an `admitted_relays` mismatch).
5. **Narrow `versions()` & normalized `deletion_targets` (`fava-event-store` + `fava-events`)**:
   - `EventStore::versions` adds `.identifier(...)` for addressable coordinates with non-empty `d` and still finds omitted-`d` addressable events when `identifier` is empty.
   - `["a", "0:<pk>:foo"]` deletes kind-0 profiles under empty identifier; `["a", "1:<pk>:foo"]` writes no row into `coordinates`.
6. **Stale README removed (`fava-event-store`)**:
   - `crates/fava-event-store/README.md` no longer mentions diagnostics or failure counting, and its doctests pass.
