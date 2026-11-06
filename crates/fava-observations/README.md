# fava-observations

`fava-observations` keeps filtered Nostr event selections live. Each observation delivers added
or updated events and removed event IDs, starting with the cache's limited stored backfill. It owns live filter
matching, relay admission of arrivals and event-ID membership. Callbacks supply shared `Arc<Event>` values
for consumers to retain when they need the events later.

## How it works

Opening an observation registers its filters and selects its backfill. New events are routed to
candidate filters by event ID, author, kind or tag, then checked against the complete filter.
Held-event ID membership routes `replaces` and `deletes` to the observations that already hold
the affected events.

Signature updates and removals reuse held event-ID membership. A relay-only update tests matching
for eligible observations that do not hold the event and whose match has not been remembered.
Replacement removes the old version where appropriate and matches the new event against filters.

Completed matches, including nonmatches, are reused for repeated arrivals in the same relay
admission scope. Registration and filter changes invalidate that work.

## Open and consume an observation

`FavaObservations::new(events)` creates a registry over a `fava_events::FavaEvents` and installs,
through `FavaEvents::on_change`, the callback that delivers its resolved changes. Create one per
`FavaEvents`; cloning it shares that registry. `observe(filters, admitted_relays, backfill, on_change)` returns an
`Observation`.

`filters` is a `Live<Vec<FilterSnapshot>>`: one-instant filters that can change. The app's
`fava::Filter` handle, with its live fields, lives in `fava` and folds to this; the observation
refilters when the list changes. A list that can never change (`Live::fixed`) spawns nothing in
`observe`. Each filter selects independently; their union contains each event ID once.

With the `backfill` argument `false` nothing stored is read, at start or on a filter change: the
observation starts empty, keeps held events that still match, and receives every matching arrival
after that, repeats included. Otherwise opening backfills from `FavaEvents::query` for the requested filters: the cache's answer, with
each event's relay URLs for admission. The cache already holds back replaced and deleted events
(a filter without `ids` sees only a coordinate's current version).

The cache applies each filter's limit to the backfill (500 when a filter has none; an explicit
limit wins, even when larger) and the observation's admitted relays, and may return fewer events
than the limit. `fava-observations` counts and trims nothing. Later matching arrivals join
regardless of that limit, including arrivals older than the backfill and observations opened with
`limit(0)`.

```rust
use std::sync::Arc;
use fava_live::Live;
use fava_observations::FavaObservations;
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
# fn example(events: fava_events::FavaEvents) {
let observations = FavaObservations::new(events);
let observation = observations.observe(
    Live::fixed(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20)]),
    None,
    true,
    Arc::new(|change| {
        for event in &change.added_or_updated {
            println!("{}: {}", event.id, event.content);
        }
        for id in &change.removed {
            println!("removed: {id}");
        }
    }),
);
# }
```

The callback is installed before backfilling; the backfill arrives as one change that finishes
before `observe` returns. Every later store step reaches the callback as one `ObservationChange`:
`added_or_updated` lists the newly selected events and same-ID signature upgrades, `removed` lists
the IDs no longer selected, and the two share no ID. An arriving event that replaces or deletes a
held one lists the new event and the old ID in the same change, so a consumer never holds neither.
A refilter is one change likewise. A step that changes nothing the observation holds sends no
change; new relay associations that preserve selection produce none. A single item allocates
nothing beyond the list's inline slot. Each observation's
callbacks run serially after membership is committed, outside membership and registry locks.

`admitted_relays` fixes relay admission for the observation's lifetime. `None` accepts every
matching event. `Some(set)` requires a relay in that set that accepted or showed the event; an
event no relay has accepted or shown (a publication still waiting for its first acceptance) is not
admitted until one does. An event keeps
its admission once held.

The installed callback holds the registry weakly; open observations keep it
alive.

An exact-ID filter keeps its named version through replacement. Other filters remove that version
even when its replacement has different tags or fails their other predicates. Deletion and expiry
remove the event even from exact-ID observations. A deletion also reaches a held event the cache
evicted, while some holder still has it.
Deleting a held event does not fetch another event to refill the backfill count.

## Change filters

An input that can change requires a Tokio runtime. Changing it
updates the observation's registered filters, rematches held events and requests a new limited
backfill. Still-matching held events survive, including events evicted from the cache while some
holder (usually the app) still has them; the limit applies to the new backfill rather than their
combined membership. Held events the cache's limited read did not return are fetched by ID in
one more query.

```rust,no_run
use fava_live::Value;
use fava_observations::{FavaObservations, ObservationChangeCallback};
use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE};
# fn example(observations: &FavaObservations, on_change: ObservationChangeCallback) {
let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
let observation = observations.observe(filters.live(), None, true, on_change);

filters.set(vec![FilterSnapshot::new().kind(KIND_METADATA)]).unwrap();
# }
```

`filters()` exposes the filters currently in effect as `Live<Vec<FilterSnapshot>>`.
`delivered()` exposes the filters whose changes the callback has all received, as
`Live<Option<Vec<FilterSnapshot>>>`: `None` while a refilter is delivering, then `Some` of the
filters it moved to. `filters()` moves before the change is delivered and `delivered()` after it, so
a set the callback fills reflects exactly the filters `delivered()` names. A refilter to filters
equal to the committed and delivered ones returns at once: no cache read, no wake.
After a refilter, a held replaced event is retained only by filters that explicitly name its ID
and whose other predicates still match.

## Query events

`query(filters, admitted_relays) -> Vec<Arc<Event>>` performs a one-shot read of the cache's
answer: each filter's limit (500 when it has none), relay admission and expiry are the cache's, so
the result can be shorter than a limit. Results are ordered by descending `created_at`, then
ascending event ID on ties.

```rust
use fava_observations::FavaObservations;
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
# fn example(observations: &FavaObservations) {
let filters = [FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20)];
for event in observations.query(&filters, None) {
    println!("{}: {}", event.id, event.content);
}
# }
```

## Map the selection to values

`mapped(f)` returns a `Mapped`: an `on_change` callback, a `Live<BTreeSet<V>>` of the values `f`
gives for the selected events, and `seen`, a `Live<BTreeMap<V, Seen>>` of what the selected events
say about each value. `f` runs once per selected event, a value stays while at least one selected
event gives it, and the set is written only when it differs from the last one. `fava` uses it to
turn a query's result into the values another filter's field takes.

`Seen` holds `events` (how many selected events name the value; one that names it twice counts
once), `newest` and `oldest` (the `created_at` of the newest and the oldest of them). `seen` changes
whenever a selected event is added or removed, and is computed only when read. `By::Count`,
`By::Newest` and `By::Oldest` `order` it as a list; ties go to the value's own order.

```rust
# use fava_observations::{By, Mapped, mapped};
# use fava_primitives::Event;
let Mapped { on_change, values: authors, seen } = mapped(|event: &Event| [event.pubkey]);
// Pass `on_change` to `observe`; `authors` follows the selected events' authors, and
// `By::Count.order(&seen.snapshot())` lists them with the most events first.
# let _ = (on_change, authors, seen);
```

## Close an observation

Dropping `Observation` or calling `close()` ends its delivery, removes its registrations and
stops following its live filters.

```rust
# fn example(observation: fava_observations::Observation) {
observation.close();
# }
```

## Swift

With the `uniffi` feature `ObservationChange` is a Swift object whose `addedOrUpdated()` and
`removed()` copy what changed. See [Swift bindings](../../docs/specs/swift-bindings.md).
