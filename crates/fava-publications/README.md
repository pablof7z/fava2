# fava-publications

Saved outgoing events and their delivery progress: an app hands `FavaPublications` one event and a
resolved scope, and it tracks delivery targets, relay answers, routing and stopping.
Encoding, files and retention belong to an app-supplied `PublicationStore`; `FavaPublications` only
tells it what changed and loads what it returns. `FavaPublications::open` manages that durable ledger
for a caller that drives delivery itself. `FavaPublications::start_delivery` automates delivery
using the supplied signing, routing and relay interfaces. Loading restores publication state
without emitting arrivals. `on_event(callback)` attaches event delivery after loading.

`FavaPublications` clones share state. After `start_delivery`, each restored or newly published
intent gets a Tokio delivery task that continues until completion or `stop`, independently of
the original handle.

## The durable record

`PublicationId` is a stable identity allocated once, at `publish`. Its `Display` is 32 lowercase
hex characters.

`PublicationRecord` is every durable fact for one publication: `event` (the `Arc<Event>`, unsigned
until a signer signs it),
`scope` (the `ResolvedScope` it was published with — see `fava-scope`'s README), `targets` (every
relay it's intended to reach), `answers` (what each relay that answered said; `accepted_relays()`
lists the accepting ones), `routing_finished`
(whether a router-discovered target set can still grow) and `stopped` (whether the app ended its
delivery). `unanswered_relays()` is `targets` minus the keys of `answers`.
`is_terminal()` is true when stopped, or when the event is signed, routing has finished and
every target has answered. Stores use that fact to choose terminal-record retention.

A stopped or fully finished publication remains inspectable by ID through `publication(id)`.
Reading unfinished publications as events is not this crate's job: `publish` emits the event
through `on_event` (with no relays yet), so it reaches the event cache and `FavaEvents::query` like
any other event. The event is emitted again, with the relays that accepted it, when it is signed and
on each new `Accepted` answer. Target additions, refusals, routing progress and repeat answers carry
nothing for the cache and emit nothing. `stop` does not re-emit the event: it calls the callback
installed with `on_stop(callback)` with the event ID, and fava-events removes the event from the
cache and observers unless a relay has accepted or shown it. After the stop, the event is emitted
again only when a relay accepts it, so a late refusal does not bring the event back. Events and the
stop are emitted in the order they happened.

This crate alone keeps the relays a publication is intended for (`targets`). The event cache links
an event only to relays that accepted or showed it.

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

`load` runs once, at `FavaPublications::open`, to seed the ledger; a `load`
failure aborts construction. `save` receives one publication's complete current record each time
anything about it changes durably. The store chooses how to retain each supplied record,
including terminal transitions.
`PublicationRecord`, `PublicationId` and `RelayAnswer` derive `serde::{Serialize, Deserialize}`,
including the nested event and resolved scope.

The first `save`, inside `publish`, runs before the in-memory record exists, with no lock held.
Every later `save` — from `answer`, `stop`, or routing/signing progress during delivery — runs
while the record's own lock is held, released only afterward, before the `EventCallback`
push: an implementation must return from `save` without calling back into the same `FavaPublications`
value, which would deadlock on that lock.

Later updates return `Ok(())` even when saving fails; in-memory progress and the record callback
continue.

`answer` and `stop` leave an unknown `id` entirely unchanged; a known `id` always goes through
`save`, even when the call itself changes nothing. Only a new `Accepted` answer reaches the
`EventCallback`.

The callback carries the event with its accepting relays and runs synchronously on the caller's thread for
`publish`/`answer`/`stop`, or on the background task for signing/routing/send progress.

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
the publication was admitted or routed with. An `Accepted` answer adds that relay to the relays
the event is emitted with; a `Refused` answer emits nothing (see the store contract above for
what else one `answer` call still does). A caller
reads `targets`, `answers` and `unanswered_relays()` to assess delivery, and `is_terminal()` to
check whether work has ended.

With `start_delivery`, every destination without a settled answer is held with
`relay.send(event)`; its `SendOutcome::Accepted`/`SendOutcome::Refused` are turned into the
`RelayAnswer` above automatically (`Accepted` gets `at: Timestamp::now()`). If a destination has
made twenty live connection attempts with no answer while some other destination has already been
accepted, `FavaPublications` releases that send (`fava_relay::SendHandle::release`) instead of
continuing to hold and retry it; that relay then goes unanswered for the rest of this delivery run
unless an answer was already on its way (see `fava-relay`'s README for `Relay::send`'s own
connection and resend contract).

## Signing during delivery

Automatic delivery sends an event that already has a signature as provided
(`fava_event_model::Event::to_signed_event()` returns `Some`). For an unsigned event, delivery
awaits `FavaAccounts::sign(SigningInput::Event(unsigned))`. The supplied author, fields and ID
remain fixed, including when the scope names another account. Signing completes that same event
without rebuilding it or calculating its ID again.

When the signer becomes available and signs, the signed event replaces the unsigned one in the
retained record and sending proceeds. A signer error ends that delivery task. `stop(id)` cancels
the task, releasing its unfinished signing wait.

## Routing

With an exclusive relay set in scope, `targets` is exactly that exclusive set from the
start and `routing_finished` is `true` immediately. Otherwise `start_delivery` opens a fresh
`fava_routing::Route` for *this* publication and adds every relay it names to `targets` as it
reports them — including while the event is still unsigned or other relays already have answers —
until the route reports `finished()`, at which point `routing_finished` becomes `true` (see
`fava-routing`'s README for how a router decides what to report).

Under `FavaPublications::open`, `routing_finished` stays at whatever value `publish()` initialized it
to (`true` for an exclusive scope, `false` for one that uses routers); the caller drives delivery
and decides for itself when routing is done.

## Using it

### Drive delivery yourself

`FavaPublications::open` saves records while the caller handles delivery and reports each relay's
answer through `answer`. The example uses an in-memory store.

```rust
# use std::collections::BTreeSet;
# use std::sync::atomic::{AtomicUsize, Ordering};
# use std::sync::{Arc, Mutex};
# use fava_event_model::{Event, EventWithRelays};
# use fava_publications::{PublicationRecord, PublicationStore, FavaPublications, RelayAnswer, StoreFailure};
# use fava_scope::{ResolvedScope, Scope, Sources};
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};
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

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let event: Event = EventBuilder::new(Kind::TextNote, "gm")
    .finalize(&Keys::generate())
    .unwrap()
    .into();

// Count every EventCallback push to see exactly when it fires.
let emitted_count = Arc::new(AtomicUsize::new(0));
let emitted = {
    let emitted_count = Arc::clone(&emitted_count);
    Arc::new(move |record: EventWithRelays| {
        println!("{}: {}", record.id(), record.event.content);
        emitted_count.fetch_add(1, Ordering::SeqCst);
    })
};

let publications = FavaPublications::open(MemoryStore::default()).unwrap();
publications.on_event(emitted);
let scope = ResolvedScope::from(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay.clone()])),
        ..Default::default()
    },
    ..Default::default()
});

let id = publications
    .publish(Arc::new(event), scope)
    .unwrap();
assert_eq!(emitted_count.load(Ordering::SeqCst), 1); // the admitted draft, with no relays yet
assert!( // the publication still has delivery work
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
// It still saves the unchanged record but emits nothing: no relay was added.
assert_eq!(emitted_count.load(Ordering::SeqCst), 2);

publications.stop(id).unwrap();
assert!(publications.publication(id).unwrap().is_terminal());

```

### Automatic signing, a relay's answer, and reopening after

`start_delivery` wires in real `fava-accounts` and `fava-routing` values, plus a relay factory.
The `Transport` below is a minimal, in-process one, standing in for a real network connection; the
factory pools one `Relay` per `(RelayUrl, Option<PublicKey>)` pair it's asked for.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::future::Future;
# use std::pin::Pin;
# use std::sync::{Arc, Mutex};
# use fava_accounts::FavaAccounts;
# use fava_event_model::{Event, EventWithRelays};
# use fava_publications::{PublicationRecord, PublicationStore, FavaPublications, RelayAnswer, StoreFailure};
# use fava_relay::{BoxFuture, InboundFrame, OutboundFrame, Relay, Transport, TransportError, TransportSession, TransportWriter};
# use fava_routing::FavaRouting;
# use fava_scope::{ResolvedScope, Scope, Sources, Update};
# use fava_signer_local::LocalSigner;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl};
# use tokio::sync::{mpsc, oneshot};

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
#             .or_insert_with(|| Relay::new(url, Arc::clone(&transport), Arc::new(|_: EventWithRelays| {})))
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

let (sent, mut received) = mpsc::unbounded_channel::<EventWithRelays>();
let emitted: fava_event_model::EventCallback = Arc::new(move |record| {
    let _ = sent.send(record);
});

let store = MemoryStore::default();
let accounts = FavaAccounts::new();
let publications = FavaPublications::open(store.clone()).unwrap();
publications.on_event(emitted);
publications.start_delivery(
    accounts.clone(),
    FavaRouting::new(),
    relay_factory(Arc::clone(&pool), Arc::clone(&transport)),
);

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
    .publish(Arc::new(unsigned), scope)
    .unwrap();

// First push: the admitted draft, waiting on a signer.
let admitted = received.recv().await.unwrap();
assert!(admitted.event.sig.is_none());

// Attaching a signer for this exact account wakes the wait, and it signs.
accounts.add_signer(Arc::new(LocalSigner::new(keys)));
let signed = received.recv().await.unwrap();
assert!(signed.event.sig.is_some());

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
assert!(accepted.relays.contains(&relay_url));

let publication = publications.publication(id).unwrap();
assert!(matches!(
    publication.answers.get(&relay_url),
    Some(RelayAnswer::Accepted { message, .. }) if message == "stored"
));

// Reopening restores the publication without emitting an arrival.
let (sent_again, mut received_again) = mpsc::unbounded_channel::<EventWithRelays>();
let emitted_again: fava_event_model::EventCallback = Arc::new(move |record| {
    let _ = sent_again.send(record);
});
let reopened = FavaPublications::open(store).unwrap();
reopened.on_event(emitted_again);
reopened.start_delivery(
    FavaAccounts::new(),
    FavaRouting::new(),
    relay_factory(pool, transport),
);
assert!(received_again.try_recv().is_err());
assert!(matches!(
    reopened.publication(id).unwrap().answers.get(&relay_url),
    Some(RelayAnswer::Accepted { .. })
));
# }
```
