# fava-event-model

Shared event values and NIP-09/replaceable-version rules. This crate has no runtime of its own:
`fava-events` owns event facts and `fava-event-store` holds and persists records. Both use these types to
combine incoming records with constructor-supplied cache records.

## Event and EventRecord

- `Event` is one ordinary Nostr event: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content`,
  and `sig: Option<Signature>`. The signature is absent while a locally created event is still
  waiting to be signed; everything else is already fixed. `coordinate()` returns the
  replaceable/addressable `Coordinate` this event belongs to (`None` for an ordinary event).
  `to_signed_event()` returns the wire `nostr::Event` once `sig` is `Some`, `None` otherwise.
  `From<nostr::Event>` builds an `Event` from a signed wire event.
- `EventRecord` pairs one `Arc<Event>` with what's known about its relays: a
  `BTreeMap<RelayUrl, Option<Timestamp>>` where a missing entry means unknown, `None` means the
  relay is an intended destination (not yet confirmed), and `Some(timestamp)` means the relay
  reported the event at that time. `EventRecord::new(event, relays)` constructs one;
  `event()`, `id()` and `relays()` read it back. `EventRecord` is `Clone` (it clones the
  `BTreeMap` and the `Arc`, not the event body) and compares by value (`PartialEq`/`Eq`).

`Event` and `EventRecord` implement `Serialize`/`Deserialize` — a cache backend or a wire
encoding can round-trip either directly. `EventLookup` and `EventFacts` do not implement those traits.
`EventLookup` describes a lookup; `EventFacts` carries facts which cache writes pass to a backend
separately from bodies. The backend chooses how to encode and retain those facts.

## Named records and supporting facts

`EventRecordCallback` is the neutral full-record callback used by Relay and Publications. `EventChangeCallback`
receives `EventChange { record, superseded, removed }` from Events. Superseded IDs leave latest
views but can stay in explicit-ID views; removed IDs represent deletion/expiry. `merge_record`
combines optional signatures and monotonic relay facts.

`StoreBackend::read_facts` in `fava-event-store` uses these values to return facts that a
candidate read alone cannot supply, including deletions and current coordinate versions.

- `EventLookup` carries what a selection needs resolved: `ids: BTreeSet<EventId>` and
  `coordinates: BTreeSet<Coordinate>`.
- `EventFacts` carries what is known about those names: `events: BTreeMap<EventId,
  Arc<Event>>`, `relays: BTreeMap<EventId, BTreeMap<RelayUrl, Option<Timestamp>>>`,
  `deletions: Vec<Arc<Event>>` (NIP-09 deletion events), and
  `latest_versions: BTreeMap<Coordinate, Arc<Event>>` (the current winner per replaceable/addressable
  coordinate). All four default to empty.

## NIP-09 and versioning rules

Four free functions carry the rules a reader applies when deciding what a
record means, independent of where the record came from:

- `deletes(deletion: &Event, target: &Event) -> bool` — whether a NIP-09 deletion event applies to
  `target`: same author, kind `EventDeletion`, and either `target.id` named directly in an `e`
  tag, or `target`'s coordinate named in an `a` tag with `deletion.created_at >=
  target.created_at`.
- `supersedes(candidate: &Event, held: &Event) -> bool` — whether `candidate` should replace
  `held` at the same replaceable/addressable coordinate: same coordinate, and a newer
  `created_at`, or an equal `created_at` broken by the lower event id.
- `expired(event: &Event, now: Timestamp) -> bool` — whether a NIP-40 `expiration` tag on `event`
  is in the past at `now`. An event with no `expiration` tag never expires.
- `matches_filter(event: &Event, filter: &Filter) -> bool` — whether `event` matches one NIP-01
  filter's `ids`, `authors`, `kinds`, `since`, `until` and single-letter tag sets
  (`filter.generic_tags`). It reads no other field: `limit` and the NIP-50 `search` string are
  both ignored. `limit` is a caller's job to apply itself, once, after combining cache and incoming records (as
  `fava-observations` does); NIP-50 `search` is unsupported and ignored by this helper.
  `ids`, `authors` and `kinds` each
  treat an *absent* field and an explicitly *empty* collection the same way — unconstrained,
  matching anything — but a generic-tag entry with an empty value list is never satisfied: an
  event needs an actual matching tag value, so a filter with `{'t': []}` in `generic_tags`
  matches nothing, not everything (see Using it).

## Clock

```text
pub trait Clock: Clone + Send + Sync + 'static {
    fn now(&self) -> Timestamp;
    fn wait_until(&self, deadline: Timestamp) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}
```

`Clock` is a plain time abstraction: `now()` reads the current time, `wait_until(deadline)`
returns a future that resolves once `now()` would be at or past `deadline`. `SystemClock` backs
it with the real wall clock and `tokio::time::sleep`. `ManualClock::new(initial)` backs it with a
`tokio::sync::watch` channel a test (or any other caller) drives explicitly with `set(now)`;
`wait_until` resolves as soon as a `set` reaches or passes the deadline, with no real delay.

No crate in this workspace takes `Clock` as a generic parameter today. In particular, record
expiry is `fava-events`' own responsibility (it tracks one shared expiry deadline and runs its
own watch thread, as that crate's README describes) and does not go through this trait or through
`fava-event-store`. `Clock`/`SystemClock`/`ManualClock` are a correct, self-contained time
abstraction usable on their own for deterministic waits; this crate takes no position on whether,
or where, anything should plug them in.

## API

```text
pub struct Event {
    pub id: EventId,
    pub pubkey: PublicKey,
    pub created_at: Timestamp,
    pub kind: Kind,
    pub tags: Tags,
    pub content: String,
    pub sig: Option<Signature>,
}
impl Event {
    fn coordinate(&self) -> Option<Coordinate>
    fn to_signed_event(&self) -> Option<nostr::Event>
}
impl From<nostr::Event> for Event

pub struct EventRecord { .. } // event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>
impl EventRecord {
    fn new(event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>) -> Self
    fn event(&self) -> &Arc<Event>
    fn id(&self) -> EventId
    fn relays(&self) -> &BTreeMap<RelayUrl, Option<Timestamp>>
}

pub struct EventLookup { pub ids: BTreeSet<EventId>, pub coordinates: BTreeSet<Coordinate> }
pub struct EventFacts {
    pub events: BTreeMap<EventId, Arc<Event>>,
    pub relays: BTreeMap<EventId, BTreeMap<RelayUrl, Option<Timestamp>>>,
    pub deletions: Vec<Arc<Event>>,
    pub latest_versions: BTreeMap<Coordinate, Arc<Event>>,
}

fn deletes(deletion: &Event, target: &Event) -> bool
fn supersedes(candidate: &Event, held: &Event) -> bool
fn expired(event: &Event, now: Timestamp) -> bool
fn matches_filter(event: &Event, filter: &Filter) -> bool

pub trait Clock: Clone + Send + Sync + 'static {
    fn now(&self) -> Timestamp;
    fn wait_until(&self, deadline: Timestamp) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}
pub struct SystemClock;
pub struct ManualClock { .. }
impl ManualClock {
    fn new(initial: Timestamp) -> Self
    fn set(&self, now: Timestamp)
}
```

`fava-event-model` re-exports nothing of `nostr`'s own types; a caller names `Coordinate`,
`EventId`, `Filter`, `Kind`, `PublicKey`, `RelayUrl`, `Signature`, `Tags` and `Timestamp` from its
own `nostr` dependency.

## Using it

### Build an event and read its coordinate

A replaceable/addressable event's `coordinate()` is what `supersedes` and the `latest_versions` map
key on; an ordinary event (like a text note) has none.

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

An event waiting on a remote signer has no `sig` yet, so `coordinate()` still answers (it never
needs the signature), but `to_signed_event()` does not:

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

### Track relay facts on a record

```rust
use std::collections::BTreeMap;
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

let keys = Keys::generate();
let signed: nostr::prelude::Event =
    EventBuilder::new(Kind::TextNote, "gm").finalize(&keys).unwrap();
let relay = RelayUrl::parse("wss://relay.example").unwrap();

// Intended destination: not yet confirmed by that relay.
let intended = EventRecord::new(
    Arc::new(Event::from(signed.clone())),
    BTreeMap::from([(relay.clone(), None)]),
);
assert_eq!(intended.relays().get(&relay), Some(&None));

// Observed: the relay reported the event at this timestamp.
let observed_at = Timestamp::now();
let observed = EventRecord::new(
    Arc::new(Event::from(signed)),
    BTreeMap::from([(relay.clone(), Some(observed_at))]),
);
assert_eq!(observed.relays().get(&relay), Some(&Some(observed_at)));
```

### Decide whether a deletion applies

```rust
use fava_event_model::{Event, deletes};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag};

let keys = Keys::generate();
let target: Event = EventBuilder::new(Kind::TextNote, "gm")
    .finalize(&keys)
    .unwrap()
    .into();
let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
    .tags([Tag::event(target.id)])
    .finalize(&keys)
    .unwrap()
    .into();

assert!(deletes(&deletion, &target));

let other_author: Event = EventBuilder::new(Kind::EventDeletion, "")
    .tags([Tag::event(target.id)])
    .finalize(&Keys::generate())
    .unwrap()
    .into();
assert!(!deletes(&other_author, &target)); // deletion must come from the target's own author
```

### Decide which version of a coordinate wins

```rust
use fava_event_model::{Event, supersedes};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};

let keys = Keys::generate();
let make = |created_at: u64| -> Event {
    EventBuilder::new(Kind::Metadata, format!("v{created_at}"))
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(&keys)
        .unwrap()
        .into()
};
let v1 = make(1);
let v2 = make(2);

assert!(supersedes(&v2, &v1)); // newer created_at wins
assert!(!supersedes(&v1, &v2));
```

### Check NIP-40 expiration and a NIP-01 filter match

```rust
use std::collections::BTreeSet;

use fava_event_model::{Event, expired, matches_filter};
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, SingleLetterTag, Tag, Timestamp};

let keys = Keys::generate();
let event: Event = EventBuilder::new(Kind::TextNote, "ephemeral note")
    .tags([Tag::expiration(Timestamp::from_secs(1_000))])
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
```

### Drive time deterministically with ManualClock

```rust
# #[tokio::main]
# async fn main() {
use fava_event_model::{Clock, ManualClock};
use nostr::prelude::Timestamp;

let clock = ManualClock::new(Timestamp::from_secs(0));
let waiting = {
    let clock = clock.clone();
    tokio::spawn(async move { clock.wait_until(Timestamp::from_secs(10)).await })
};

clock.set(Timestamp::from_secs(5)); // not yet at the deadline
clock.set(Timestamp::from_secs(10)); // reaches it; the waiter resolves

waiting.await.unwrap();
assert_eq!(clock.now(), Timestamp::from_secs(10));
# }
```
