# fava-event-model

Shared Nostr event values and pure helpers for version ranks, NIP-09 targets, filter matching and
merging copies of an event.

`EventRank` identifies a coordinate winner by ID and `created_at`. `CoordinateState` carries that
rank and a deletion cutoff. `DeletionTarget` represents an interpreted ID/author target or
coordinate/time cutoff.

## EventWithRelays

`Event` is `fava_primitives::Event`. `EventWithRelays { event: Arc<Event>, relays: BTreeSet<RelayUrl> }`
pairs one event with the relays that accepted it (answered `OK` true) or showed it (returned it on
a REQ). A relay an event is merely intended for is not in `relays`; delivery targets belong to the
publisher. `id()` reads the event's id. It is `Clone` and compares by value.

`created_at` is an immutable hashed event field. A same-ID signature upgrade and additional
relays do not create another event.

## Resolved changes

`EventCallback` receives an `EventWithRelays`. `EventInput::record` (an `EventRecorder`) receives
one too, with an optional `EventContinuation` that `fava-events` runs on its worker after handling
the arrival: `Some(Arc<Event>)` when the event is valid and kept or already held, `None` when it
was rejected, deleted or expired. `EventStopCallback` receives the ID of an event
whose publication was stopped. `EventChangeCallback` receives
`EventChange { event, superseded, replaces, deletes }`, fully resolved by its producer.
`replaces` lists the older versions `event` supersedes; `superseded` marks `event` itself as an
older version of its coordinate; `deletes` lists deleted or expired IDs. `event` is an optional
`EventWithRelays`, absent when the change only replaces or deletes. `deletion_targets`
interprets an incoming NIP-09 event as author-qualified ID targets and coordinate cutoffs.

`merge(held, incoming)` unions two copies' relays and keeps a signed copy over an unsigned one.
`pointer(change)` is the coordinate pointer a change sets: its event's coordinate and rank, unless
the change is `superseded`. The cache and its backends derive pointers and deletion markers
(`deletion_targets`) from a change with these two rules.

## Expiry

Receivers apply the resolved replacement and deletion IDs in `EventChange`. One free function
carries the rule that applies to a single event:

- `expired(event: &Event, now: Timestamp) -> bool` — whether a NIP-40 `expiration` tag on `event`
  is in the past at `now`.

Filter matching (`matches_filter`, `PreparedEvent`) is in `fava-primitives`.

## Using it

### Track the relays that accepted or showed an event

```rust
use std::collections::BTreeSet;
use std::sync::Arc;

use fava_event_model::{EventWithRelays, merge};
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{KIND_TEXT_NOTE, PublicKey, RelayUrl};

let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)
.unwrap();
let event = Arc::new(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("gm").finalize(author).unwrap());
let first = RelayUrl::parse("wss://first.example").unwrap();
let second = RelayUrl::parse("wss://second.example").unwrap();

// A relay accepted the event (OK true), another returned it on a REQ.
let mut held = EventWithRelays { event: Arc::clone(&event), relays: BTreeSet::from([first.clone()]) };
let shown = EventWithRelays { event, relays: BTreeSet::from([second.clone()]) };
merge(&mut held, &shown);

assert_eq!(held.relays, BTreeSet::from([first, second]));
assert_eq!(held.id(), shown.id());
```

### Check NIP-40 expiration

```rust
use fava_event_model::expired;
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{KIND_TEXT_NOTE, PublicKey, Tag, Timestamp};

let author = PublicKey::from_hex(
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
)
.unwrap();
let event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("ephemeral note")
    .tag(Tag::expiration(Timestamp::from_secs(1_000)))
    .created_at(Timestamp::from_secs(500))
    .finalize(author).unwrap();

assert!(!expired(&event, Timestamp::from_secs(999)));
assert!(expired(&event, Timestamp::from_secs(1_001)));
```
