# fava-events

Decides, for every incoming Nostr event, whether it's new, a better version of something already
held, a deletion, or a throwaway (ephemeral) match — then feeds that decision to every open
observation. Does no signature/id verification, makes no relay connections, and knows nothing about
storage formats; relay facts and cached records just arrive as data.

## State

- Direct records (`EventId -> EventRecord`), plus support facts: known deletions, and the newest
  version per replaceable/addressable coordinate.
- Attached read-only sources (`add_source`), folded into every selection unconditionally.
- One optional cache, given once at construction. Reads are gated per call by `cache: bool`; writes
  happen on every admitted, useful record regardless of that flag.
- Every open `Observation`. `close`, or `Events::shutdown`, ends its live signals (last snapshot
  stays readable) without unregistering it; once the last handle to it drops, its registration is
  pruned on a later pass.
  Each also keeps its own cache snapshot, taken once at open/refilter and never reread after that
  (later updates/expiry can still shrink it or add deletion/newest-coordinate facts to it).
- One shared expiry deadline across all open observations. When it fires, `Events` retires expired
  records and refreshes every observation on its own, with no new input needed.

`Events` and `Observation` are cheap, `Arc`-backed, `Clone` handles to the same shared state; pass
clones into other threads rather than sharing a reference.

## Live updates

- `admitted_relays: None` admits every record; `Some(set)` admits one only if at least one relay
  it's known on, intended or observed, is in the set.
- `Observation::records() -> Live<Arc<[EventRecord]>>` is the combined, deduplicated,
  newest-version-only set matching the observation's filters. React to it with
  `records().changes()` (a wake-only cursor — arm it before reading the current snapshot) then
  `await changed()`, then re-read `records().snapshot()`; a wake carries no payload and several
  changes can coalesce into one. Opening an observation reads its cache snapshot before
  registering; a record admitted while that read is still in flight still lands in the first
  result.
- `Observation::occurrences()` drains ephemeral-kind matches once each. Before matching one against
  open observations, `Events` merges in whatever its attached sources know about that event id (no
  cache read), then applies the same `admitted_relays` rule.
- `fava-subscriptions` is the only reader: `Fava::scoped(scope).subscribe(...)` opens one
  observation per app subscription and exposes its `records()`/`occurrences()` directly. Each
  returned live value keeps its own registration alive independent of the `Subscription` handle,
  until it's dropped or the producer closes.
- `Events::query`/`count` are the one-shot, non-live form of the same selection: newest-first, ties
  broken by ascending event id; each filter's `limit` applies once every source is combined, never
  per source; `count` ignores limits entirely.

## Inputs

- Cache: `fava_event_store::EventStore`, via `Source`/`EventCache`, read only when the caller's
  scope has `cache` on. A successful read contributes candidate records plus deletion/newer-version
  support facts for them; a failed read contributes nothing, not an error.
- `add_source`: implemented and tested, no production caller today.
- `fava-relay` and `fava-publications` push `EventRecord`s into `update()` through a shared
  channel; a `fava`-owned thread drains it and calls `update` once per record, in enqueue order,
  asynchronously (the enqueueing call returning proves nothing about delivery timing).
- Publications never becomes a `Source` — it can push the same event twice, unsigned then signed;
  `fava-events` merges the two by id.
- No dependency on `fava-scope`, `fava-relay`, `fava-publications`, or `fava-subscriptions` — cache
  and relay admission are plain `bool`/`Option<BTreeSet<RelayUrl>>`.

## Scope

Out of scope:

- Signature/id verification
- NIP-50 `search` (cleared upstream by `fava-subscriptions`)
- Relay-misbehavior flagging

Open: whether `update` should take a batch instead of one record is unresolved.

## API

```text
impl Events {
    fn new(cache: Option<Arc<dyn EventCache>>) -> Events
    fn add_source(&self, source: Arc<dyn Source>)
    fn update(&self, record: EventRecord)
    fn query(&self, filters: &[Filter], cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>) -> Vec<EventRecord>
    fn count(&self, filters: &[Filter], cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>) -> u64
    fn observe(&self, filters: Vec<Filter>, cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>) -> Observation
    fn shutdown(&self)
}

impl Observation {
    fn records(&self) -> Live<Arc<[EventRecord]>>
    fn occurrences(&self) -> Occurrences
    fn refilter(&self, filters: Vec<Filter>, cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>)
    fn close(&self)
}

impl Occurrences {
    fn next(&self) -> Option<EventRecord>
    fn changes(&self) -> Changes
}
```

No method here returns a `Result`: a failed cache read is treated as "no cache facts this call",
never surfaced to the caller (see Inputs); nothing else in this API can fail.

Shared types (`fava-event-model`):

- `Event` — a Nostr event; `sig: Option<Signature>` while unsigned.
- `EventRecord` — an `Event` plus its known relays (absent = unknown, `None` = intended,
  `Some(timestamp)` = observed).
- `Source` — a read-only selection a caller attaches with `add_source`: `select(filters) ->
  Vec<EventRecord>`, `support(names: &Names) -> Supporting`.
- `Names`/`Supporting` — the inputs and outputs of `Source::support`: which ids/coordinates a
  selection needs resolved, and the bodies, relay facts, deletions and newest-coordinate winners a
  source knows about them.

Cache types (`fava-event-store`):

- `EventCache` — the `new`/constructor cache contract, a `Source` that also answers `read(filters)
  -> CacheRead` and takes `persist(records, retired)`. `fava_event_store::EventStore` implements it
  over any `StoreBackend`; that trait and its own errors are `fava-event-store`'s contract, not
  this crate's.
- `CacheRead` — one cache read's `records: Vec<EventRecord>` and `support: Supporting`.

Live values (`fava-live`): `Observation::records()` returns a `Live<Arc<[EventRecord]>>` and
`Occurrences::changes()` returns a `Changes`; `snapshot()`, `changes()` and `changed()` are that
crate's contract, used here as shown below.

## Using it

### Construct, feed, and read one observation

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::TextNote, "hello").finalize(&keys).unwrap();
# let event: Event = signed.into();
# let record = EventRecord::new(Arc::new(event), Default::default());
let events = Events::new(None);
let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);

let records = observation.records();
let changes = records.changes(); // arm the cursor before the update that follows
events.update(record);

assert_eq!(records.snapshot().len(), 1);
assert!(!changes.is_closed()); // a real reader now `await`s changes.changed()
```

### One-shot query and count

`query`/`count` read the current combined selection once, with no observation to keep open.
`count` ignores every filter's `limit`; `query` applies it after every source is combined.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# fn note(keys: &Keys, content: &str) -> EventRecord {
#     let signed: nostr::prelude::Event =
#         EventBuilder::new(Kind::TextNote, content).finalize(keys).unwrap();
#     EventRecord::new(Arc::new(Event::from(signed)), Default::default())
# }
let events = Events::new(None);
events.update(note(&keys, "first"));
events.update(note(&keys, "second"));

let filter = Filter::new().kind(Kind::TextNote);
assert_eq!(events.count(&[filter.clone()], false, None), 2);
assert_eq!(events.query(&[filter.limit(1)], false, None).len(), 1);
```

### Attach a source

`add_source` folds a read-only `Source` into every selection, query and observation alike, with no
`cache` flag to gate it. A source only needs to answer the filters and names it is asked about.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord, Names, Source, Supporting, matches_filter};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
struct AttachedIndex(EventRecord);

impl Source for AttachedIndex {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
        filters
            .iter()
            .any(|filter| matches_filter(self.0.event(), filter))
            .then(|| vec![self.0.clone()])
            .unwrap_or_default()
    }

    fn support(&self, _names: &Names) -> Supporting {
        Supporting::default()
    }
}

# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::Metadata, "profile").finalize(&keys).unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let events = Events::new(None);
events.add_source(Arc::new(AttachedIndex(record.clone())));

assert_eq!(
    events.query(&[Filter::new().kind(Kind::Metadata)], false, None),
    vec![record]
);
```

### Back it with a cache

`Events::new` takes an optional `EventCache`; `fava_event_store::EventStore` builds one over any
`StoreBackend` (that trait's own contract is `fava-event-store`'s README). The `cache: bool` on
every call, not construction, decides whether a cache read is folded in.

```rust
# use std::collections::BTreeSet;
# use std::convert::Infallible;
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord, Names, Supporting, matches_filter};
# use fava_event_store::{EventStore, StoreBackend};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, EventId, FinalizeEvent, Filter, Keys, Kind};
#[derive(Clone)]
struct SingleRecord(EventRecord);

impl StoreBackend for SingleRecord {
    type Error = Infallible;

    fn write(&self, _records: &[EventRecord]) -> Result<(), Self::Error> {
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        Ok(matches_any(&self.0, filters).then(|| vec![self.0.clone()]).unwrap_or_default())
    }

    fn read_named(&self, _names: &Names) -> Result<Supporting, Self::Error> {
        Ok(Supporting::default())
    }

    fn count(&self) -> Result<u64, Self::Error> {
        Ok(1)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        Ok(*id == self.0.id())
    }

    fn remove(&self, _ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
        Ok(())
    }
}

# fn matches_any(record: &EventRecord, filters: &[Filter]) -> bool {
#     filters.iter().any(|filter| matches_filter(record.event(), filter))
# }
# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::Metadata, "cached").finalize(&keys).unwrap();
# let cached = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let events = Events::new(Some(Arc::new(EventStore::new(SingleRecord(cached.clone())))));

let filter = Filter::new().kind(Kind::Metadata);
assert!(events.query(&[filter.clone()], false, None).is_empty()); // cache off: not read
assert_eq!(events.query(&[filter], true, None), vec![cached]); // cache on: read and folded in
```

### Refilter and close an observation

`refilter` replaces an observation's filters, `cache` flag and relay admission in place, taking a
fresh cache snapshot the same way `observe` does. `close` ends its live signals for good; the last
snapshot stays readable, and no later `update` reaches it.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# fn note(keys: &Keys, kind: Kind) -> EventRecord {
#     let signed: nostr::prelude::Event = EventBuilder::new(kind, "").finalize(keys).unwrap();
#     EventRecord::new(Arc::new(Event::from(signed)), Default::default())
# }
let events = Events::new(None);
let observation = events.observe(vec![Filter::new().kind(Kind::Metadata)], false, None);

events.update(note(&keys, Kind::TextNote));
assert!(observation.records().snapshot().is_empty()); // doesn't match the open filter yet

observation.refilter(vec![Filter::new().kind(Kind::TextNote)], false, None);
assert_eq!(observation.records().snapshot().len(), 1);

observation.close();
events.update(note(&keys, Kind::TextNote));
assert_eq!(observation.records().snapshot().len(), 1); // last snapshot stays readable, unchanged
```

### Drain ephemeral occurrences

An ephemeral-kind record never joins the retained selection; it is delivered once, through
`occurrences()`, to every observation whose filters and `admitted_relays` match it at that moment.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::Custom(20_001), "").finalize(&keys).unwrap();
# let occurrence = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let events = Events::new(None);
let observation = events.observe(vec![Filter::new().kind(Kind::Custom(20_001))], false, None);

events.update(occurrence.clone());

assert!(observation.records().snapshot().is_empty()); // ephemeral kinds are never retained
assert_eq!(observation.occurrences().next(), Some(occurrence));
assert_eq!(observation.occurrences().next(), None); // drained once
```

### Shut down

`shutdown` stops admitting further records and closes every open observation's live signals in one
step; it does not forget what was already admitted.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# fn note(keys: &Keys, content: &str) -> EventRecord {
#     let signed: nostr::prelude::Event =
#         EventBuilder::new(Kind::TextNote, content).finalize(keys).unwrap();
#     EventRecord::new(Arc::new(Event::from(signed)), Default::default())
# }
let events = Events::new(None);
events.update(note(&keys, "before shutdown"));

events.shutdown();
events.update(note(&keys, "after shutdown")); // ignored: Events is closed

let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
assert_eq!(observation.records().snapshot().len(), 1); // only the pre-shutdown record
```
