# fava-observations

`fava-observations` maintains live filtered lists of Nostr event bodies. Callers supply stored
records through `Seed` and later changes through `change_callback()`.

It owns:

- Filter matching and affected-observation routing.
- Scoped relay admission.
- Seed limits, event ordering and deduplication.
- Held event bodies and replacement disposition.
- Observation changes and lifetime.

## How it works

Registration indexes one required constraint from each filter: event ID, author, tag or kind.
An arrival prepares its searchable tags once, looks up candidate filters and checks each in full.
Filters with no indexable constraint participate in every arrival. Held-ID and coordinate indexes
route replacement, deletion and expiry effects to existing results.

An arrival can add an event body, upgrade its signature or remove an affected body.
Relay associations decide admission; the result contains event bodies. A snapshot changes only
when those bodies, their membership or their order change.

Results use descending `created_at` order and ascending event ID on ties.

## Open an observation

`FavaObservations::new()` creates a registry. Cloning it shares that registry; another constructor
creates an independent registry. `observe(filters, seed, admitted_relays)` returns an `Observation`
with `events() -> Live<Arc<[Arc<Event>]>>` and `filters() -> Live<Vec<Filter>>`.

`filters` accepts a single `nostr::Filter`, a vector or array of filters, or
`FilterInput::live(Live<Vec<Filter>>)`.

`Seed` is an `Arc<dyn Fn(&[Filter]) -> CacheRead + Send + Sync>`. It supplies stored records and
resolved `replaced`/`removed` IDs. `fava-observations` requests candidates with filter limits removed,
applies admission, selects each filter's limited seed, then combines the results by event ID.

**Limits cap the seed.** Every later matching arrival can join the observation, including events
older than its seed and observations opened with `limit(0)`. The list can grow past the limit.

`admitted_relays` fixes admission for the observation's lifetime. `None` accepts any matching
record. `Some(set)` requires an association with a relay in that set; an intended relay with
no observation timestamp also qualifies. Once admitted, a held body remains eligible when another
relay contributes the same event.

```rust
use std::sync::Arc;
use fava_event_model::{EventChange, EventRecord};
use fava_event_store::CacheRead;
use fava_observations::{FavaObservations, Seed};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

let keys = Keys::generate();
let body = |at: u64| {
    let signed = EventBuilder::new(Kind::TextNote, at.to_string())
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(&keys).unwrap();
    EventRecord::new(Arc::new(signed.into()), Default::default())
};
let stored = body(10);
let initial = stored.clone();
let seed: Seed = Arc::new(move |_| CacheRead {
    records: vec![initial.clone()],
    ..Default::default()
});
let observations = FavaObservations::new();
let view = observations.observe(Filter::new().kind(Kind::TextNote).limit(1), seed, None);
assert_eq!(view.events().snapshot()[0].id, stored.id());

let receive = observations.change_callback();
receive(EventChange { event: Some(body(1)), ..Default::default() });
assert_eq!(view.events().snapshot().len(), 2); // The older live arrival joins too.

// A relay-only contribution preserves the event-list revision.
let revision = view.events().revision();
let relay = RelayUrl::parse("wss://relay.example").unwrap();
receive(EventChange {
    event: Some(EventRecord::new(
        Arc::clone(stored.event()),
        [(relay, Some(Timestamp::now()))].into(),
    )),
    ..Default::default()
});
assert_eq!(view.events().revision(), revision);
```

## Apply event changes

`change_callback() -> EventChangeCallback` accepts `fava_event_model::EventChange`:

- `event`: a new event or a same-ID contribution.
- `replaced`: replaced event IDs.
- `removed`: deleted or expired event IDs.
- `deletions`: interpreted author-qualified ID targets and coordinate cutoffs.

A same-ID signature upgrade updates the held body. Additional relay associations and timestamps
preserve the event-list revision when admission and selected bodies stay unchanged.

An exact-ID filter retains its named version through replacement. Other filters stop selecting
that version, even when the newer body does not match their predicates. A held version keeps its
replacement disposition across later updates and filter changes. Deletion and expiry remove it
from every filter.

Deleting one of 20 events leaves 19. Later matching arrivals can grow the list again. Ordinary
event changes apply directly to held state.

`events()` provides immutable snapshots and change wakes through `Live`. Several changes can
coalesce into one wake; readers take the latest snapshot after waking.

## Change filters

`FilterInput::live` follows a caller-supplied `Live<Vec<Filter>>` through a Tokio task. A filter
change replaces routing entries, rematches held bodies, and reads a new limited seed. Still-matching
held bodies remain, even when their count exceeds the new seed limit.
Resolved replacement/removal IDs supplied with the seed also constrain those held bodies.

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

## Query or count events

`query(filters, &seed, admitted_relays) -> Vec<Arc<Event>>` performs a one-shot read. Each filter
selects independently up to its own limit; the result is their deduplicated union.
`count` returns the distinct matching-event count as `u64` and ignores filter limits.

## Close an observation

Dropping `Observation` or calling `close()` removes its routing and held-membership registrations,
ends its filter-following task, and closes both live values. Existing snapshots remain readable.
Repeated `close()` calls have no additional effect.

A view retains its selected bodies independently of its source's later retention. The change
callback holds the registry weakly; open observations keep it alive after other
`FavaObservations` handles are dropped.
