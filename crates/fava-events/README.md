# fava-events

Shared event facts and synchronous producer input. `fava-events` is the one place that decides,
for the whole process, which body is current for a coordinate, what a NIP-09 deletion removes and
when a NIP-40 expiration takes a record out of every view. Relay and Publications feed it full
records through the same injected callback; neither is a privileged source, and neither becomes an
`fava-events` dependency. `fava-observations` owns views, final matching, admission, ordering,
limits and delivery. `fava-subscriptions` uses routing and manages per-relay demand. `fava`
assembles the three.

## State and lifetime

- One required cache, `Arc<dyn fava_event_store::EventCache>`, fixed at construction. There is no
  optional or toggleable cache and no way to change it later: `Events::new(cache, output)` takes
  it directly, not `Option<_>`.
- One `fava_event_model::EventChangeCallback` (`Arc<dyn Fn(EventChange) + Send + Sync>`), also fixed at
  construction. `update` and the expiry worker both call it synchronously, on whichever thread
  triggered the change — the caller's own thread for `update`, the background expiry thread for a
  deadline firing. No `Events`-owned lock is held during that call (see below).
- One expiry deadline per event that carries a NIP-40 `expiration` tag and is currently known to
  `Events`, held in a `BTreeMap<EventId, Timestamp>` guarded by its own `Mutex` and `Condvar` —
  separate from the mutation lock, which only `update` and the expiry worker's own `expire` take.
  `update` and `seed` each add to this deadline map through `schedule`; `update` does so while
  still holding the mutation lock, `seed` takes only this expiry lock and never the mutation one
  (see Seeding a read below). `Events::new` spawns one plain `std::thread` — not a Tokio task —
  that sleeps on that condvar until the nearest deadline, then removes every due id under the
  mutation lock, queues their removal to the cache, and calls the output sink with `EventChange {
  removed, .. }`. Because it is a plain thread, constructing and using `Events` needs no Tokio
  runtime at all. Of the other three crates, only `fava-observations`' live-filter refresh,
  `fava-subscriptions`' relay-enabled demand and `fava-publications`' `open_with_delivery` need
  one — a fixed-filter observation, relay-disabled subscriptions and storage-only
  `Publications::open` do not.
- `Events` is `Clone`: cloning copies one `Arc` onto the same shared state, including the same
  background thread. Nothing about `Events` needs to be dropped explicitly. The expiry thread
  keeps running for as long as any clone (or any other strong reference to the private `Inner`,
  of which there are none outside `Events` itself) is alive; dropping the last one runs `Inner`'s
  `Drop`, which wakes the sleeping thread so it observes zero strong references and exits on its
  own — there is no synchronous join and no explicit shutdown call.

## Admitting a record (`update`)

`update(record)` is how Relay, Publications, or any other producer hands `Events` one full
`EventRecord`. Everything it does happens under one internal mutation lock, released again
*before* the output callback runs, so a slow or reentrant callback cannot block another thread's
`update` call or the expiry worker's own `expire` run — the only other place that takes this same
lock — and a callback that calls back into `update` does not deadlock on it (it would still have
to contend for whatever lock the cache itself takes). `seed` never takes this lock at all (see
Seeding a read below):

1. It asks the cache for named support (`EventCache::read_facts`) on the record's own id and
   coordinate — and, for a NIP-09 deletion, every id and coordinate the deletion names — to find
   facts that same-process state alone cannot supply yet (a cold cache, a coordinate winner
   written by an earlier process run).
2. If a record with the same id is already known (from that support or from an earlier `update`),
   `fava_event_model::merge_record` combines them: a signature already held is never replaced by
   an incoming unsigned body, and each relay's observed timestamp only ever moves forward (an
   `Accepted` observation is never downgraded back to merely `intended`).
3. It decides the coordinate winner by `fava_event_model::supersedes` (newer `created_at` wins,
   ties break on the lower event id) and records that winner as a cache fact — an older body
   written after a newer one is already known never becomes current.
4. For a NIP-09 deletion, it reads the cache for every candidate the deletion names by author,
   kind (and, for an addressable kind, the `d` identifier), and marks every one
   `fava_event_model::deletes` actually matches as removed.
5. It checks NIP-40 expiration against the wall clock and the cache's own known deletions, adding
   to the removed set as needed.
6. If nothing about this call would change what is held — the incoming record equals what is
   already known and nothing is being removed — `update` returns immediately: no cache write, no
   output call, no expiry scheduling. A resend of a record `Events` already holds, unchanged, is a
   genuine no-op (see Using it).
7. Otherwise it schedules the record's own expiry deadline, queues the record and its support
   facts to the cache (`EventCache::persist`, expected to make that write immediately visible
   without this call waiting on physical storage) and builds one `EventChange { record,
   superseded, removed }`.
8. The mutation lock is released, then the output sink is called once with that `EventChange`.

`update` performs no signature or id validation: `fava-events` makes no trust judgment on an
admitted record. The producer that brought the record into the process (a relay receiver, a local
publication) owns whatever checks it needs before calling `update`.

## Seeding a read (`seed`)

`seed(filters, pending)` is how `fava-observations` (through the assembly-provided `Seed`
closure) gets a starting read for a new or refiltering observation. It takes the cache's own
matching read (`EventCache::read(filters)`) and a caller-borrowed closure over not-yet-visible
unfinished publications (typically `Publications::pending`), merges their supporting facts
(deletions, coordinate winners) into one `EventFacts`, appends the pending records to the cache's
own, schedules expiry for every returned record that carries an `expiration` tag, and returns the
combined `fava_event_store::CacheRead`. `fava-observations` does the actual filter matching,
admission and limiting over what `seed` returns; `Events` holds no second filter matcher, no
body-query store and no view registration of its own. `seed` takes no mutation lock: it can run
concurrently with `update` and with other `seed` calls, at the cost of a possible race between a
concurrent write and a read that is already in flight — `fava-observations`' own live refresh on
the next `EventChange` is what keeps a long-lived view eventually consistent, not an atomic
handoff here.

## Errors

Neither `update` nor `seed` returns a `Result`: there is no `fava-events`-specific error type.
A `fava_event_store::EventCache::read`/`read_facts`/`persist` failure is absorbed inside that trait's
own implementation — a failing read comes back as an empty `CacheRead`/`EventFacts`, a failing
write is only visible through that cache's own `EventStoreStatus` counters (see
`fava-event-store`'s README) — so a cache outage shows up here as "nothing known" rather than as
an error `Events` surfaces.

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

Supersession replaces the current body for ordinary filters; a resend of an unchanged record is a
genuine no-op, firing the output sink zero times:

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

// Resending the exact same record Events already holds changes nothing, so it
// fires the sink zero more times: a second `recv` would block forever here.
events.update(second);
assert!(changes.try_recv().is_err());
```

Neither this example nor `Events::new` needs `#[tokio::main]` or any Tokio runtime: the expiry
worker is a plain OS thread, started once and ended once the last `Events` clone drops.
