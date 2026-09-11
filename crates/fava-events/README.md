# fava-events

`fava-events` owns accepted Nostr event truth: validation, deduplication,
provenance occurrences, replaceable winners, expiration, indexed queries,
watches, and bounded transition history. An `EventStore` supplies persistence,
but this crate assigns all event meaning.

## Responsibilities and owned state

An `Events` owner retains a complete revisioned event level through its store.
That level records accepted events, the relays where each was observed,
visibility and replacement state, the next expiration, and the bounded list of
changes since earlier revisions. Its signals are wake-only: consumers reread a
complete level after a wake.

## Accept a verified event and query the current truth

```rust,ignore
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind};

let events = Events::new(MemoryEventStore::new())?;
let keys = Keys::generate();
let event = EventBuilder::new(Kind::TextNote, "gm")
    .finalize(&keys)?;
let relay = RelayUrl::parse("wss://relay.example")?;

events.accept(event, Some(relay)).expect("valid signed event is accepted");
let notes = events
    .current()?
    .query(&[Filter::new().kind(Kind::TextNote)], None);

assert_eq!(notes.len(), 1);
```

Passing `Some(relay)` records a factual occurrence. Passing `None` is suitable
for a locally accepted event that has no observed relay occurrence.

## Watch the cache

```rust,ignore
use fava_events::Change;

let lists = events.watch(vec![Filter::new().kind(Kind::RelayList)])?;
for record in lists.current() { /* the matches now, newest first */ }
let mut changes = lists.changes();
changes.changed().await?;
for change in lists.drain() {
    match change {
        Change::Added(record) => {} // a matching event became visible
        Change::Removed(id) => {}   // deleted, expired, or replaced
    }
}
```

A watch reads only the local store and asks no relay. When Alice's newer relay
list is stored, the watch queues it and then the removal of her older list. An
older list that arrives late is never queued. Nothing is lost between
`current()` and the first `drain()`. `refilter` switches the watch to other
filters. `limit` applies only when the store is read: at creation and on
`refilter`. Dropping a watch unregisters
it.

## Persist a complete snapshot in another storage implementation

```rust,ignore
use fava_events::{decode_events_snapshot, encode_events_snapshot};

let bytes = encode_events_snapshot(&events.current()?)?;
let restored = decode_events_snapshot(&bytes)?;
assert_eq!(restored.revision(), events.current()?.revision());
```

Storage backends use this opaque codec; they do not reconstruct individual
event rules themselves.

## Boundary

Events does not own subscriptions, signing, publication intent, relay
connections, or retry policy. An indeterminate store failure is
not an event rejection: callers reread durable truth or retry idempotently.
