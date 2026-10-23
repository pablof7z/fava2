# fava-event-store

Read-visible event caching over a supplied physical `StoreBackend`. It merges additive record
updates and stores explicitly supplied coordinate ranks, deletion targets and removals.

## Read records and metadata

`EventCache` exposes four reads:

- `query(filters)` returns the final answer, including unflushed updates: newest first
  (`created_at` descending, then ID ascending), each filter's `limit` applied. A filter naming an
  ID gets that exact stored version; any other filter gets only a coordinate's current version
  (the one `latest(coordinate)` names), so a replaced version stays readable by ID only. A
  coordinate record without a `latest` pointer is returned. It never returns a removed event. A
  failed read returns nothing and is counted.
- `latest(coordinate)` returns `CoordinateState`: a compact winner rank and deletion cutoff.
- `versions(coordinate)` returns every stored version of a coordinate, replaced ones included,
  newest first. fava-events uses it to find the version that becomes current again when a
  publication is stopped.
- `is_deleted(id, author)` checks the exact author-qualified ID-deletion marker.

The metadata methods return `None` for failure. Default coordinate state and `Some(false)` are
successful absent results. Backend failures are counted by `EventStore::status`; failed record
queries return an empty vector.

```rust,ignore
for record in cache.query(&filters) {
    println!("{}: {}", record.id(), record.event().content);
}
if let Some(state) = cache.latest(&coordinate) {
    println!("winner: {:?}", state.latest);
}
```

## Submit updates

`write(CacheWrite)` receives full records, chosen `latest` ranks (`None` clears a coordinate's
pointer), interpreted `deletions` and `removed` IDs. A stopped publication also sends `unmarks`
(the stopped deletion's markers: an ID marker is removed, a coordinate cutoff is cleared only when
it equals the target's `before`). Record updates preserve a known signature and accumulate relay information;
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

`StoreBackend` provides `write`, `read`, `latest`, `is_deleted` and `contains`. Physical
methods return the backend's error type. `write` receives one complete update, including event
removals; its transaction and encoding are the backend's responsibility.

Wrap the backend with `EventStore::new(backend)` to obtain an `EventCache`. Clones share pending
visibility, physical writes and diagnostics. Physical persistence and retention remain properties
of the supplied backend.
