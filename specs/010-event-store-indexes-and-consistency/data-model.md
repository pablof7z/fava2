# Data Model: Event Store Indexes and Consistency

No new public types are introduced. All changes stay inside existing version-1 SQLite tables, the `StoreBackend` trait, `EventStore`, `MemoryStoreBackend`, and `fava-events`.

## 1. SQLite Version-1 Schema (`crates/event-store/sqlite/src/lib.rs`)

No schema migrations or `user_version` checks are added (`docs/specs/event-store.md:176`, Constitution Principle V).

### Modified & Added Definitions

```sql
CREATE INDEX IF NOT EXISTS events_author_kind_time ON events(pubkey, kind, created_at);
CREATE INDEX IF NOT EXISTS events_author_time ON events(pubkey, created_at);
CREATE INDEX IF NOT EXISTS events_kind_time ON events(kind, created_at);
CREATE INDEX IF NOT EXISTS events_time ON events(created_at);

CREATE TABLE IF NOT EXISTS event_tags (
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    created_at BLOB NOT NULL,
    event_seq INTEGER NOT NULL,
    PRIMARY KEY(name, value, created_at, event_seq)
) WITHOUT ROWID;
```

- `events`, `event_relays`, `coordinates`, and `deleted_ids` table columns are unchanged.
- `event_tags.created_at` uses the exact same 8-byte big-endian unsigned encoding (`values::timestamp(event.created_at)`) as `events.created_at`, so SQLite `BLOB` comparison matches numeric `Timestamp` ordering across the full `u64` range.
- Because `event_tags` is `WITHOUT ROWID` keyed by `(name, value, created_at, event_seq)`, backwards scans on `(name = ? AND value = ?)` stream directly in `(created_at DESC, event_seq DESC)` order with zero secondary index and zero `TEMP B-TREE`.

### Query Plan Matrix (`crates/event-store/sqlite/src/records.rs`)

| Filter shape (with `limit`) | Driving index / PK | `TEMP B-TREE`? |
|---|---|---|
| Unconditioned / `since` / `until` | `events_time` | No |
| Single `kind` | `events_kind_time` | No |
| Single `author` | `events_author_time` | No |
| Single `author` + single `kind` | `events_author_kind_time` | No |
| Single-value tag (e.g., `#t`, `#h`, `#e`, `#p`, `#d`), optional `since`/`until` | `event_tags USING PRIMARY KEY` -> `events USING INTEGER PRIMARY KEY` | No |
| Named `ids` | `sqlite_autoindex_events_1` | N/A (ID lookup) |

### Removal Row Shape (`records::remove`)

- Query: `SELECT seq, created_at, tags FROM events WHERE id = ?1`
- Decodes only `seq: i64`, `created_at: [u8; 8]` (raw blob), and `tags: Tags`.
- Deletes each distinct single-letter `(letter, value)` from `event_tags` using the full 4-column PK `(name, value, created_at, event_seq)`, then deletes `FROM events WHERE seq = ?1` (cascading `event_relays`).

### Hydration Relay Memoization (`records::read` -> `hydrate`)

- Per-`read` local map: `HashMap<String, RelayUrl>` (keyed by raw `event_relays.relay` text, looked up via `row.get_ref(1)?.as_str()?`).
- Cleared automatically when `records::read` returns; zero persistent memory overhead.

## 2. `StoreBackend` Trait Extension (`crates/fava-event-store/src/lib.rs`)

```rust
pub trait StoreBackend {
    // Existing methods unchanged:
    // write, stop, read, latest, is_deleted, count

    /// Reads matching records together with coordinate state for every replaceable/addressable
    /// coordinate in those records plus `extra_coordinates`.
    fn read_with_coordinates(
        &self,
        filters: &[FilterSnapshot],
        extra_coordinates: &[Coordinate],
    ) -> Result<(Vec<EventWithRelays>, BTreeMap<Coordinate, CoordinateState>), Self::Error> {
        let records = self.read(filters)?;
        let mut coordinates = BTreeSet::new();
        for record in &records {
            if let Some(coordinate) = record.event.coordinate() {
                coordinates.insert(coordinate);
            }
        }
        coordinates.extend(extra_coordinates.iter().cloned());
        let mut states = BTreeMap::new();
        for coordinate in coordinates {
            let state = self.latest(&coordinate)?;
            states.insert(coordinate, state);
        }
        Ok((records, states))
    }
}
```

- **`SqliteStoreBackend`**: overrides `read_with_coordinates` to run `records::read(&transaction, filters)` and batched `latest_many(&transaction, &coordinates)` inside a **single** `self.reader.lock()` and **single** WAL read transaction.
- **`MemoryStoreBackend`**: overrides `read_with_coordinates` to run the read and `Key::Coordinate` lookups under a **single** `self.entries.lock()`, promoting both `Key::Record` and `Key::Coordinate` entries in the `LruCache`.
- **Test mock backends**: inherit the default implementation with zero required changes.

## 3. Coordinate Fallback Selection After LRU Eviction (`crates/fava-event-store/src/lib.rs`)

For each non-ID filter in `EventStore::query`:

- Every replaceable/addressable `record` has a resolved `CoordinateState` in `current: BTreeMap<Coordinate, CoordinateState>` (backend state overlaid with snapshotted `pending.coordinates` ops).
- Winning event ID for `coordinate`:
  - If `state.latest` is `Some(rank)` -> `rank.id`.
  - If `state.latest` is `None` (pointer absent or evicted from `MemoryStoreBackend`) -> `fallback_latest[&coordinate]`, which is the ID of the first (highest-`EventRank`) non-expired loaded record for `coordinate`.
- Eligibility check: `record.id() == winner_id && state.deleted_before.is_none_or(|at| record.event.created_at > at)`.
- Effect: at most one version per coordinate can ever be returned by non-ID filters, and a superseded older version on an admitted relay never surfaces when a newer version exists in the cache.

## 4. `fava-events::deletion_targets` Normalization (`crates/fava-events/src/lib.rs`)

| `a`-tag kind class | `Event::coordinate()` shape | Normalized `DeletionTarget::Coordinate` |
|---|---|---|
| Replaceable (`0`, `3`, `10000..=19999`) | `Coordinate { kind, public_key, identifier: "" }` | `Coordinate { kind, public_key, identifier: "" }` (any stray identifier stripped) |
| Addressable (`30000..=39999`) | `Coordinate { kind, public_key, identifier }` | Preserved verbatim (empty or non-empty `identifier`) |
| Regular / Ephemeral (all other kinds) | `None` | Dropped (never emitted) |
