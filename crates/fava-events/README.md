# fava-events

`fava-events` owns accepted Nostr event truth: validation, deduplication,
provenance, replaceable winners, expiration, and filtered watches. An
`EventStore` supplies persistence, but this crate assigns event meaning.

## Responsibilities and owned state

An `Events` owner saves accepted events and their sources before delivering
changes to watches, except an event that matches watches and only ones opened
with `include_history: false` (the cache off): it is delivered and not saved.
Watch signals are wake-only: consumers drain the complete
queued change set after a wake.

## Accept a verified event and query the current truth

```rust
# let dir = std::env::temp_dir().join(format!("fava-events-readme-1-{}", std::process::id()));
# std::fs::create_dir_all(&dir)?;
# std::env::set_current_dir(&dir)?;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl};

let store: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
let events = Events::new(store);
let keys = Keys::generate();
let event = EventBuilder::new(Kind::TextNote, "gm")
    .finalize(&keys)?;
let relay = RelayUrl::parse("wss://relay.example")?;

events.accept([event], Source::Relay(relay))
    .into_iter().next().expect("one result")?;
let (_watch, notes) = events.watch(vec![Filter::new().kind(Kind::TextNote)])?;

assert_eq!(notes.len(), 1);
# std::fs::remove_dir_all(&dir)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Source::Relay(relay)` records a factual relay source. `Source::Local` records
direct application acceptance; the shared model also uses it for an Event
supplied through the publishing queue.

## Watch the cache

```rust
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_events::Events;
# use nostr::prelude::{Filter, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let dir = std::env::temp_dir().join(format!("fava-events-readme-2-{}", std::process::id()));
# std::fs::create_dir_all(&dir)?;
# let store: SqliteEventStore = SqliteEventStore::create(dir.join("events.sqlite"), Default::default())?;
# let events = Events::new(store);
use fava_events::Change;

let (lists, current) = events.watch(vec![Filter::new().kind(Kind::RelayList)])?;
for record in current { /* the opening matches now */ }
let mut wake = lists.live();
# let keys = nostr::prelude::Keys::generate();
# let list = nostr::prelude::FinalizeEvent::finalize(
#     nostr::prelude::EventBuilder::new(Kind::RelayList, ""),
#     &keys,
# )?;
# events.accept([list], fava_events::Source::Local);
wake.changed().await?;
for change in lists.drain() {
    match change {
        Change::Added(record) => {} // a matching event became visible
        Change::Removed(id) => {}   // deleted, expired, or replaced
    }
}
# std::fs::remove_dir_all(&dir)?;
# Ok(())
# }
```

A watch reads only the local store and asks no relay. When Alice's newer relay
list is stored, the watch queues it and then the removal of her older list. An
older list that arrives late is never queued. Nothing is lost between
the opening read and the first `drain()`. Dropping a watch unregisters it.

## Boundary

Events does not own subscriptions, signing, publication intent, relay
connections, or retry policy. An indeterminate store failure is
not an event rejection: callers reread durable truth or retry idempotently.
