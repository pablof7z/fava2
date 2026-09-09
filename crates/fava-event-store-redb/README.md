# fava-event-store-redb

`fava-event-store-redb` durably implements the two-door `EventStore` boundary
for `fava-events`. It stores whole opaque Events levels rather than duplicating
event semantics in database rows.

## Responsibilities and owned state

The crate owns one redb table containing the current encoded `EventsSnapshot`
and commits replacement levels with immediate durability. `RedbEventStore`
also owns the configured retained-change bound used when it commits a level.
It does not validate events, select winners, or interpret a change history.

## Open durable Events state

```rust,ignore
use fava_event_store_redb::RedbEventStore;
use fava_events::Events;

let store = RedbEventStore::create("events.redb")?.with_change_limit(512);
let events = Events::new(store)?;

// Events now reads and commits its complete level through the durable store.
assert_eq!(events.current()?.accepted_len(), 0);
```

Use `RedbEventStore::open("events.redb")` on a later process start. `open`
requires the expected table to already exist, so it cannot accidentally turn an
uninitialized database into a valid Events store.

## Boundary

Database failure classification is preserved for Events to reconcile. This
crate never converts an indeterminate durable commit into event rejection.
