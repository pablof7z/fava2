# fava-observations

Owns event reads: filters, final selection, limits, live results and the records each observation
holds. A `Seed` closure supplies candidate records for `observe`, `query` and `count` to select
over; `Observations` does its own matching, admission, ordering and limiting against whatever that
closure returns, and reads neither physical storage nor a relay itself. Its own live filters are
the one surface another crate can drive relay demand from — `fava-observations` itself owns no
routing and retains no relay REQ.

## State and ownership

- `Observations` is a cheap `Clone` handle onto one shared, privately held registry: every
  still-live view, pruned of dead entries on every incoming change, and a reverse index from event
  id to every view currently holding that record, used so an incoming change only has to reselect
  views it can actually affect rather than every live view. `Observations::new()` (and the
  equivalent `Default`) creates a fresh, independent, empty registry — cloning an existing
  `Observations` is what shares one set of views; constructing a new one never does.
- Each `observe` call allocates one view the shared registry references only weakly; the registry
  does not keep it alive on its own. The returned `Observation` is the one strong owner. Dropping
  it, or calling its `close()` explicitly (see Closing an observation below), ends that view —
  both run the same closing logic, exactly once.
- A view tracks its own live `filters` and `records`, a lock serializing its own refresh calls (an
  incoming change and a live-filter change racing on the same view do not interleave), and, only
  for a live-filter request, the background task driving its refilter loop.

## Seeding and the `Seed` closure

`Seed` is `Arc<dyn Fn(&[Filter]) -> fava_event_store::CacheRead + Send + Sync>`: a caller-supplied
closure that turns a filter set into a `fava_event_store::CacheRead` of candidate records and their
supporting facts. Every call into this crate that needs candidates — `observe`, `query`, `count`,
and a view's own refilter/refresh —
takes filter `limit`s out before calling `Seed` and reapplies them only after combining every
candidate source, so a limited filter is never short-changed by a seed source that could not see
records another source already supplied.

## Requesting records: `Request`

```text
pub enum Request {
    Fixed(Arc<[Filter]>),
    Live(Live<Vec<Filter>>),
}
impl Request {
    fn live(filters: Live<Vec<Filter>>) -> Self
}
impl From<Filter> for Request
impl From<Vec<Filter>> for Request
impl<const N: usize> From<[Filter; N]> for Request
```

`observe` accepts anything `Into<Request>`: a bare `Filter`, a `Vec<Filter>`/array of `Filter`, or
an explicit `Request::live(filters)` wrapping a `Live<Vec<Filter>>` the caller (or a derived input,
such as `LiveFilter`'s union) can change later. Only `Request::Live` spawns anything: a
`Request::Fixed` observation never watches for refiltering and needs no Tokio runtime at all; a
live one spawns one `tokio::task` per observation that wakes on `filters.changes()` and calls the
view's refresh with the new filter set each time, so observing with live filters does need a
runtime. `query` and `count` take plain `&[Filter]` — they have no live form.

## API

```text
pub type Seed = Arc<dyn Fn(&[nostr::Filter]) -> fava_event_store::CacheRead + Send + Sync>;

impl Observations { // Clone, Default
    fn new() -> Self
    /// A weak-referencing EventChangeCallback: holding it alone does not keep this registry alive.
    fn receiver(&self) -> fava_event_model::EventChangeCallback
    fn observe(
        &self,
        request: impl Into<Request>,
        seed: Seed,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) -> Observation
    fn query(
        &self,
        filters: &[nostr::Filter],
        seed: &Seed,
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<fava_event_model::EventRecord>
    fn count(
        &self,
        filters: &[nostr::Filter],
        seed: &Seed,
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> u64
}

pub struct Observation; // not Clone
impl Observation {
    fn records(&self) -> fava_live::Live<Arc<[fava_event_model::EventRecord]>>
    fn filters(&self) -> fava_live::Live<Vec<nostr::Filter>>
    fn close(&self)
}
impl Drop for Observation // calls close()
```

`receiver()` returns a `fava_event_model::EventChangeCallback`: a plain function any producer of
`EventChange`s can call directly to drive this registry's views. It closes over a weak reference to
the shared registry: if every `Observations` clone has been dropped, a change arriving afterward
silently does nothing instead of erroring or panicking — there is nothing left to update.

`query` and `count` are one-shot: they read a seed, select, and return, retaining nothing and
registering no view. `count` strips every filter's `limit` before selecting (so a `limit`-bounded
filter does not undercount) and returns the distinct-record count as `u64`.

`admitted_relays` is fixed for the whole lifetime of one `observe`/`query`/`count` call — it is not
a live input. `None` admits every combined record regardless of its relay facts; `Some(set)`
keeps only records with at least one relay key (confirmed or merely intended — an intended relay
with no observed timestamp still counts) in that set. It is meant to carry
`fava_scope::ResolvedScope::admitted_relays()` straight through (see that crate's README).

## Selection: supersession, deletion, expiry, limits

`select` is the one place every read (`observe`'s initial seed, its every later refresh, `query`
and `count`) decides what is actually returned, from a seed's records and its `EventFacts` facts
plus any locally re-derived ones (a deletion or coordinate-replaceable event that shows up as a
candidate body contributes its own deletion/`latest_versions` fact too, even if the seed's own `EventFacts`
missed it):

- Records with the same id are merged (`fava_event_model::merge_record`) rather than duplicated.
- A record whose NIP-40 `expiration` has passed, or that a known NIP-09 deletion targets, is
  dropped outright — for every filter, with no exemption.
- A record superseded at its coordinate is dropped from an *ordinary* filter match, but kept for a
  filter whose `ids` names that exact event id: an exact-id view is the one case where an older
  body survives being superseded (not deletion or expiry — see the worked example in
  `docs/specs/observations.md`). "Superseded" here means either named in the triggering change's
  own `superseded` set or currently dominated by `EventFacts.latest_versions`'s coordinate winner.
- Surviving records are sorted newest-`created_at`-first, lowest-id-first on a tie (the same order
  `supersedes` uses to pick a winner), then each filter independently takes up to its own `limit`
  from that order and the results are unioned — so two filters in one request can each keep their
  own count of matches without one starving the other.

## Live refresh and why a body can outlive the cache

An `observe`d view remembers its own currently-held records across refreshes. On every refresh
(an incoming `EventChange`, or a live filter changing) the view re-seeds from the `Seed` closure,
then appends its *previously held* records to those candidates before selecting again — so a body
the backend has since evicted is not lost: appending it as a candidate lets `select` re-admit it
through whichever filter actually matches it on this pass. `select` still requires a current
filter match for every record it returns; the one exemption is that an exact-id filter keeps its
match through supersession, never through deletion or expiry, and never without matching at all.
An incoming change's own `record`, `superseded` and `removed` are spliced into that same re-seed's
candidates directly, with no cache read beyond the one re-seed already performed: `removed` ids
are dropped from the candidate set outright, and a removed id is pruned from the shared holder
index.

`Observations::update` (driven by the `EventChangeCallback` from `receiver()`) does not reselect every live
view on every change: it refreshes only views that already hold the incoming record's own id
(regardless of whether their filters would currently match it), views already holding an id the
change superseded or removed, views whose live filters match the incoming record, and views
holding a record the incoming event supersedes or deletes. A no-op refresh (nothing in the view's
records or filters actually changed) does not bump either
`Live` value's revision, so an idle watcher is never woken for nothing.

## Closing an observation

`Observation::close()` (also run by `Drop`) is idempotent and does, once: aborts the live-refilter
task if one was spawned, closes the `records` and `filters` `Live` values (so an outstanding
`changes()` waiter on either ends rather than hanging), and removes the view from the shared
registry — both its own entry and every holder-index entry naming it — so a later change never
considers it again. A closed `Observation` stays closed; a caller needing the same filters again
calls `observe` once more.

## Using it

```rust
use std::sync::Arc;
use fava_event_model::{EventChange, EventRecord};
use fava_event_store::CacheRead;
use fava_observations::{Observations, Seed};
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
let views = Observations::new();
// This host has no stored seeds; incoming changes still update its live views.
let seed: Seed = Arc::new(|_| CacheRead::default());
let latest = views.observe(Filter::new().kind(Kind::Metadata), seed.clone(), None);
let exact = views.observe(Filter::new().id(first.id()), seed, None);
let receive = views.receiver();
receive(EventChange { record: Some(first.clone()), ..Default::default() });
receive(EventChange {
    record: Some(second.clone()),
    superseded: [first.id()].into(),
    ..Default::default()
});
assert_eq!(latest.records().snapshot()[0].id(), second.id());
assert_eq!(exact.records().snapshot()[0].id(), first.id());

// Dropping the exact-id observation closes it and removes it from the shared
// registry other incoming changes consult. It has no effect on `query()`, which
// is a one-shot read of the seed (always empty here) and never consults the
// registry at all — `query()` returns nothing before and after this drop.
drop(exact);
```

The empty seed above makes this example independent of a storage implementation.

`admitted_relays` restricts which relay facts count, independently of ordinary filter matching:

```rust
use std::collections::BTreeSet;
use std::sync::Arc;
use fava_event_model::{EventChange, EventRecord};
use fava_event_store::CacheRead;
use fava_observations::{Observations, Seed};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

let keys = Keys::generate();
let event = EventBuilder::new(Kind::TextNote, "gm")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&keys).unwrap();
let admitted_relay = RelayUrl::parse("wss://admitted.example").unwrap();
let other_relay = RelayUrl::parse("wss://other.example").unwrap();
// Observed by `other_relay` only, not by `admitted_relay`.
let record = EventRecord::new(
    Arc::new(event.into()),
    [(other_relay, Some(Timestamp::now()))].into(),
);

let views = Observations::new();
let seed: Seed = Arc::new(|_| CacheRead::default());
let unrestricted = views.observe(Filter::new().kind(Kind::TextNote), seed.clone(), None);
let scoped = views.observe(
    Filter::new().kind(Kind::TextNote),
    seed,
    Some(BTreeSet::from([admitted_relay])),
);
views.receiver()(EventChange { record: Some(record), ..Default::default() });

assert_eq!(unrestricted.records().snapshot().len(), 1);
assert!(scoped.records().snapshot().is_empty()); // not observed on an admitted relay
```
