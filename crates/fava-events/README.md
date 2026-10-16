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
  records and refreshes every observation on its own, with no new input needed. Construction starts
  the thread that watches this deadline; `shutdown` closes it and waits for that thread to exit
  before returning; dropping the last `Events` handle (see below) stops it too, but does not wait.

`Events` is a cheap `Clone` handle: an `Arc` to the state above, safe to hand a clone to another
thread. `Observation` and `Occurrences` are **not** `Clone`. `observation.records()` returns a
fresh `Live` cursor each call — its own read position, over the same underlying value.
`observation.occurrences()` returns a fresh `Occurrences` each call, but every `Occurrences` taken
from the same `Observation` shares one underlying queue: draining through one handle drains it for
every other handle too.

## Live updates

- `admitted_relays: None` admits every record; `Some(set)` admits one only if at least one relay
  it's known on, intended or observed, is in the set.
- `Observation::records() -> Live<Arc<[EventRecord]>>` is the combined, deduplicated,
  newest-version-only set matching the observation's filters. A wake on it is advisory: `Events`
  re-evaluates and re-sets *every* open observation on *every* admitted `update`, whether or not
  that particular selection's result actually changed, so a wake only means "read again", never
  "this selection's records changed." Opening an observation reads its cache snapshot before
  registering; a record admitted while that read is still in flight still lands in the first
  result.
- `Observation::occurrences()` drains ephemeral-kind matches once each. Before matching one against
  open observations, `Events` merges in whatever its attached sources know about that event id (no
  cache read), then applies the same `admitted_relays` rule.
- Dropping every handle to an `Observation` — the `Observation` itself and anything taken from it —
  drops its registration; `Events` notices and prunes it on a later admitted update, with no
  explicit unregister call needed. A `Live`/`Changes` already taken from it keeps working after
  that: each holds its own state independent of the `Observation`, so it keeps returning its last
  value and correctly reports closure; it simply never wakes again, since nothing is left to
  produce a later one. An explicit `close()` or `Events::shutdown` does the same thing immediately,
  without waiting for every handle to drop.
- `Events::query`/`count` are the one-shot, non-live form of the same selection: newest-first, ties
  broken by ascending event id; each filter's `limit` applies once every source is combined, never
  per source; `count` ignores limits entirely.

## Inputs

- Cache: `fava_event_store::EventStore`, via `Source`/`EventCache`, read only when the caller's
  scope has `cache` on. A successful read contributes candidate records plus deletion/newer-version
  support facts for them; a failed read contributes nothing, not an error.
- `add_source` attaches a read-only external index — a caller's own derived store that `Events`
  doesn't otherwise know about — into the one combined selection. The attached `Source` is asked
  for candidates (`select`) and support facts (`support`) on every selection and observation, with
  no `cache` flag gating it (see Live updates).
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

Open: whether `update` should take a batch instead of one record, and what a batch's own
per-record error reporting would look like, is unresolved.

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

No method here returns a `Result` today: a failed cache read contributes no facts rather than an
error (see Inputs), and nothing else in this API currently has a failure mode of its own. That
describes the present interface, not a promise against ever adding one — a batched `update` (Scope)
is the one place a future error shape might land, and none is invented here for it.

`fava-events` re-exports nothing; an external crate names each of these from its own dependency:

- `fava-event-model`: `Event`, `EventRecord`, `Source`, `Names`, `Supporting`, `matches_filter`.
- `fava-event-store`: `EventCache`, `EventStore`, `StoreBackend`, `CacheRead`.
- `fava-live`: `Live`, `Changes`, `Closed`.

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
  -> CacheRead` and takes `persist(records, retired)`; this crate only ever calls those two
  methods. `fava_event_store::EventStore` implements it over any `StoreBackend`; `StoreBackend`'s
  own contract, and its `count`/`contains` (physical diagnostics `EventStore` itself uses, unrelated
  to `Events::count`), belong to `fava-event-store`'s own README.
- `CacheRead` — one cache read's `records: Vec<EventRecord>` and `support: Supporting`.

Live values (`fava-live`): `Observation::records()` returns a `Live<Arc<[EventRecord]>>` and
`Occurrences::changes()` returns a `Changes`; `snapshot()`, `changes()`/`changed()` and `Closed` are
that crate's contract, used here as shown below.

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

events.update(record);

assert_eq!(observation.records().snapshot().len(), 1);
```

### React to live updates

A real reader arms a cursor before the input that might satisfy it, `await`s a wake, then re-reads.
A wake is advisory (see Live updates): below, `profiles`' wake fires from the same `update` even
though nothing in its own selection changed.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use fava_live::Closed;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Closed> {
# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::TextNote, "hello").finalize(&keys).unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let events = Events::new(None);
let notes = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
let profiles = events.observe(vec![Filter::new().kind(Kind::Metadata)], false, None);

let mut notes_live = notes.records();
let mut profiles_live = profiles.records(); // armed at the same starting revision

events.update(record);

notes_live.changed().await?;
assert_eq!(notes_live.snapshot().len(), 1); // the selection notes actually asked for

profiles_live.changed().await?; // woken anyway: every open observation is re-set on each update
assert!(profiles_live.snapshot().is_empty()); // but its own selection is still empty

notes.close();
assert!(notes_live.changed().await.is_err()); // Closed: close() ends the producer for good
# Ok(())
# }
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
`cache` flag to gate it. This source is append-only over a non-replaceable kind, so an empty
`support()` is honest — there is no coordinate to supply a `newest` fact for, and it tracks no
deletions. A source covering a replaceable/addressable kind must supply that kind's `newest` fact
through `support()` too, or a newer version elsewhere can fail to supersede its stale one.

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
#     EventBuilder::new(Kind::TextNote, "indexed elsewhere").finalize(&keys).unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let events = Events::new(None);
events.add_source(Arc::new(AttachedIndex(record.clone())));

assert_eq!(
    events.query(&[Filter::new().kind(Kind::TextNote)], false, None),
    vec![record]
);
```

### Access the records payload

`records().snapshot()` returns `Arc<Arc<[EventRecord]>>`: `snapshot()` wraps the shared slice in its
own `Arc` so the read has no lock held after it returns. Deref through both layers for the slice,
clone the inner `Arc` to keep the data past this scope without copying it, or read `level().value()`
to borrow it without taking a snapshot at all.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::TextNote, "hello").finalize(&keys).unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let events = Events::new(None);
let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
events.update(record.clone());

let live = observation.records();
let snapshot = live.snapshot(); // Arc<Arc<[EventRecord]>>
assert_eq!(snapshot.as_ref().as_ref(), &[record.clone()]); // deref through both layers

for found in snapshot.iter() {
    assert_eq!(found.id(), record.id());
}

let kept: Arc<[EventRecord]> = snapshot.as_ref().clone(); // clones the inner Arc, not the records
assert_eq!(kept.len(), 1);

assert_eq!(live.level().value().len(), 1); // borrows the slice without taking a snapshot
```

### Drain ephemeral occurrences

An ephemeral-kind record never joins the retained selection; it is delivered once, through
`occurrences()`, to every observation whose filters and `admitted_relays` match it at that moment.
`Occurrences` has no `Iterator` impl; drain it with `next()` until `None`. Its queue is shared by
every `Occurrences` taken from the same `Observation`, and a coalesced wake never drops a queued
arrival.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use fava_live::Closed;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Closed> {
# let keys = Keys::generate();
# fn custom(keys: &Keys) -> EventRecord {
#     let signed: nostr::prelude::Event =
#         EventBuilder::new(Kind::Custom(20_001), "").finalize(keys).unwrap();
#     EventRecord::new(Arc::new(Event::from(signed)), Default::default())
# }
let events = Events::new(None);
let observation = events.observe(vec![Filter::new().kind(Kind::Custom(20_001))], false, None);

let occurrences = observation.occurrences();
let mut changes = occurrences.changes(); // arm before the arrivals below

events.update(custom(&keys)); // two arrivals; their wakes may coalesce into one
events.update(custom(&keys));

changes.changed().await?;

let shared = observation.occurrences(); // a second handle, same underlying queue
let mut drained = Vec::new();
while let Some(occurrence) = shared.next() {
    drained.push(occurrence);
}
assert_eq!(drained.len(), 2); // both arrivals survived the coalesced wake
assert_eq!(occurrences.next(), None); // the first handle sees the same, now-empty queue
# Ok(())
# }
```

### Back it with a cache

`Events::new` takes an optional `EventCache`; `fava_event_store::EventStore` builds one over any
`StoreBackend` (see that crate's README for the trait itself). Writes reach the backend on every
admitted record regardless of the `cache` flag on calls — only reads are gated by it — and a
superseded record's retirement reaches the backend as a separate `remove`.

```rust
# use std::collections::BTreeSet;
# use std::convert::Infallible;
# use std::sync::{mpsc, Arc, Mutex};
# use std::time::Duration;
# use fava_event_model::{Event, EventRecord, Names, Supporting, matches_filter};
# use fava_event_store::{EventStore, EventStoreStatus, StoreBackend};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, EventId, FinalizeEvent, Filter, Keys, Kind};
#[derive(Clone)]
struct Logged {
    stored: Arc<Mutex<Vec<EventRecord>>>,
    written: mpsc::Sender<()>,
    removed: mpsc::Sender<()>,
}

impl StoreBackend for Logged {
    type Error = Infallible;

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error> {
        let mut stored = self.stored.lock().unwrap();
        for record in records {
            stored.retain(|held| held.id() != record.id());
            stored.push(record.clone());
        }
        drop(stored);
        let _ = self.written.send(());
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .filter(|record| filters.iter().any(|filter| matches_filter(record.event(), filter)))
            .cloned()
            .collect())
    }

    fn read_named(&self, _names: &Names) -> Result<Supporting, Self::Error> {
        Ok(Supporting::default())
    }

    fn count(&self) -> Result<u64, Self::Error> {
        Ok(self.stored.lock().unwrap().len() as u64)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        Ok(self.stored.lock().unwrap().iter().any(|record| record.id() == *id))
    }

    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
        self.stored.lock().unwrap().retain(|record| !ids.contains(&record.id()));
        let _ = self.removed.send(());
        Ok(())
    }
}

# let keys = Keys::generate();
# fn profile(keys: &Keys, created_at: u64, content: &str) -> EventRecord {
#     let signed: nostr::prelude::Event = EventBuilder::new(Kind::Metadata, content)
#         .custom_created_at(nostr::prelude::Timestamp::from_secs(created_at))
#         .finalize(keys)
#         .unwrap();
#     EventRecord::new(Arc::new(Event::from(signed)), Default::default())
# }
let (written, write_landed) = mpsc::channel();
let (removed, remove_landed) = mpsc::channel();
let stored = Arc::new(Mutex::new(Vec::new()));
let store = Arc::new(EventStore::new(Logged { stored: Arc::clone(&stored), written, removed }));

// Seed the physical backend directly: data Events itself has never admitted via `update`.
let pre_existing = profile(&keys, 1, "already cached");
stored.lock().unwrap().push(pre_existing.clone());

let events = Events::new(Some(Arc::clone(&store) as Arc<dyn fava_event_store::EventCache>));
let filter = Filter::new().kind(Kind::Metadata);

assert!(events.query(&[filter.clone()], false, None).is_empty()); // cache off: not read
assert_eq!(events.query(&[filter.clone()], true, None), vec![pre_existing.clone()]); // cache on: read

// Admitting a record through `update` writes it to the backend regardless of any query's
// `cache` flag; a later same-coordinate update retires the first, as a separate `remove`.
let author = Keys::generate();
let first = profile(&author, 1, "v1");
let second = profile(&author, 2, "v2"); // same coordinate, newer: supersedes `first`

events.update(first.clone());
write_landed.recv_timeout(Duration::from_secs(1)).unwrap();

events.update(second.clone());
write_landed.recv_timeout(Duration::from_secs(1)).unwrap();
remove_landed.recv_timeout(Duration::from_secs(1)).unwrap(); // `first`'s retirement

let backend_now = stored.lock().unwrap().clone();
assert_eq!(backend_now.len(), 2); // pre_existing (untouched) + second (first retired)
assert!(backend_now.contains(&pre_existing));
assert!(backend_now.contains(&second));
assert_eq!(store.status(), EventStoreStatus { read_failures: 0, write_failures: 0 }); // local diagnostics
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

### An observation's lifetime without an explicit close

Dropping the only handle to an `Observation` has the same practical effect as `close()`, even
without calling it: a `Live` taken from it beforehand keeps its last value and correctly reports
closure, because it holds its own state rather than borrowing the `Observation`'s.

```rust
# use fava_events::Events;
# use nostr::prelude::{Filter, Kind};
let events = Events::new(None);
let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
let live = observation.records();

drop(observation); // the only handle to this registration

assert!(live.snapshot().is_empty()); // still readable: its own state, not borrowed
assert!(live.is_closed()); // closed once nothing was left to produce a later value
```

### Shut down

`shutdown` stops admitting further records, closes every open observation's live signals, and waits
for the expiry thread (State) to exit before returning. After it, `add_source`, `update` and
`refilter` are no-ops; a later `observe` still gets one populated read of whatever was already
admitted, but that `Observation` starts out already closed.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord, Names, Source, Supporting};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# struct Empty;
# impl Source for Empty {
#     fn select(&self, _filters: &[Filter]) -> Vec<EventRecord> {
#         Vec::new()
#     }
#     fn support(&self, _names: &Names) -> Supporting {
#         Supporting::default()
#     }
# }
# let keys = Keys::generate();
# fn note(keys: &Keys, content: &str) -> EventRecord {
#     let signed: nostr::prelude::Event =
#         EventBuilder::new(Kind::TextNote, content).finalize(keys).unwrap();
#     EventRecord::new(Arc::new(Event::from(signed)), Default::default())
# }
let events = Events::new(None);
let open_before = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
events.update(note(&keys, "before shutdown"));

events.shutdown();

events.update(note(&keys, "after shutdown")); // no-op: Events is closed
events.add_source(Arc::new(Empty)); // no-op: Events is closed
open_before.refilter(vec![Filter::new().kind(Kind::Metadata)], false, None); // no-op too
assert_eq!(open_before.records().snapshot().len(), 1); // unchanged: still the pre-shutdown record

let late = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
assert_eq!(late.records().snapshot().len(), 1); // one populated read of what was already admitted
assert!(late.records().is_closed()); // but already closed: no further update will reach it
```
