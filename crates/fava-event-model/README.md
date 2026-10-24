# fava-event-model

Shared Nostr event values and pure helpers for version ranks, NIP-09 targets, filter matching and
merging copies of an event.

`EventRank` identifies a coordinate winner by ID and `created_at`. `CoordinateState` carries that
rank and a deletion cutoff. `DeletionTarget` represents an interpreted ID/author target or
coordinate/time cutoff.

## Event and EventWithRelays

- `Event` is one ordinary Nostr event: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content`,
  and `sig: Option<Signature>`. The signature is absent while a locally created event is still
  waiting to be signed; everything else is already fixed. `coordinate()` returns the
  replaceable/addressable `Coordinate` this event belongs to (`None` for an ordinary event).
  `to_signed_event()` returns the wire `nostr::Event` once `sig` is `Some`, `None` otherwise.
  `From<nostr::Event>` builds an `Event` from a signed wire event.
- `EventWithRelays { event: Arc<Event>, relays: BTreeSet<RelayUrl> }` pairs one event with the
  relays that accepted it (answered `OK` true) or showed it (returned it on a REQ). A relay an
  event is merely intended for is not in `relays`; delivery targets belong to the publisher.
  `id()` reads the event's id. It is `Clone` and compares by value.

`created_at` is an immutable hashed event field. A same-ID signature upgrade and additional
relays do not create another event.

`Event` implements `Serialize`/`Deserialize`.

## Resolved changes

`EventCallback` receives an `EventWithRelays`. `EventStopCallback` receives the ID of an event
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

## Expiry and filter rules

Receivers apply the resolved replacement and deletion IDs in `EventChange`. Two free functions
carry the rules that apply to a single event:

- `expired(event: &Event, now: Timestamp) -> bool` — whether a NIP-40 `expiration` tag on `event`
  is in the past at `now`.
- `matches_filter(event: &Event, filter: &Filter) -> bool` — whether `event` matches one NIP-01
  filter's `ids`, `authors`, `kinds`, `since`, `until` and single-letter tag sets
  (`filter.generic_tags`). It reads no other field: `limit` and the NIP-50 `search` string are
  both ignored; the event cache applies `limit` after matching. `ids`, `authors` and `kinds` each
  treat an *absent* field and an explicitly *empty* collection the same way — unconstrained,
  matching anything — but a generic-tag entry with an empty value list is never satisfied (see
  Using it).

## Using it

### Build an event and read its coordinate

A replaceable/addressable event's `coordinate()` identifies the versions that share one identity.

```rust
use fava_event_model::Event;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

let keys = Keys::generate();
let signed: nostr::prelude::Event =
    EventBuilder::new(Kind::Metadata, "{}").finalize(&keys).unwrap();
let event = Event::from(signed);

assert!(event.coordinate().is_some()); // Kind::Metadata is replaceable
assert!(event.to_signed_event().is_some()); // already has a signature
assert_eq!(event.to_signed_event().unwrap().id, event.id);
```

An event waiting on a remote signer has no `sig` yet:

```rust
use fava_event_model::Event;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

let keys = Keys::generate();
let signed: nostr::prelude::Event =
    EventBuilder::new(Kind::TextNote, "gm").finalize(&keys).unwrap();
let unsigned = Event {
    sig: None,
    ..Event::from(signed)
};

assert_eq!(unsigned.to_signed_event(), None);
assert_eq!(unsigned.coordinate(), None); // TextNote is neither replaceable nor addressable
```

### Track the relays that accepted or showed an event

```rust
use std::collections::BTreeSet;
use std::sync::Arc;

use fava_event_model::{Event, EventWithRelays, merge};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};

let keys = Keys::generate();
let signed: nostr::prelude::Event =
    EventBuilder::new(Kind::TextNote, "gm").finalize(&keys).unwrap();
let event = Arc::new(Event::from(signed));
let first = RelayUrl::parse("wss://first.example").unwrap();
let second = RelayUrl::parse("wss://second.example").unwrap();

// A relay accepted the event (OK true), another returned it on a REQ.
let mut held = EventWithRelays { event: Arc::clone(&event), relays: BTreeSet::from([first.clone()]) };
let shown = EventWithRelays { event, relays: BTreeSet::from([second.clone()]) };
merge(&mut held, &shown);

assert_eq!(held.relays, BTreeSet::from([first, second]));
assert_eq!(held.id(), shown.id());
```

### Check NIP-40 expiration and a NIP-01 filter match

For repeated matching, `PreparedEvent::new(&event)` borrows the event and prepares its
single-letter tag values once. Its `matches(&Filter)` uses the same rules as `matches_filter`;
`tag_values()` yields distinct tag names and first values for candidate lookup.

```rust
use std::collections::BTreeSet;

use fava_event_model::{Event, PreparedEvent, expired, matches_filter};
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, SingleLetterTag, Tag, Timestamp};

let keys = Keys::generate();
let event: Event = EventBuilder::new(Kind::TextNote, "ephemeral note")
    .tags([Tag::expiration(Timestamp::from_secs(1_000)), Tag::hashtag("nostr")])
    .custom_created_at(Timestamp::from_secs(500))
    .finalize(&keys)
    .unwrap()
    .into();

assert!(!expired(&event, Timestamp::from_secs(999)));
assert!(expired(&event, Timestamp::from_secs(1_001)));

let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
assert!(matches_filter(&event, &filter));
assert!(!matches_filter(&event, &Filter::new().kind(Kind::Metadata)));

// An absent collection and an explicitly empty one both mean "unconstrained".
let mut unconstrained = Filter::new();
unconstrained.ids = Some(BTreeSet::new());
assert!(matches_filter(&event, &unconstrained));

// A generic-tag entry with an empty value list is different: it can never be satisfied.
let impossible = Filter::new().custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new());
assert!(!matches_filter(&event, &impossible));

let prepared = PreparedEvent::new(&event);
assert!(prepared.matches(&filter));
assert!(prepared.matches(&Filter::new().hashtag("nostr")));
assert!(prepared.tag_values().any(|(letter, value)| {
    letter == SingleLetterTag::LOWERCASE_T && value == "nostr"
}));
```
