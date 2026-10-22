# fava-observations

`fava-observations` keeps filtered Nostr event selections live. Each observation delivers added
or updated events and removed event IDs, starting with a limited stored seed. It owns filter
matching, relay admission and the events each observation holds.

## How it works

Opening an observation registers its filters and selects its seed. New events are routed to
candidate filters by event ID, author, kind or tag, then checked against the complete filter.
Held-event ID and coordinate membership route effects to the observations that already hold
the affected events.

Signature updates and removals reuse held event-ID membership. A relay-only update tests matching
only for observations that its new relay URL makes eligible and that do not hold the event.
Replacement removes the old version where appropriate and matches the new event against filters.

## Open an observation

`FavaObservations::new(events)` creates a registry over a `fava_events::FavaEvents` and installs,
through `FavaEvents::on_change`, the callback that delivers its resolved changes. Create one per
`FavaEvents`; cloning it shares that registry. `observe(filters, admitted_relays)` returns an
`Observation`.

`filters` accepts a single `nostr::Filter`, a vector or array of filters, or
`FilterInput::live(Live<Vec<Filter>>)`. Each filter selects independently; their union contains
each event ID once.

Opening seeds from `FavaEvents::query` for the requested filters: candidate events, their relay
URLs for admission, and resolved replaced/removed event IDs.

Each filter's limit bounds its stored seed. Later matching arrivals join regardless
of that limit, including arrivals older than the seed and observations opened with `limit(0)`.
For example, a seed of 20 events can grow to 21 and beyond.

```rust,ignore
let events = FavaEvents::new(publications.clone(), cache);
let observations = FavaObservations::new(events.clone());
let observation = observations.observe(Filter::new().kind(Kind::TextNote).limit(20), None);
```

`admitted_relays` fixes relay admission for the observation's lifetime. `None` accepts every
matching event. `Some(set)` requires an intended or observed relay in that set. An event keeps
its admission once held.

The registry receives resolved event changes from `FavaEvents`: events with relay URLs for
admission, replaced IDs, removed IDs, and interpreted author-qualified deletion targets or
coordinate cutoffs. The installed callback holds the registry weakly; open observations keep it
alive.

## Consume observation changes

An observation delivers two kinds of information:

- Added or updated events, identified by event ID.
- Removed event IDs.

The initial seed is delivered as additions through this same change path. Apply removals by ID
and use additions or updates to insert or replace the corresponding event:

```text
Pseudocode — maintaining an event map from observation changes:

on change:
    for each removed event ID:
        events.remove(ID)
    for each added or updated event:
        events[event.id] = event
```

A signature upgrade is delivered as an updated event under the same ID.

An exact-ID filter keeps its named version through replacement. Other filters remove that version
even when its replacement has different tags or fails their other predicates. Deletion and expiry
remove the event even from exact-ID observations. Interpreted deletion effects also reach held
events after cache eviction.

Deleting one of 20 events leaves 19. Later matching arrivals can grow the selection again.

## Change filters

`FilterInput::live` follows a supplied `Live<Vec<Filter>>` and requires a Tokio runtime. Changing it
updates the observation's registered filters, rematches held events and requests a new limited
seed. Still-matching held events survive, including events evicted from the cache; the limit
applies to the new seed rather than their combined membership.

```rust,ignore
let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let observation = observations.observe(FilterInput::live(filters.live()), None);

filters.set(vec![Filter::new().kind(Kind::Metadata)])?;
```

`filters()` exposes the filters currently in effect as `Live<Vec<Filter>>`.
After a refilter, a held replaced event is retained only by filters that explicitly name its ID
and whose other predicates still match.

## Query events

`query(filters, admitted_relays) -> Vec<Arc<Event>>` performs a one-shot selection.
Each filter applies its own limit before results are combined by event ID. Results are ordered
by descending `created_at`, then ascending event ID on ties.

```rust,ignore
let filters = [Filter::new().kind(Kind::TextNote).limit(20)];
for event in observations.query(&filters, None) {
    println!("{}: {}", event.id, event.content);
}
```

## Close an observation

Dropping `Observation` or calling `close()` ends its delivery, removes its registrations and
stops following its live filters. Open observations keep the registry alive after other
`FavaObservations` handles are dropped.
