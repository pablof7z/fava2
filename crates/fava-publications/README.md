# Fava publications

Durable publication intents: an app hands `Publications` one event and a resolved scope, and it
retains everything about delivering that one event — its targets, each relay's answer, whether
routing is finished, and whether the app stopped it — across restarts. Encoding, files and
retention belong to an app-supplied `PublicationStore`; `Publications` only tells it what changed
and loads what it returns. Signing an unsigned event, finding destinations through routers, and
sending to relays are all optional: `Publications::open` tracks durable intent and relay answers on
its own; `Publications::open_with_delivery` additionally assembles real `fava-accounts`,
`fava-routing` and `fava-relay` values to drive all three automatically.

## State

- Every publication's current `PublicationRecord`, keyed by `PublicationId`, held in memory and
  mirrored to the app's `PublicationStore` on every durable change.
- One `RecordSink` (re-exported from `fava-relay`): every retained record — on creation and after
  every later change — is pushed through it. `fava`'s own assembly uses this to feed
  `fava-events::Events::update` on a background thread (see that crate's README); a caller wanting
  its own reactive view wires the same sink into its own consumer instead of polling `publication`.
- An optional delivery assembly (`Accounts`, `Routing`, and a `Fn(RelayUrl, Option<PublicKey>) ->
  Relay` factory), set once at construction. Present or absent for the whole lifetime of one
  `Publications` value — there's no way to attach or detach it later.
- One cancellation token per publication currently being delivered, and a `TaskTracker` for the
  spawned per-publication work; a closed flag that `shutdown` sets and `publish` checks.
- `Publications` is a cheap `Clone` handle onto that shared state.

## Durable intent

`PublicationId` is a stable identity allocated once, at `publish`, from the current wall-clock
nanoseconds and an in-process counter; ordering within one run follows creation order (hence
`BTreeMap<PublicationId, _>` iterates oldest-first), but that isn't guaranteed across a process
restart if the system clock moves backward. Its `Display` is 32 lowercase hex characters.

`PublicationRecord` is every durable fact for one publication: `record` (the `EventRecord` itself,
with each known relay's intended/observed timestamp — see `fava-event-model`'s README),
`scope` (the `ResolvedScope` it was published with — see `fava-scope`'s README), `targets` (every
relay it's supposed to reach), `answers` (what each relay that answered said), `routing_finished`
(whether a router-discovered target set can still grow) and `stopped` (whether the app ended its
delivery). `unanswered_relays()` is `targets` minus the keys of `answers`.

`publish` can refuse admission before anything is retained: `PublishError::Closed` once
`shutdown` has run, and `PublishError::NoDeliveryPath` for a scope with relay work turned off
entirely, or with an empty exclusive set and no routers in play (`ResolvedScope::relays()` false,
or `work_relays()` empty with `uses_routers()` false). Neither leaves any trace in the store —
there is no record to retry.

### The store contract

```text
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}
```

`load` runs exactly once, at `Publications::open`/`open_with_delivery`, to seed the in-memory
ledger; the order of its result doesn't matter. `save` receives one publication's complete current
record, every time anything about it changes durably — there is no partial update and no `delete`.
An implementation already keyed by id is expected to replace whatever it has stored for that id each
call; `fava-publications-store-json`'s `JsonPublicationStore` does this with one file per id (see
that crate's README for the real, production implementation), and the in-memory store in
[Using it](#using-it) below does it with a `retain`-then-`push`.

A `save` failure is only sometimes visible to the caller. The first one — inside `publish` — is
load-bearing: it fails admission and reaches the caller as `PublishError::Store`, and the
publication is never created. Every later `save` — from `answer`, `stop`, or routing/signing
progress during delivery — goes through an internal path that always resolves `Ok(())` regardless
of what the store actually did: `answer` and `stop` are declared `Result<(), StoreFailure>`, but
nothing in current code ever returns their `Err` case. In-memory progress and the `RecordSink` push
continue either way; a store failure on a later write loses that write without stopping anything
else, and a caller cannot detect the loss from a return value.

## Relay answers

`RelayAnswer` is one relay's first answer:

```text
pub enum RelayAnswer {
    Accepted { message: String, at: Timestamp },
    Refused { message: String },
}
```

`Publications::answer(id, relay, answer)` records it. It doesn't check that `relay` is one of the
publication's `targets` — any relay can be answered for. It also only accepts the *first* answer for
a given relay: calling it again for a relay already in `answers` is a no-op. An `Accepted` answer
additionally sets that relay's observed timestamp on the retained `EventRecord` (`Refused` leaves it
`None`, i.e. still only "intended"). Nothing in `PublicationRecord` aggregates these into one
pass/fail outcome for the whole publication — a `Refused` from one relay doesn't stop delivery to
the others, and doesn't set any flag; a caller wanting "is this publication done" reads `targets`,
`answers` and `unanswered_relays()` itself.

With `open_with_delivery`, every destination without a settled answer is held with
`relay.send(event)` (`fava-relay`'s own contract: it keeps the relay connected, resends after a
dropped connection, and completes with the relay's `OK`). Its `Sent::Accepted`/`Sent::Refused` are
turned into the `RelayAnswer` above automatically (`Accepted` gets `at: Timestamp::now()`). If a
destination has made twenty live connection attempts with no answer while some other destination
has already been accepted, `Publications` stops actively polling that send and keeps waiting on it
in the background; whatever answer eventually arrives — even much later — is still recorded through
the same `answer` path. There's no separate knob for the twenty: it isn't exposed, only current
delivery behavior.

## Signing during delivery

Only `open_with_delivery` signs anything. `publish` accepts an `EventRecord` whose event may already
carry a valid signature (`fava_event_model::Event::signed()` returns `Some`) — that one is sent as
is. For one admitted without a signature, the per-publication delivery work asks
`fava_accounts::Accounts::wait_and_sign(builder, author)` (`author` is `scope.account()`, falling
back to the event's own `pubkey`) and reads its `SigningRequest::live()`. Three things end that
wait, and all three end it the *same* way — the per-publication delivery task stops, nothing is
written to `PublicationRecord` about why, and no `PublishError`-like type is produced for it:

- the request resolves to `Ok(event)`: the now-signed event replaces the unsigned one in the
  durable record (a real `save`, going through the same `change` path as `answer`/`stop`), and
  sending proceeds;
- the request resolves to `Err(sign_error)` (a `fava_accounts::SignError` — unavailable signer,
  unknown or no current account, closed `Accounts`, or the signer's own error; see that crate's
  README for when each one happens): the task stops, and the record keeps its unsigned event;
- the request's `Live` closes without resolving (e.g. `Accounts` shuts down while still waiting):
  same outcome.

There is no public retry call for a stalled or failed signature. The only thing in current code that
starts a delivery task for an existing, already-admitted publication is `resume`, and it is private:
it runs once per restored record inside `open_with_delivery`, and once for a freshly admitted one
inside `publish`. Concretely, if signing fails or keeps waiting past whatever the app considers
reasonable, resuming it means constructing a new `Publications` with `open_with_delivery` over the
same store — a fresh process start, or an app-level restart of its own assembly, not a method on
`Publications` itself. `stop(id)` cancels a publication's delivery task outright, including a
signing wait still in progress, without erasing its durable intent; `answer(id, ...)` keeps working
on it regardless — delivery state and the durable record are different things.

## Routing

With an exclusive relay set in scope (`fava-scope`'s `ResolvedScope::uses_routers()` false),
`targets` is exactly that set from the start and `routing_finished` is `true` immediately. Otherwise
`open_with_delivery` opens a `fava_routing::Route` and adds every relay it names to `targets` as it
reports them — including while the event is still unsigned or other relays already have answers —
until the route reports `finished()`, at which point `routing_finished` becomes `true` and the route
is dropped. Publications knows nothing about how a router decides; that contract, and what a real
one looks like, is `fava-routing`'s own README.

## API

```text
impl PublicationId {
    fn new() -> PublicationId
}

enum RelayAnswer {
    Accepted { message: String, at: nostr::prelude::Timestamp },
    Refused { message: String },
}

struct PublicationRecord {
    id: PublicationId,
    record: fava_event_model::EventRecord,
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
    Closed,
    NoDeliveryPath,
    Store(StoreFailure),
}
// PublishError: Display + std::error::Error

impl Publications { // Clone
    fn open(store: impl PublicationStore, emitted: RecordSink)
        -> Result<Publications, StoreFailure>
    fn open_with_delivery(
        store: impl PublicationStore,
        accounts: fava_accounts::Accounts,
        routing: fava_routing::Routing,
        relay: impl Fn(RelayUrl, Option<PublicKey>) -> fava_relay::Relay + Send + Sync + 'static,
        emitted: RecordSink,
    ) -> Result<Publications, StoreFailure>
    fn publish(&self, record: fava_event_model::EventRecord, scope: fava_scope::ResolvedScope)
        -> Result<PublicationId, PublishError>
    fn publication(&self, id: PublicationId) -> Option<PublicationRecord>
    fn answer(&self, id: PublicationId, relay: RelayUrl, answer: RelayAnswer)
        -> Result<(), StoreFailure>
    fn stop(&self, id: PublicationId) -> Result<(), StoreFailure>
    fn shutdown(&self) -> impl std::future::Future<Output = ()> + Send + 'static
}

type RecordSink = std::sync::Arc<dyn Fn(fava_event_model::EventRecord) + Send + Sync>;
```

`fava-publications` re-exports only `RecordSink` (from `fava-relay`). Everything else above an
external crate names from its own dependency: `fava-event-model` (`EventRecord`, `Event`),
`fava-scope` (`ResolvedScope`, `Scope`, `Sources`, `Update`), `fava-accounts` (`Accounts`,
`SignError`) and `fava-relay`/`fava-routing` for the delivery assembly (`Relay`, `Routing`).

## Using it

### Record a publication without built-in delivery

Without a delivery assembly, `Publications` is a plain durable ledger: the app provides an already
admitted record (signed or not — that's its own call) and records every relay's answer itself.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationRecord, PublicationStore, Publications, RelayAnswer, StoreFailure,
};
use fava_scope::{ResolvedScope, Scope, Sources};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

// An app's own durable store: here, a `Vec` guarded by a `Mutex`.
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

let publications = Publications::open(MemoryStore::default(), Arc::new(|_record| {})).unwrap();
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

let publication = publications.publication(id).unwrap();
assert!(matches!(
    publication.answers.get(&relay),
    Some(RelayAnswer::Accepted { message, .. }) if message == "stored"
));
assert!(publication.unanswered_relays().next().is_none());
```

### Assemble automatic delivery

`open_with_delivery` wires in the real `fava-accounts`, `fava-routing` and `fava-relay` values that
drive signing, routing and sending. `fava-transport-websocket`'s `WebSocketTransport` is the real
production `Transport`; constructing it opens no connection by itself.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava_accounts::Accounts;
use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationRecord, PublicationStore, Publications, RelayAnswer, StoreFailure,
};
use fava_relay::{Relay, Transport};
use fava_routing::Routing;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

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
# #[tokio::main]
# async fn main() {
let keys = Keys::generate();
let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
let transport: Arc<dyn Transport> = Arc::new(WebSocketTransport::new());
let relay = Relay::new(relay_url.clone(), transport, Arc::new(|_record| {}));

let publications = Publications::open_with_delivery(
    MemoryStore::default(),
    Accounts::new(),
    Routing::new(),
    move |_url, _account| relay.clone(),
    Arc::new(|_record| {}),
)
.unwrap();

let signed = EventBuilder::new(Kind::TextNote, "gm")
    .finalize(&keys)
    .unwrap();
let unsigned: Event = Event {
    sig: None,
    ..signed.into()
};
let scope = ResolvedScope::from(Scope {
    account: Update::set(Some(keys.public_key())),
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
        ..Default::default()
    },
});

let id = publications
    .publish(EventRecord::new(Arc::new(unsigned), BTreeMap::new()), scope)
    .unwrap();

// No signer is attached yet: stopping now cancels the waiting delivery task
// outright, before it ever asks for a signature or opens a connection.
publications.stop(id).unwrap();

// The durable record and its relay answers stay independent of that:
// answer() always just records the fact, whatever delivery is doing.
publications
    .answer(
        id,
        relay_url.clone(),
        RelayAnswer::Accepted {
            message: "late".into(),
            at: Timestamp::from_secs(9),
        },
    )
    .unwrap();

assert!(matches!(
    publications.publication(id).unwrap().answers.get(&relay_url),
    Some(RelayAnswer::Accepted { message, .. }) if message == "late"
));
# }
```
