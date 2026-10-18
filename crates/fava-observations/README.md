# fava-observations

Owns event reads: filters, final selection, limits, live results and the records each observation
holds. A `Seed` closure supplies candidate records for `observe`, `query` and `count` to select
over; `Observations` does its own matching, admission, ordering and limiting against whatever that
closure returns.

## State and ownership

- `Observations` is a cheap `Clone` handle onto a shared registry of views. `Observations::new()`
  (and the equivalent `Default`) creates independent state; cloning an existing `Observations` is
  what shares one registry.
- `observe` returns the `Observation` that owns its view: dropping it, or calling its `close()`
  explicitly (see Closing an observation below), ends that view.
- Each view tracks its own live `filters` and `records`; its refresh runs serially, so an incoming
  change and a live-filter change never interleave. A live-filter view also holds the background
  task driving its refilter loop.

## Seeding and the `Seed` closure

`Seed` is `Arc<dyn Fn(&[Filter]) -> fava_event_store::CacheRead + Send + Sync>`: a caller-supplied
closure that turns a filter set into a `fava_event_store::CacheRead` of candidate records and their
supporting facts. Every call into this crate that needs candidates — `observe`, `query`, `count`,
and a view's own refilter/refresh — takes filter `limit`s out before calling `Seed`, and reapplies
them only once every candidate source has been combined.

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
an explicit `Request::live(filters)` wrapping a `Live<Vec<Filter>>` the caller can change later.
`Request::Fixed` fixes the filter set itself: it spawns no refiltering task, but the resulting
view still refreshes on every incoming change like any other (see Live refresh below).
`Request::Live` additionally spawns one `tokio::task` per observation that wakes on
`filters.changes()` and calls the view's refresh with the new filter set each time. `query` and
`count` each select once, from a plain `&[Filter]`, and register no view at all.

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

pub struct Observation;
impl Observation {
    fn records(&self) -> fava_live::Live<Arc<[fava_event_model::EventRecord]>>
    fn filters(&self) -> fava_live::Live<Vec<nostr::Filter>>
    fn close(&self)
}
impl Drop for Observation // calls close()
```

`receiver()` returns a `fava_event_model::EventChangeCallback`: a plain function any producer of
`EventChange`s can call directly to update this registry's active views. It closes over a weak
reference to the shared registry, so it keeps updating views for as long as any `Observations`
clone or any outstanding `Observation` keeps that registry alive; once none do, a change arriving
afterward is simply ignored.

`query` and `count` each read a seed, select, and return the result directly. `count` strips every
filter's `limit` before selecting (so a `limit`-bounded filter does not undercount) and returns the
distinct-record count as `u64`.

`admitted_relays` is fixed for the whole lifetime of one `observe`/`query`/`count` call. `None`
admits every combined record regardless of its relay facts; `Some(set)` keeps only records with at
least one relay key (confirmed or merely intended — an intended relay with no observed timestamp
still counts) in that set.

## Selection: supersession, deletion, expiry, limits

Every read (`observe`'s initial seed, its every later refresh, `query` and `count`) applies the
same selection rules to decide what is actually returned, from a seed's records and its
`EventFacts` facts plus any locally re-derived ones (a deletion or coordinate-replaceable event
that shows up as a candidate body contributes its own deletion/`latest_versions` fact too, even if
the seed's own `EventFacts` missed it):

- Records with the same id merge into one (`fava_event_model::merge_record`).
- A record whose NIP-40 `expiration` has passed, or that a known NIP-09 deletion targets, is
  dropped for every filter.
- A record superseded at its coordinate is dropped from an *ordinary* filter match, but kept for a
  filter whose `ids` names that exact event id: an exact-id filter keeps its match through
  supersession, not through deletion or expiry (see the worked example in
  `docs/specs/observations.md`). "Superseded" here means either named in the triggering change's
  own `superseded` set or currently dominated by `EventFacts.latest_versions`'s coordinate winner.
- Surviving records are sorted newest-`created_at`-first, lowest-id-first on a tie (the same order
  `supersedes` uses to pick a winner), then each filter independently takes up to its own `limit`
  from that order, and the results are unioned.

## Live refresh and why a body can outlive the cache

An `observe`d view remembers its own currently-held records across refreshes. On every refresh (an
incoming `EventChange`, or a live filter changing) the view re-seeds from the `Seed` closure, then
appends its *previously held* records to those candidates before selecting again — so a body the
backend has since evicted remains a candidate for this pass, and selection re-admits it through
whichever filter actually matches it (see Selection above for exactly which filter that can be).
An incoming change's own `record`, `superseded` and `removed` are spliced into that same re-seed's
candidates directly: `removed` ids are dropped from the candidate set outright.

An incoming `EventChange`, delivered through `receiver()`, refreshes only the views it can
actually affect: views already holding the incoming record's own id (regardless of whether their
filters would currently match it), views already holding an id the change superseded or removed,
views whose live filters match the incoming record, and views holding a record the incoming event
supersedes or deletes. A view's `Live` revision advances only when its records or filters actually
changed.

## Closing an observation

`Observation::close()` (also run by `Drop`) is idempotent and runs once: it aborts the
live-refilter task if one was spawned, closes the `records` and `filters` `Live` values (ending an
outstanding `changes()` waiter on either), and removes the view from the shared registry. A caller
needing the same filters again calls `observe` to open a fresh one.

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
// An empty seed; incoming changes alone drive these live views.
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

// Dropping the exact-id observation closes it and removes it from the
// shared registry.
drop(exact);
```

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
