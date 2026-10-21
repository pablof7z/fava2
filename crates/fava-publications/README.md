# fava-publications

Saved outgoing events and their delivery progress: an app hands `FavaPublications` one event and a
resolved scope, and it retains everything about delivering that one event — its targets, each
relay's answer, whether routing is finished, and whether the app stopped it — across restarts.
Encoding, files and retention belong to an app-supplied `PublicationStore`; `FavaPublications` only
tells it what changed and loads what it returns. `FavaPublications::open` manages that durable ledger
for a caller that drives delivery itself. `FavaPublications::open_with_delivery` automates delivery
using the supplied signing, routing and relay interfaces. It restores and re-emits every record
the store's `load` returns.

## State

- Every publication's current `PublicationRecord`, keyed by `PublicationId`, held in memory and
  mirrored to the app's `PublicationStore` on every durable change.
- One `EventRecordCallback` from `fava-event-model`: it carries the `EventRecord` and its relay
  facts, pushed synchronously every time a retained record changes durably — on the caller's own
  thread for `publish`/`answer`/`stop`, or a background delivery task's thread for
  signing/routing/send progress (see the store contract below for what's locked just before this
  push, during `save`). `publication(id)` reads the full current `PublicationRecord` on demand,
  each time it is called.
- With `open_with_delivery`, each restored or newly published record gets a Tokio delivery task.
  `FavaPublications::open` runs ledger operations synchronously.
- A publication's delivery run continues until it completes or `stop` cancels it, independently of
  what the caller does with its own `FavaPublications` clones.
- `FavaPublications` is a cheap `Clone` handle onto all of the above.

## The durable record

The target fava assembly connects the synchronous record callback to fava-events' nonblocking
handoff. fava-publications still saves its own durable state before emitting; it does not wait for
fava-events' cache reads or live observation updates. Returning from this callback means the record
was handed over, not that a view already consumed it. Current fava-events still processes inline;
the handoff change does not move this crate's durable ledger into the event cache or alter its
store contract. `query(filters)` reads the retained events eligible below.

`PublicationId` is a stable identity allocated once, at `publish`. Its `Display` is 32 lowercase
hex characters.

`PublicationRecord` is every durable fact for one publication: `event_record` (the `EventRecord` itself,
with each known relay's intended/observed timestamp — see `fava-event-model`'s README),
`scope` (the `ResolvedScope` it was published with — see `fava-scope`'s README), `targets` (every
relay it's supposed to reach), `answers` (what each relay that answered said), `routing_finished`
(whether a router-discovered target set can still grow) and `stopped` (whether the app ended its
delivery). `unanswered_relays()` is `targets` minus the keys of `answers`.

`query(filters)` returns the matching records of every publication that is not yet stopped and
still has work outstanding — unsigned, routing unfinished, or some relay still unanswered. A
stopped or fully finished publication remains inspectable by ID through `publication(id)`, just not
through `query`. The caller applies `filters`' own limits after combining this with whatever else
it reads.

`publish` can refuse admission before anything is retained, two ways. `PublishError::NoDeliveryPath`
is for a scope with relay work turned off entirely, or with an empty exclusive set and no routers in
play (`ResolvedScope::uses_relays()` false, or `work_relays()` empty with `uses_routers()` false); it's
checked before the store is touched at all. `PublishError::Store(StoreFailure)` is for a failure of
that first `save` itself.

### The store contract

```text
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}
```

`load` runs once, at `FavaPublications::open`/`open_with_delivery`, to seed the ledger; a `load`
failure aborts construction, with `open`/`open_with_delivery` returning `Err(StoreFailure)` instead
of a `FavaPublications` value. `save` receives one publication's complete current record each time
anything about it changes durably, and replaces whatever it has stored for that id.
`PublicationRecord`, `PublicationId` and `RelayAnswer` all derive `serde::{Serialize, Deserialize}`
(so do `EventRecord` and `ResolvedScope`, the nested types a record carries); `fava-publications-
store-json`'s `JsonPublicationStore` leans on that directly for a real, persistent implementation
(see that crate's own README).

The first `save`, inside `publish`, runs before the in-memory record exists, with no lock held.
Every later `save` — from `answer`, `stop`, or routing/signing progress during delivery — runs
while the record's own lock is held, released only afterward, before the `EventRecordCallback`
push: an implementation must return from `save` without calling back into the same `FavaPublications`
value, which would deadlock on that lock.

The first `save` failure reaches the caller as `PublishError::Store`. Later updates return
`Ok(())` even when saving fails; in-memory progress and the record callback continue.

`answer` and `stop` leave an unknown `id` entirely unchanged; a known `id` always goes through
`save` and the `EventRecordCallback`, even when the call itself changes nothing.

## Relay answers

`RelayAnswer` is one relay's first answer:

```text
pub enum RelayAnswer {
    Accepted { message: String, at: Timestamp },
    Refused { message: String },
}
```

`FavaPublications::answer(id, relay, answer)` records the first answer for that relay; any relay can
be answered for, whether or not it's one of the publication's `targets` — `targets` stays whatever
the publication was admitted or routed with. An `Accepted` answer sets that relay's observed
timestamp in the retained `EventRecord`; a `Refused` answer leaves that relay's existing facts as
they were (see the store contract above for what else one `answer` call still does). A caller
reads `targets`, `answers` and `unanswered_relays()` itself to decide whether a publication is
done.

With `open_with_delivery`, every destination without a settled answer is held with
`relay.send(event)`; its `SendOutcome::Accepted`/`SendOutcome::Refused` are turned into the
`RelayAnswer` above automatically (`Accepted` gets `at: Timestamp::now()`). If a destination has
made twenty live connection attempts with no answer while some other destination has already been
accepted, `FavaPublications` releases that send (`fava_relay::SendHandle::release`) instead of
continuing to hold and retry it; that relay then goes unanswered for the rest of this delivery run
unless an answer was already on its way (see `fava-relay`'s README for `Relay::send`'s own
connection and resend contract).

## Signing during delivery

Automatic delivery sends an event that already has a signature as provided
(`fava_event_model::Event::to_signed_event()` returns `Some`). For an unsigned event, it asks
`fava_accounts::FavaAccounts::wait_and_sign(builder, author)`, rebuilding a fresh `EventBuilder` from
the draft's `kind`, `tags`, `content` and `created_at`, with `author` being `scope.account()` if
set, else the draft's own `pubkey`, and reads its `SigningRequest::live()`. Rebuilding means the
final signed event's `pubkey` — and so its `id`, since both are hashed into it — can differ from
the originally admitted draft's, whenever `scope.account()` names a different key.

A `SigningRequest` ends one of three ways:

- a signer becomes available for `author` and signs successfully: `Ok(event)`. The now-signed event
  replaces the unsigned one in the durable record (a real `save`, through the same path as
  `answer`/`stop`), and sending proceeds.
- a signer is available for `author` but its own `sign` call fails: `Err(SignError::Signer(error))`.
- the request is released while still waiting (the caller drops its retaining handle): its `Live`
  closes without ever producing a value at all.

Delivery waits until a signer for the selected author becomes available.

Either of the last two outcomes ends the per-publication delivery task: the draft stays unsigned,
exactly as admitted, and its durable record remains stored. `stop(id)` cancels a
publication's delivery task outright, including a signing wait still in progress; `answer(id, ...)`
keeps recording relay answers against it regardless of whether delivery is still running.

## Routing

With an exclusive relay set in scope (`fava-scope`'s `ResolvedScope::uses_routers()` false, which an
exclusive set forces regardless of `on_relays`), `targets` is exactly that exclusive set from the
start and `routing_finished` is `true` immediately. Otherwise `open_with_delivery` opens a fresh
`fava_routing::Route` for *this* publication and adds every relay it names to `targets` as it
reports them — including while the event is still unsigned or other relays already have answers —
until the route reports `finished()`, at which point `routing_finished` becomes `true` (see
`fava-routing`'s README for how a router decides what to report).

Under `FavaPublications::open`, `routing_finished` stays at whatever value `publish()` initialized it
to (`true` for an exclusive scope, `false` for one that uses routers); the caller drives delivery
and decides for itself when routing is done.

## API

```text
struct PublicationId(/* private */); // allocated by FavaPublications::publish

enum RelayAnswer {
    Accepted { message: String, at: nostr::prelude::Timestamp },
    Refused { message: String },
}

struct PublicationRecord {
    id: PublicationId,
    event_record: fava_event_model::EventRecord,
    scope: fava_scope::ResolvedScope,
    targets: BTreeSet<RelayUrl>,
    answers: BTreeMap<RelayUrl, RelayAnswer>,
    routing_finished: bool,
    stopped: bool,
}
impl PublicationRecord {
    fn unanswered_relays(&self) -> impl Iterator<Item = &RelayUrl>
}

struct StoreFailure(/* message: String */);
impl StoreFailure {
    fn new(message: impl Into<String>) -> StoreFailure
}
// StoreFailure: Display + std::error::Error

trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}

enum PublishError {
    NoDeliveryPath,
    Store(StoreFailure),
}
// PublishError: Display + std::error::Error

impl FavaPublications { // Clone
    fn open(store: impl PublicationStore, on_record: EventRecordCallback)
        -> Result<FavaPublications, StoreFailure>
    fn open_with_delivery(
        store: impl PublicationStore,
        accounts: fava_accounts::FavaAccounts,
        routing: fava_routing::FavaRouting,
        relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> fava_relay::Relay + Send + Sync + 'static,
        on_record: EventRecordCallback,
    ) -> Result<FavaPublications, StoreFailure>
    fn publish(&self, record: fava_event_model::EventRecord, scope: fava_scope::ResolvedScope)
        -> Result<PublicationId, PublishError>
    fn publication(&self, id: PublicationId) -> Option<PublicationRecord>
    fn query(&self, filters: &[nostr::prelude::Filter]) -> Vec<fava_event_model::EventRecord>
    fn answer(&self, id: PublicationId, relay: RelayUrl, answer: RelayAnswer)
        -> Result<(), StoreFailure>
    fn stop(&self, id: PublicationId) -> Result<(), StoreFailure>
}

type EventRecordCallback = std::sync::Arc<dyn Fn(fava_event_model::EventRecord) + Send + Sync>;
```

An external crate names these shared values from its own dependencies:
`fava-event-model` (`EventRecord`, `Event`, `EventRecordCallback`),
`fava-scope` (`ResolvedScope`, `Scope`, `Sources`, `Update`), `fava-accounts` (`FavaAccounts`,
`SignError`) and `fava-relay`/`fava-routing` for the delivery assembly (`Relay`, `FavaRouting`).

## Using it

### Drive delivery yourself

`FavaPublications::open` saves records while the caller handles delivery and reports each relay's
answer through `answer`. The example uses an in-memory store.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, FavaPublications, RelayAnswer, StoreFailure,
};
use fava_scope::{ResolvedScope, Scope, Sources};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

#[derive(Clone, Default)]
struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

impl PublicationStore for MemoryStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        let mut records = self.0.lock().unwrap();
        records.retain(|record| record.id != publication.id);
        records.push(publication.clone());
        Ok(())
    }
}

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let event: Event = EventBuilder::new(Kind::TextNote, "gm")
    .finalize(&Keys::generate())
    .unwrap()
    .into();

// Count every EventRecordCallback push to see exactly when it fires.
let emitted_count = Arc::new(AtomicUsize::new(0));
let emitted = {
    let emitted_count = Arc::clone(&emitted_count);
    Arc::new(move |_record: EventRecord| {
        emitted_count.fetch_add(1, Ordering::SeqCst);
    })
};

let publications = FavaPublications::open(MemoryStore::default(), emitted).unwrap();
let scope = ResolvedScope::from(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay.clone()])),
        ..Default::default()
    },
    ..Default::default()
});

let id = publications
    .publish(EventRecord::new(Arc::new(event), BTreeMap::new()), scope)
    .unwrap();
assert_eq!(emitted_count.load(Ordering::SeqCst), 1); // the admitted draft
assert!(
    publications
        .publication(id)
        .unwrap()
        .unanswered_relays()
        .any(|unanswered| unanswered == &relay)
);

// The app owns relay delivery itself; it reports what happened.
publications
    .answer(
        id,
        relay.clone(),
        RelayAnswer::Accepted {
            message: "stored".into(),
            at: Timestamp::now(),
        },
    )
    .unwrap();
assert_eq!(emitted_count.load(Ordering::SeqCst), 2); // the accepted answer

// Repeating that relay's answer doesn't change `answers`; the first is kept.
publications
    .answer(
        id,
        relay.clone(),
        RelayAnswer::Accepted {
            message: "ignored".into(),
            at: Timestamp::now(),
        },
    )
    .unwrap();
let publication = publications.publication(id).unwrap();
assert!(matches!(
    publication.answers.get(&relay),
    Some(RelayAnswer::Accepted { message, .. }) if message == "stored" // first answer kept
));
// It still saves and re-emits the otherwise-unchanged record.
assert_eq!(emitted_count.load(Ordering::SeqCst), 3);

```

### Every way admission can be refused

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationRecord, PublicationStore, FavaPublications, PublishError, StoreFailure,
};
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

#[derive(Clone, Default)]
struct AlwaysFailingStore;

impl PublicationStore for AlwaysFailingStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Err(StoreFailure::new("disk unavailable"))
    }
}

fn record() -> EventRecord {
    let event: Event = EventBuilder::new(Kind::TextNote, "gm")
        .finalize(&Keys::generate())
        .unwrap()
        .into();
    EventRecord::new(Arc::new(event), BTreeMap::new())
}

let publications = FavaPublications::open(AlwaysFailingStore, Arc::new(|_record| {})).unwrap();

// Nowhere to deliver to: the delivery-path check runs before the store is ever
// touched, so this fails admission before any `save`.
let no_delivery_path = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::new())),
        ..Default::default()
    },
    ..Default::default()
});
assert!(matches!(
    publications.publish(record(), no_delivery_path),
    Err(PublishError::NoDeliveryPath)
));

// Somewhere to deliver to this time, but the store always fails: admission fails with it.
assert!(matches!(
    publications.publish(record(), ResolvedScope::default()),
    Err(PublishError::Store(_))
));
```

### Automatic signing, a relay's answer, and reopening after

`open_with_delivery` wires in real `fava-accounts` and `fava-routing` values, plus a relay factory.
The `Transport` below is a minimal, in-process one, standing in for a real network connection; the
factory pools one `Relay` per `(RelayUrl, Option<PublicKey>)` pair it's asked for.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use fava_accounts::FavaAccounts;
use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationRecord, PublicationStore, FavaPublications, RelayAnswer, StoreFailure,
};
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Relay, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_routing::FavaRouting;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl};
use tokio::sync::{mpsc, oneshot};

# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
#         Ok(self.0.lock().unwrap().clone())
#     }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
#
# #[derive(Clone)]
# struct LoopbackTransport(mpsc::UnboundedSender<oneshot::Sender<TransportSession>>);
# struct LoopbackWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for LoopbackWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("closed")) })
#     }
# }
# impl Transport for LoopbackTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.0.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("closed"))?;
#             opened.await.map_err(|_| TransportError::new("refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no document")) })
#     }
# }
# fn relay_factory(
#     pool: Arc<Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>>>,
#     transport: Arc<dyn Transport>,
# ) -> impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static {
#     move |url: RelayUrl, account: Option<PublicKey>| {
#         pool.lock()
#             .unwrap()
#             .entry((url.clone(), account))
#             .or_insert_with(|| Relay::new(url, Arc::clone(&transport), Arc::new(|_: EventRecord| {})))
#             .clone()
#     }
# }
# #[tokio::main]
# async fn main() {
let keys = Keys::generate();
let account = keys.public_key();
let relay_url = RelayUrl::parse("wss://relay.example").unwrap();

let (connects, mut connect_requests) = mpsc::unbounded_channel();
let transport: Arc<dyn Transport> = Arc::new(LoopbackTransport(connects));
let pool = Arc::new(Mutex::new(BTreeMap::new()));

let (sent, mut received) = mpsc::unbounded_channel::<EventRecord>();
let emitted: fava_event_model::EventRecordCallback = Arc::new(move |record| {
    let _ = sent.send(record);
});

let store = MemoryStore::default();
let accounts = FavaAccounts::new();
let publications = FavaPublications::open_with_delivery(
    store.clone(),
    accounts.clone(),
    FavaRouting::new(),
    relay_factory(Arc::clone(&pool), Arc::clone(&transport)),
    emitted,
)
.unwrap();

let unsigned: Event = Event {
    sig: None,
    ..EventBuilder::new(Kind::TextNote, "gm").finalize(&keys).unwrap().into()
};
let scope = ResolvedScope::from(Scope {
    account: Update::set(Some(account)),
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
        ..Default::default()
    },
});

let id = publications
    .publish(EventRecord::new(Arc::new(unsigned), BTreeMap::new()), scope)
    .unwrap();

// First push: the admitted draft, waiting on a signer.
let admitted = received.recv().await.unwrap();
assert!(admitted.event().sig.is_none());

// Attaching a signer for this exact account wakes the wait, and it signs.
accounts.add_signer(Arc::new(LocalSigner::new(keys)));
let signed = received.recv().await.unwrap();
assert!(signed.event().sig.is_some());

// Signing done, the one target gets a real EVENT over the loopback connection.
let request = connect_requests.recv().await.unwrap();
let (writes, mut written) = mpsc::unbounded_channel();
let (incoming, received_frames) = mpsc::channel(2);
assert!(
    request
        .send(TransportSession {
            writer: Arc::new(LoopbackWriter(writes)),
            incoming: received_frames,
        })
        .is_ok()
);
let sent_event = match written.recv().await.unwrap() {
    OutboundFrame::Event(event) => event,
    frame => panic!("expected EVENT, got {frame:?}"),
};

// The relay's OK becomes a real, observed RelayAnswer.
incoming
    .send(Ok(InboundFrame::Ok {
        event_id: sent_event.id,
        accepted: true,
        message: Some("stored".into()),
    }))
    .await
    .unwrap();
let accepted = received.recv().await.unwrap();
assert_eq!(accepted.relays().get(&relay_url).map(Option::is_some), Some(true));

let publication = publications.publication(id).unwrap();
assert!(matches!(
    publication.answers.get(&relay_url),
    Some(RelayAnswer::Accepted { message, .. }) if message == "stored"
));

// Reopening the same store restores this publication and re-emits it once.
let (sent_again, mut received_again) = mpsc::unbounded_channel::<EventRecord>();
let emitted_again: fava_event_model::EventRecordCallback = Arc::new(move |record| {
    let _ = sent_again.send(record);
});
let reopened = FavaPublications::open_with_delivery(
    store,
    FavaAccounts::new(),
    FavaRouting::new(),
    relay_factory(pool, transport),
    emitted_again,
)
.unwrap();
let replayed = received_again.recv().await.unwrap();
assert_eq!(replayed.id(), sent_event.id);
assert!(matches!(
    reopened.publication(id).unwrap().answers.get(&relay_url),
    Some(RelayAnswer::Accepted { .. })
));
# }
```
