# fava-event-store

Read-visible event caching over a supplied physical `StoreBackend`. It merges additive record
updates and stores explicitly supplied coordinate ranks, deletion targets and removals.

## Read records and metadata

`EventCache` exposes three reads:

- `query(filters)` returns matching records, including unflushed updates, without filter limits.
- `latest(coordinate)` returns `CoordinateState`: a compact winner rank and deletion cutoff.
- `is_deleted(id, author)` checks the exact author-qualified ID-deletion marker.

The metadata methods return `None` for failure. Default coordinate state and `Some(false)` are
successful absent results. Backend failures are counted by `EventStore::status`; failed record
queries return an empty vector.

```rust,ignore
let records = cache.query(&filters);
if let Some(state) = cache.latest(&coordinate) {
    println!("winner: {:?}", state.latest);
}
```

`CacheRead` carries coherent `records` and explicit `replaced`/`removed` ID decisions for read
consumers.

## Submit updates

`write(CacheWrite)` receives full records, chosen `latest` ranks, interpreted `deletions` and
`removed` IDs. Record updates preserve a known signature and accumulate relay information;
an intended relay never erases an observed time. Coordinate and deletion decisions come from
the caller. Storage does not reinterpret their source events.

```rust,ignore
// The caller has resolved this deletion and identified a cached target to remove.
cache.write(CacheWrite {
    records: vec![deletion_record],
    deletions: vec![DeletionTarget::Id { id: target_id, author }],
    removed: [target_id].into(),
    ..Default::default()
});
```

Accepted updates are readable before physical persistence. Pending events/removals, coordinates
and author-qualified deletion markers are indexed by key. Completing an older write cannot
erase a newer update for that key. One writer applies updates in submission order.

The logical write boundary skips ephemeral events before enqueueing them. Other supplied
metadata and removals still apply.

## Supply a backend

`StoreBackend` provides `write`, `read`, `latest`, `is_deleted`, `count` and `contains`. Physical
methods return the backend's error type. `write` receives one complete update, including event
removals; its transaction and encoding are the backend's responsibility.

Wrap the backend with `EventStore::new(backend)` to obtain an `EventCache`. Clones share pending
visibility, physical writes and diagnostics. Physical persistence and retention remain properties
of the supplied backend.
