# fava-event-store-memory

`fava-event-store-memory` is the volatile implementation of the
`fava_events::EventStore` contract. It makes an `Events` owner useful in tests,
examples, and process-lifetime applications without changing Events semantics.

## Responsibilities and owned state

The store retains one complete `EventsSnapshot` in memory and atomically
replaces it when Events commits a mutation. Its configurable change limit only
trims retained change descriptions; accepted event facts are never evicted.

## Accept an event into a process-lifetime Events owner

```rust,ignore
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

let events = Events::new(MemoryEventStore::new())?;
let author = Keys::generate();
let event = EventBuilder::new(Kind::TextNote, "kept while this process runs")
    .finalize(&author)?;
let relay = RelayUrl::parse("wss://relay.example")?;

events.accept(event, Some(relay)).expect("valid signed event is accepted");
assert_eq!(events.current()?.accepted_len(), 1);
```

Use `MemoryEventStore::with_change_limit(limit)` when a test must exercise the
`ChangesSince::SnapshotRequired` recovery path.

## Boundary

This crate supplies storage mechanics only. Events still verifies signatures,
decides replacement and expiry semantics, and owns the meaning of a snapshot.
The data is lost when the process ends.
