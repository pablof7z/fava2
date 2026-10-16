# fava-event-model

Shared event values and NIP-09/replaceable-version rules used by every event reader and the
sources it reads from. This crate has no runtime of its own: `fava-events` holds the records,
`fava-event-store` persists them, and both, plus every attached `Source`, agree on these same
types so a selection can combine candidates from several places without each one inventing its
own event shape.

## Event and EventRecord

- `Event` is one ordinary Nostr event: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content`,
  and `sig: Option<Signature>`. The signature is absent while a locally created event is still
  waiting to be signed; everything else is already fixed. `coordinate()` returns the
  replaceable/addressable `Coordinate` this event belongs to (`None` for an ordinary event).
  `signed()` returns the wire `nostr::Event` once `sig` is `Some`, `None` otherwise.
  `From<nostr::Event>` builds an `Event` from a signed wire event.
- `EventRecord` pairs one `Arc<Event>` with what's known about its relays: a
  `BTreeMap<RelayUrl, Option<Timestamp>>` where a missing entry means unknown, `None` means the
  relay is an intended destination (not yet confirmed), and `Some(timestamp)` means the relay
  reported the event at that time. `EventRecord::new(event, relays)` constructs one;
  `event()`, `id()` and `relays()` read it back. `EventRecord` is `Clone` (it clones the
  `BTreeMap` and the `Arc`, not the event body) and compares by value (`PartialEq`/`Eq`).

`Event` and `EventRecord` implement `Serialize`/`Deserialize` — a cache backend or a wire
encoding can round-trip either directly. `Names` and `Supporting` do not: they are built fresh for
one call and never stored or transmitted, so there's nothing to encode.

## The Source contract

```text
pub trait Source: Send + Sync {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord>;
    fn support(&self, names: &Names) -> Supporting;
}
```

A `Source` is a read-only selection a caller attaches to a combining reader (`fava-events`'
`add_source`, or a `StoreBackend`-backed `EventStore` acting as the cache source). `select`
returns every record it holds that matches at least one filter. `support` answers a narrower,
already-known-interesting question instead of a full scan: given `Names`, it returns whatever
bodies, relay facts, deletions and current-coordinate-version facts the source has an opinion on.

- `Names` carries what a selection needs resolved: `ids: BTreeSet<EventId>` and
  `addresses: BTreeSet<Coordinate>`.
- `Supporting` carries what a source knows about those names: `events: BTreeMap<EventId,
  Arc<Event>>`, `relays: BTreeMap<EventId, BTreeMap<RelayUrl, Option<Timestamp>>>`,
  `deletions: Vec<Arc<Event>>` (NIP-09 deletion events the source holds), and
  `newest: BTreeMap<Coordinate, Arc<Event>>` (the current winner per replaceable/addressable
  coordinate). All four default to empty; a source with nothing to add returns
  `Supporting::default()`.

`support` is the only path ephemeral-kind delivery has into a source (a combining reader never
calls `select` for that path), so a source over a replaceable or addressable kind should answer
`newest` even when it has no deletion or relay fact to add.

`support`'s deletion and newest facts matter for ordinary admission too, not only for ephemeral
delivery: a combining reader asks every attached source's `support` for the ids and coordinates
the candidates from `select` carry, and a deletion or a newer coordinate version reported by *any*
source — not necessarily the one that returned the candidate — can disqualify a record `select`
returned. A source holding a NIP-09 deletion event, or a newer version of a replaceable or
addressable coordinate, should report it from `support` even for candidates it did not itself
select.

## NIP-09 and versioning rules

Four free functions carry the rules a `Source` or a combining reader applies when deciding what a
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
  both ignored. `limit` is a caller's job to apply itself, once, after combining every source (as
  `fava-events`' `query` does); `search` is out of scope entirely (`fava-events`' own README
  explains where NIP-50 search is actually cleared upstream). `ids`, `authors` and `kinds` each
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
    fn signed(&self) -> Option<nostr::Event>
}
impl From<nostr::Event> for Event

pub struct EventRecord { .. } // event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>
impl EventRecord {
    fn new(event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>) -> Self
    fn event(&self) -> &Arc<Event>
    fn id(&self) -> EventId
    fn relays(&self) -> &BTreeMap<RelayUrl, Option<Timestamp>>
}

pub trait Source: Send + Sync {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord>;
    fn support(&self, names: &Names) -> Supporting;
}

pub struct Names { pub ids: BTreeSet<EventId>, pub addresses: BTreeSet<Coordinate> }
pub struct Supporting {
    pub events: BTreeMap<EventId, Arc<Event>>,
    pub relays: BTreeMap<EventId, BTreeMap<RelayUrl, Option<Timestamp>>>,
    pub deletions: Vec<Arc<Event>>,
    pub newest: BTreeMap<Coordinate, Arc<Event>>,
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

A replaceable/addressable event's `coordinate()` is what `supersedes` and a source's `newest` map
key on; an ordinary event (like a text note) has none.

```rust
use fava_event_model::Event;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

let keys = Keys::generate();
let signed: nostr::prelude::Event =
    EventBuilder::new(Kind::Metadata, "{}").finalize(&keys).unwrap();
let event = Event::from(signed);

assert!(event.coordinate().is_some()); // Kind::Metadata is replaceable
assert!(event.signed().is_some()); // already has a signature
assert_eq!(event.signed().unwrap().id, event.id);
```

An event waiting on a remote signer has no `sig` yet, so `coordinate()` still answers (it never
needs the signature), but `signed()` does not:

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

assert_eq!(unsigned.signed(), None);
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

### Implement a minimal Source

A `Source` answers `select` for ordinary scans and `support` for named lookups (including the
ephemeral delivery path, which only ever calls `support`). This one holds a single record and
answers both from it:

```rust
use std::collections::BTreeMap;
use std::sync::Arc;

use fava_event_model::{Event, EventRecord, Names, Source, Supporting, matches_filter};
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};

struct Single(EventRecord);

impl Source for Single {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
        filters
            .iter()
            .any(|filter| matches_filter(self.0.event(), filter))
            .then(|| vec![self.0.clone()])
            .unwrap_or_default()
    }

    fn support(&self, names: &Names) -> Supporting {
        if !names.ids.contains(&self.0.id()) {
            return Supporting::default();
        }
        Supporting {
            events: BTreeMap::from([(self.0.id(), Arc::clone(self.0.event()))]),
            relays: BTreeMap::from([(self.0.id(), self.0.relays().clone())]),
            ..Default::default()
        }
    }
}

let keys = Keys::generate();
let signed: nostr::prelude::Event =
    EventBuilder::new(Kind::TextNote, "indexed").finalize(&keys).unwrap();
let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let source = Single(record.clone());

assert_eq!(source.select(&[Filter::new().kind(Kind::TextNote)]), vec![record.clone()]);
assert_eq!(source.select(&[Filter::new().kind(Kind::Metadata)]), vec![]);

let support = source.support(&Names {
    ids: [record.id()].into(),
    ..Default::default()
});
assert_eq!(support.events.get(&record.id()), Some(record.event()));
```

### A source's support can disqualify a record it never selected

A source that holds a deletion or a newer coordinate version reports it from `support` for any
name a combining reader asks about — including a candidate id this source never `select`ed
itself, which is how a deletion or a newer version from one source can reject a candidate another
source returned:

```rust
use std::sync::Arc;

use fava_event_model::{Event, Names, Source, Supporting};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp};

/// Knows one deletion and one coordinate's current version; never selects anything itself.
struct DeletionsAndVersions {
    deletion: Arc<Event>,
    newest: Arc<Event>,
}

impl Source for DeletionsAndVersions {
    fn select(&self, _filters: &[Filter]) -> Vec<fava_event_model::EventRecord> {
        Vec::new()
    }

    fn support(&self, names: &Names) -> Supporting {
        let mut support = Supporting::default();
        if names
            .ids
            .iter()
            .any(|id| self.deletion.tags.event_ids().any(|target| target == *id))
        {
            support.deletions.push(Arc::clone(&self.deletion));
        }
        if let Some(coordinate) = self.newest.coordinate().filter(|c| names.addresses.contains(c)) {
            support.newest.insert(coordinate, Arc::clone(&self.newest));
        }
        support
    }
}

let keys = Keys::generate();
let target: Event = EventBuilder::new(Kind::TextNote, "gm").finalize(&keys).unwrap().into();
let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
    .tags([Tag::event(target.id)])
    .finalize(&keys)
    .unwrap()
    .into();
let newer_profile: Event = EventBuilder::new(Kind::Metadata, "v2")
    .custom_created_at(Timestamp::from_secs(2))
    .finalize(&keys)
    .unwrap()
    .into();
let coordinate = newer_profile.coordinate().unwrap();

let source = DeletionsAndVersions {
    deletion: Arc::new(deletion.clone()),
    newest: Arc::new(newer_profile.clone()),
};

// One `support` call answers both: a candidate this source never selected (`target`) is still
// reported as deleted, and the current version of a coordinate is still reported as newest —
// exactly what a combining reader needs to reject a stale or deleted candidate from elsewhere.
let support = source.support(&Names {
    ids: [target.id].into(),
    addresses: [coordinate.clone()].into(),
});
assert_eq!(support.deletions, vec![Arc::new(deletion)]);
assert_eq!(support.newest.get(&coordinate), Some(&Arc::new(newer_profile)));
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
