# fava-events

Shared event facts and synchronous producer input. One `Events` value (and every clone of it)
decides which body is current for a coordinate, what a NIP-09 deletion removes, and when a NIP-40
expiration removes a record; `Events::new` creates independent state, and cloning shares it.
`update` receives a record; the output callback receives the facts that changed as a result.

## State and lifetime

- `Events::new` takes the `Arc<dyn fava_event_store::EventCache>`: `update` reads and writes
  through it, and `seed` reads it and registers expiry deadlines for what it returns.
- `Events::new` also takes the `fava_event_model::EventChangeCallback` it reports through. `update`
  and the expiry worker both call it synchronously, on whichever thread triggered the change — the
  caller's own thread for `update`, the expiry worker's own thread for a deadline firing — once
  that operation's own transition is complete.
- Every record with a NIP-40 `expiration` tag schedules a deadline. A dedicated OS thread, started
  once when `Events::new` runs, wakes for each deadline in turn, queues the due records' removal
  to the cache, and reports it through the callback as an `EventChange { removed, .. }`.
- `Events` is `Clone`: every clone shares the same cache, callback and background worker. The
  worker's lifetime follows the shared state's own: it keeps running as long as any clone of
  `Events` is alive, and stops once the last one drops.

## Admitting a record (`update`)

`update(record)` admits one full `EventRecord`. Record and expiry transitions serialize against
each other, one at a time; the callback runs only once a transition is complete, so a reentrant
`update` call made from inside the callback itself simply queues behind the transition in
progress and runs once that one ends. `seed` runs alongside these transitions rather than
serializing with them (see Seeding a read below):

1. It asks the cache for named support (`EventCache::read_facts`) on the record's own id and
   coordinate — and, for a NIP-09 deletion, every id and coordinate the deletion names — to find
   facts that same-process state alone cannot supply yet (a cold cache, a coordinate winner
   written by an earlier process run).
2. If a record with the same id is already known (from that support or from an earlier `update`),
   `fava_event_model::merge_record` combines them: it keeps whichever signature is already held,
   and keeps each relay's most recent observed timestamp, never moving it backward.
3. It decides the coordinate winner by `fava_event_model::supersedes` (newer `created_at` wins,
   ties break on the lower event id), selecting the latest version for that coordinate regardless
   of the order its records arrived in, and records that winner as a cache fact.
4. For a NIP-09 deletion, it reads the cache for every candidate the deletion names by author,
   kind (and, for an addressable kind, the `d` identifier), and marks every one
   `fava_event_model::deletes` actually matches as removed.
5. It checks NIP-40 expiration against the wall clock and the cache's own known deletions, adding
   to the removed set as needed.
6. If the incoming record equals what is already known and nothing is being removed, `update`
   leaves the cache facts and callback untouched — a resend of an already-held, unchanged record
   is a genuine no-op (see Using it).
7. Otherwise it schedules the record's own expiry deadline, queues the record and its support
   facts to the cache, and builds one `EventChange { record, superseded, removed }`.
8. The callback is called once with that `EventChange`.

## Seeding a read (`seed`)

`seed(filters, pending)` returns the candidate records and facts for a given filter set, combining
the cache's own matching read (`EventCache::read(filters)`) with whatever `pending` separately
returns for the same filters: it merges each side's supporting facts (deletions, coordinate
winners) into one `EventFacts`, appends the pending records to the cache's own, schedules expiry
for every returned record that carries an `expiration` tag, and returns the combined
`fava_event_store::CacheRead`. `seed` runs concurrently with `update` and with other `seed` calls.

## Errors

`update` reports its outcome through the callback, as an `EventChange`; `seed` returns its outcome
directly, as a `CacheRead`. Neither returns a `Result`. Diagnostics beyond that are whatever the
concrete `EventCache` implementation in use exposes — the trait itself defines no diagnostics API
(see that implementation's own README, for example `fava-event-store`'s `EventStoreStatus`).

## API

```text
impl Events { // Clone
    fn new(cache: Arc<dyn fava_event_store::EventCache>, output: fava_event_model::EventChangeCallback) -> Self
    fn update(&self, record: fava_event_model::EventRecord)
    fn seed(
        &self,
        filters: &[nostr::Filter],
        pending: &dyn Fn(&[nostr::Filter]) -> Vec<fava_event_model::EventRecord>,
    ) -> fava_event_store::CacheRead
}
```

`EventRecord`, `EventChange` and `EventChangeCallback` are `fava-event-model`'s (see that crate's README
for `EventRecord`'s relay-fact shape and the NIP-09/version-ordering helpers `update` uses);
`EventCache` and `CacheRead` are `fava-event-store`'s.

## Using it

Updating to a newer version reports the older id as superseded at that coordinate; a resend of an
unchanged record is a genuine no-op, firing the output sink zero times:

```rust
use std::sync::{Arc, mpsc};
use fava_event_model::EventRecord;
use fava_event_store::{EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_events::Events;
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

let keys = Keys::generate();
let profile = |at: u64| {
    let event = EventBuilder::new(Kind::Metadata, at.to_string())
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(&keys).unwrap();
    EventRecord::new(Arc::new(event.into()), Default::default())
};
let first = profile(1);
let second = profile(2);
let backend = SqliteStoreBackend::open(":memory:").unwrap();
let mut facts = fava_event_model::EventFacts::default();
facts.latest_versions.insert(first.event().coordinate().unwrap(), first.event().clone());
backend.write(std::slice::from_ref(&first), &facts).unwrap();
let (sent, changes) = mpsc::channel();
let events = Events::new(
    Arc::new(EventStore::new(backend)),
    Arc::new(move |change| { sent.send(change).unwrap(); }),
);
let seeds = events.seed(&[Filter::new().kind(Kind::Metadata)], &|_| vec![]);
assert_eq!(seeds.records, vec![first.clone()]);
events.update(second.clone());
let change = changes.recv().unwrap();
assert_eq!(change.record, Some(second.clone()));
assert!(change.superseded.contains(&first.id()));

// Resending the exact same record leaves the facts and callback unchanged.
events.update(second);
assert!(changes.try_recv().is_err());
```
