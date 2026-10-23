# fava-event-store

Read-visible event caching over a supplied physical `StoreBackend`. It stores each resolved
`EventChange` from fava-events: the event with the relays that accepted or showed it, the
coordinate pointer and the deletion markers the change implies, and hard deletions.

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

`write(&EventChange)` stores `change.event` and adds its relays, makes it its coordinate's current
version unless the change is `superseded`, marks the targets of a deletion event
(`deletion_targets`), and hard-deletes `change.deletes`. A same-ID write keeps a known signature
and unions relays. The cache links an event to a relay only when that relay accepted it or showed
it: no times, no intended relays. The cache derives the pointer and markers with the shared
`pointer` and `deletion_targets` rules; storage does not reinterpret anything else.

`stop(stopped, restored)` undoes an event that was never published: it hard-deletes the row,
removes the markers of its deletion targets (an ID marker is removed, a coordinate cutoff is
cleared only when it equals the target's `before`), and, only if the coordinate's pointer names
`stopped`, moves the pointer to `restored` or clears it when `restored` is `None`.

```rust,ignore
// fava-events has resolved this deletion and identified a cached target to remove.
cache.write(&EventChange {
    event: Some(deletion),
    deletes: vec![target_id],
    ..Default::default()
});
```

Accepted changes are readable before physical persistence. Pending events/removals, coordinates
and author-qualified deletion markers are indexed by key. Completing an older write cannot
erase a newer update for that key. One writer applies writes in submission order.

The logical write boundary skips ephemeral events before enqueueing them. The rest of the change
still applies.

## Supply a backend

`StoreBackend` provides `write`, `stop`, `read`, `latest`, `is_deleted` and `contains`. Physical
methods return the backend's error type. `write` and `stop` each receive one complete change;
their transaction and encoding are the backend's responsibility.

Wrap the backend with `EventStore::new(backend)` to obtain an `EventCache`. Clones share pending
visibility, physical writes and diagnostics. Physical persistence and retention remain properties
of the supplied backend.
