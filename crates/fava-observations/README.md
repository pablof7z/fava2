# fava-observations

Owns live filtered results and the records each observation holds. A `Seed` closure supplies
records and supporting event facts for `observe`, `query` and `count`. fava-observations applies
its filters, relay admission, ordering and limits through `fava_event_model::select_records`.

This README describes the target live-update behavior. Current Rust still uses `EventFacts` and
reseeds affected views on incoming changes; that path is to be replaced with direct held-record
updates. The existing entry-point examples below illustrate matching and retention, not a promise
that the target cache keeps today's `CacheRead` fields.

## State and ownership

- `FavaObservations` is a cheap `Clone` handle onto a shared registry of views. `FavaObservations::new()`
  (and the equivalent `Default`) creates independent state; cloning an existing `FavaObservations` is
  what shares one registry.
- `observe` returns the `Observation` that owns its view: dropping it, or calling its `close()`
  explicitly (see Closing an observation below), ends that view.
- Each view tracks its own live `filters` and `records`; its refresh runs serially, so an incoming
  change and a live-filter change never interleave. A live-filter view also holds the background
  task driving its refilter loop.

## Seeding and the `Seed` closure

`Seed` is `Arc<dyn Fn(&[Filter]) -> fava_event_store::CacheRead + Send + Sync>`: a caller-supplied
closure that supplies candidates for initial observation seeding, `query`, `count` and live-filter
changes. The supplied function may call `FavaEvents::query`, which returns coherent event records
by querying its cache and a caller-supplied additional query. The same pure selector is used here
for observation-specific relay admission and live changes. Limits apply after records from all
sources are combined; count ignores them. `CacheRead` and `EventFacts` remain the implemented
contract; the separate targeted-metadata design remains future work.

An ordinary incoming event change does not call `Seed` again. fava-observations owns any coalescing
of work for the same view; this is not a reason to batch fava-events input.

## Requesting records: `FilterInput`

```text
pub enum FilterInput {
    Fixed(Arc<[Filter]>),
    Live(Live<Vec<Filter>>),
}
impl FilterInput {
    fn live(filters: Live<Vec<Filter>>) -> Self
}
impl From<Filter> for FilterInput
impl From<Vec<Filter>> for FilterInput
impl<const N: usize> From<[Filter; N]> for FilterInput
```

`observe` accepts anything `Into<FilterInput>`: a bare `Filter`, a `Vec<Filter>`/array of `Filter`, or
an explicit `FilterInput::live(filters)` wrapping a `Live<Vec<Filter>>` the caller can change later.
`FilterInput::Fixed` keeps its filter set constant while event-fact changes update the view's records.
`FilterInput::Live` also follows changes to the caller's `Live<Vec<Filter>>` through a Tokio task.
`query` and `count` evaluate a plain `&[Filter]` once.

## API

```text
pub type Seed = Arc<dyn Fn(&[nostr::Filter]) -> fava_event_store::CacheRead + Send + Sync>;

impl FavaObservations { // Clone, Default
    fn new() -> Self
    /// Holds the registry only weakly: a view's own `Arc` into the registry, not this
    /// callback, is what keeps it alive after the last `FavaObservations` clone drops.
    fn change_callback(&self) -> fava_event_model::EventChangeCallback
    fn observe(
        &self,
        filter_input: impl Into<FilterInput>,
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

`change_callback()` returns a `fava_event_model::EventChangeCallback`: a plain function any producer of
`EventChange`s can call directly to update this registry's active views. It closes over a weak
reference to the shared registry, so it keeps updating views for as long as any `FavaObservations`
clone or any outstanding `Observation` keeps that registry alive; once none do, a change arriving
afterward is simply ignored.

`query` and `count` each read a seed, select, and return the result directly. `count` strips every
filter's `limit` before selecting (so a `limit`-bounded filter does not undercount) and returns the
distinct-record count as `u64`.

`admitted_relays` is fixed for the whole lifetime of one `observe`/`query`/`count` call. `None`
admits every combined record regardless of its relay facts; `Some(set)` keeps only records with at
least one relay key (confirmed or merely intended — an intended relay with no observed timestamp
still counts) in that set.

## Selection: replacement, deletion, expiry, limits

Initial reads and later live changes preserve the same selection semantics. fava-events supplies
resolved replacement/deletion/expiry changes and candidate-specific metadata; fava-observations
applies them to its held records without keeping a second collection of deletion events:

- Records with the same id merge into one (`fava_event_model::merge_record`).
- A record whose NIP-40 `expiration` has passed, or that a known NIP-09 deletion targets, is
  dropped for every filter.
- A record replaced at its coordinate is dropped from an *ordinary* filter match, but kept for a
  filter whose `ids` names that exact event id: an exact-id filter keeps its match through
  replacement, not through deletion or expiry (see the worked example in
  `docs/specs/observations.md`). "Replaced" here means either named in the triggering change's
  own resolved replacement information or dominated by the winner resolved for a seed candidate.
- Surviving records are sorted newest-`created_at`-first, lowest-id-first on a tie (the same order
  `replaces` uses to pick a winner), then each filter independently takes up to its own `limit`
  from that order, and the results are unioned.

## Live refresh and why a body can outlive the cache

An observed view owns its held bodies independently of cache retention. Incoming changes merge
the incoming record and apply resolved replacements, deletions and expirations directly to
those held bodies. A later deletion must remove a matching held body even if the cache already
evicted it: fava-events' interpreted change retains enough target/author/coordinate information to
match that body against the resolved deletion effect. Observation membership is this crate's
responsibility; generic deletion interpretation is fava-events'.

Deletion does not fetch an older candidate to fill a limit. Twenty held events become nineteen
when one is deleted. Future matching arrivals still update the view normally. Initial seeding,
one-shot queries and filter changes remain separate reasons to read candidates; no deletion
refill or full cache reread hides inside an ordinary live update.

An incoming `EventChange`, delivered through `change_callback()`, refreshes only the views it can
actually affect: views already holding the incoming record's own id (regardless of whether their
filters would currently match it), views already holding an id the change replaced or removed,
views whose live filters match the incoming record, and views holding a record the incoming event
replaces or deletes. A view's `Live` revision advances only when its records or filters actually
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
use fava_observations::{FavaObservations, Seed};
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
let views = FavaObservations::new();
// An empty seed; incoming changes alone drive these live views.
let seed: Seed = Arc::new(|_| CacheRead::default());
let latest = views.observe(Filter::new().kind(Kind::Metadata), seed.clone(), None);
let exact = views.observe(Filter::new().id(first.id()), seed, None);
let receive = views.change_callback();
receive(EventChange { event: Some(first.clone()), ..Default::default() });
receive(EventChange {
    event: Some(second.clone()),
    replaced: [first.id()].into(),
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
use fava_observations::{FavaObservations, Seed};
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

let views = FavaObservations::new();
let seed: Seed = Arc::new(|_| CacheRead::default());
let unrestricted = views.observe(Filter::new().kind(Kind::TextNote), seed.clone(), None);
let scoped = views.observe(
    Filter::new().kind(Kind::TextNote),
    seed,
    Some(BTreeSet::from([admitted_relay])),
);
views.change_callback()(EventChange { event: Some(record), ..Default::default() });

assert_eq!(unrestricted.records().snapshot().len(), 1);
assert!(scoped.records().snapshot().is_empty()); // not observed on an admitted relay
```
