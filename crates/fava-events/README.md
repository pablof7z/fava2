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

Shared types (`fava-event-model`):

- `Event` — a Nostr event; `sig: Option<Signature>` while unsigned.
- `EventRecord` — an `Event` plus its known relays (absent = unknown, `None` = intended,
  `Some(timestamp)` = observed).
- `Source` — `select(filters) -> Vec<EventRecord>`, `support(names: &Names) -> Supporting`.

## Example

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
