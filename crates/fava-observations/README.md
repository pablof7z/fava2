# fava-observations

`fava-observations` maintains live filtered views of Nostr events. Callers supply current records
through `Seed` and later changes through `change_callback()`. Each observation exposes its selected
records and active filters as live values.

It owns:

- Filter matching and affected-observation routing.
- Per-filter limits, ordering and combined results.
- Held event bodies, relay associations and replacement disposition.
- Observation changes and lifetime.

## How it works

Registration indexes one required constraint from each filter: event ID, author, tag or kind.
An arrival looks up matching index entries, prepares its searchable tag values once, and checks
each candidate filter in full. Filters with no indexable constraint participate in every arrival.
Held-ID and coordinate indexes route replacement, deletion and expiry effects to existing results.

Each filter maintains its own ordered membership. An affected observation merges the incoming
record, applies the supplied effects, and updates those memberships directly. It publishes a new
snapshot only when the combined records change.

## Open an observation

`FavaObservations::new()` creates a registry. Cloning it shares that registry; another constructor
creates an independent registry. `observe(filters, seed, admitted_relays)` returns an `Observation`
with `records() -> Live<Arc<[EventRecord]>>` and `filters() -> Live<Vec<Filter>>`.

`filters` accepts a single `nostr::Filter`, a vector or array of filters, or
`FilterInput::live(Live<Vec<Filter>>)`.

`Seed` is an `Arc<dyn Fn(&[Filter]) -> CacheRead + Send + Sync>`. It supplies initial records and
resolved `replaced`/`removed` IDs. `fava-observations` calls it with filter limits removed, then
applies each filter's limit to the combined records.

`admitted_relays` fixes admission for the observation's lifetime. `None` accepts any matching
record. `Some(set)` requires at least one relay association in that set; an intended relay with
no observation timestamp also qualifies.

```rust
use std::sync::Arc;
use fava_event_model::{EventChange, EventRecord};
use fava_event_store::CacheRead;
use fava_observations::{FavaObservations, Seed};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

let signed = EventBuilder::new(Kind::TextNote, "hello")
    .finalize(&Keys::generate()).unwrap();
let event = EventRecord::new(Arc::new(signed.into()), Default::default());
let initial = event.clone();
let seed: Seed = Arc::new(move |_| CacheRead {
    records: vec![initial.clone()],
    ..Default::default()
});
let observations = FavaObservations::new();
let view = observations.observe(Filter::new().kind(Kind::TextNote), seed.clone(), None);
assert_eq!(view.records().snapshot()[0].id(), event.id());

// A later arrival adds a relay association to the held event.
let relay = RelayUrl::parse("wss://relay.example").unwrap();
let receive = observations.change_callback();
receive(EventChange {
    event: Some(EventRecord::new(
        Arc::clone(event.event()),
        [(relay.clone(), Some(Timestamp::now()))].into(),
    )),
    ..Default::default()
});
assert_eq!(view.records().snapshot().len(), 1);
assert!(view.records().snapshot()[0].relays().contains_key(&relay));

// One-shot reads use the supplied source independently of the live view.
let filters = [Filter::new().kind(Kind::TextNote).limit(0)];
assert!(observations.query(&filters, &seed, None).is_empty());
assert_eq!(observations.count(&filters, &seed, None), 1);
```

## Apply event changes

`change_callback() -> EventChangeCallback` accepts `fava_event_model::EventChange`:

- `event`: a new event or a same-ID contribution.
- `replaced`: replaced event IDs.
- `removed`: deleted or expired event IDs.
- `deletions`: interpreted author-qualified ID targets and coordinate cutoffs.

Same-ID contributions merge signatures and relay associations into held records. Relay admission
uses the accumulated associations, so an arrival from another relay preserves an earlier admitted
association.

An exact-ID filter retains its named version through replacement. Other filters stop selecting
that version, even when the newer body does not match their predicates. A held version keeps its
replacement disposition across later updates and filter changes. Deletion and expiry remove it
from every filter.

Deleting one of 20 selected events leaves 19. Each filter's vacant place stays vacant until a
matching arrival or a filter change supplies a new selection, even if another filter holds a
matching body. Ordinary event changes apply to held state without calling `Seed` again.

`records()` provides immutable snapshots and change wakes through `Live`. Several updates can
coalesce into one wake; readers take the latest snapshot after waking. Duplicate contributions
that leave the records unchanged preserve the live revision.

## Change filters

`FilterInput::live` follows a caller-supplied `Live<Vec<Filter>>` through a Tokio task. A filter
change replaces that observation's routing entries, reads a new seed, and reselects its records.

```rust
# #[tokio::main]
# async fn main() {
use std::sync::Arc;
use fava_event_store::CacheRead;
use fava_live::Value;
use fava_observations::{FilterInput, FavaObservations, Seed};
use nostr::prelude::{Filter, Kind};

let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let seed: Seed = Arc::new(|_| CacheRead::default());
let observation = FavaObservations::new().observe(FilterInput::live(filters.live()), seed, None);
let mut changed = observation.filters().changes();
filters.set(vec![Filter::new().kind(Kind::Metadata)]).unwrap();
changed.changed().await.unwrap();
assert_eq!(observation.filters().snapshot()[0].kinds, Filter::new().kind(Kind::Metadata).kinds);

observation.close();
assert!(changed.changed().await.is_err());
# }
```

## Query or count records

`query(filters, &seed, admitted_relays) -> Vec<EventRecord>` performs a one-shot read and selection.
`count` returns the distinct matching-event count as `u64` and ignores filter limits.

Results use descending `created_at` order and ascending event ID on ties. Each filter selects
independently up to its own limit; the result is their deduplicated union. Relay admission happens
before limits. Resolved replacement/removal IDs supplied with the seed also constrain held bodies
during a live refilter.

## Close an observation

Dropping `Observation` or calling `close()` removes its routing and held-membership registrations,
ends its filter-following task, and closes both live values. Existing snapshots remain readable.
Repeated `close()` calls have no additional effect.

A view retains its selected bodies independently of its source's later retention. The change
callback holds the registry weakly; open observations keep it alive after other
`FavaObservations` handles are dropped.
