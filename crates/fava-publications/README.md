# Fava publications

Durable publication intents: an app hands `Publications` one event and a resolved scope, and it
retains everything about delivering that one event — its targets, each relay's answer, whether
routing is finished, and whether the app stopped it — across restarts. Encoding, files and
retention belong to an app-supplied `PublicationStore`; `Publications` only tells it what changed
and loads what it returns. The publication owner an app actually gets — what `fava` assembles —
always has signing, routing and relay delivery wired in, through `Publications::open_with_delivery`.
`Publications::open` is the lower-level constructor underneath that: the same durable save/sink/
store seam, without the delivery assembly, for a caller that wants to drive signing, routing and
sending itself, or that only needs the durable ledger. It isn't a second, equally-finished way to
run publications — delivery is what the product's actual publication owner has.

## State

- Every publication's current `PublicationRecord`, keyed by `PublicationId`, held in memory and
  mirrored to the app's `PublicationStore` on every durable change.
- One `EventRecordCallback` from `fava-event-model`: it carries only the `EventRecord` — the event
  and its relay facts, not the `PublicationId`, `answers`, or `stopped`. Every retained record, on
  creation and after every later durable change, is pushed through it, synchronously, on whichever
  thread made that change — the caller's own thread for `publish`/`answer`/`stop`, or a background
  delivery task's thread for signing/routing/send progress. No lock is held during the push itself
  (see the store contract below for what *is* locked just before it, during `save`). `fava`'s own
  assembly wires this directly into synchronous `fava-events::Events::update` (see that crate's
  README). It's the only thing `Publications` itself offers toward reacting to one publication's
  progress today — there's no retained per-publication live/observation handle, and reading
  `publication(id)` again is a snapshot, not a finished design for watching progress.
- An optional delivery assembly (`Accounts`, `Routing`, and a `Fn(RelayUrl, Option<PublicKey>) ->
  Relay` factory), set once at construction. Present or absent for the whole lifetime of one
  `Publications` value — there's no way to attach or detach it later.
- Needing a Tokio runtime tracks whether `resume` actually reaches `tokio::spawn`, not whether
  `resume` is called. `open_with_delivery` calls `resume` once per record its `load` actually
  returns (an empty store calls it zero times), and `publish` always calls it once more, whether or
  not that `Publications` value has a delivery assembly; a `publish` call that returns `Err` (either
  `PublishError` variant) never reaches `resume` at all. `resume` itself only calls `tokio::spawn` —
  which panics outside a runtime — when `delivery` is `Some`; it returns immediately otherwise.
  Storage-only `Publications::open` always has `delivery: None`, so every `resume` call on it
  returns before ever spawning: neither constructing nor publishing through it needs a Tokio
  runtime.
- One cancellation token per publication currently being delivered, shared across every `Clone` of
  one `Publications` value. A running delivery task holds its own clone of `Publications`, so
  dropping every clone the caller holds doesn't stop it by itself — only `stop`, or the task
  finishing on its own, does.
- `Publications` is a cheap `Clone` handle onto all of the above.

## Durable intent

`PublicationId` is a stable identity allocated once, at `publish`, from the current wall-clock
nanoseconds and an in-process counter. It isn't a guaranteed chronological order: if the wall clock
moves backward — even within one process run, let alone across a restart — a later-created id can
sort before an earlier one. `BTreeMap<PublicationId, _>` iterates by this ordering, not by a
separately guaranteed sequence. Its `Display` is 32 lowercase hex characters.

`PublicationRecord` is every durable fact for one publication: `record` (the `EventRecord` itself,
with each known relay's intended/observed timestamp — see `fava-event-model`'s README),
`scope` (the `ResolvedScope` it was published with — see `fava-scope`'s README), `targets` (every
relay it's supposed to reach), `answers` (what each relay that answered said), `routing_finished`
(whether a router-discovered target set can still grow) and `stopped` (whether the app ended its
delivery). `unanswered_relays()` is `targets` minus the keys of `answers`.

`pending(filters)` is the other lookup: it contributes only matching unfinished intents to
observation seeding, using existing signature, routing, target-answer and stopped facts, with no
new persisted lifecycle state of its own. Stopped or fully answered, signed, routing-finished
records remain inspectable by ID through `publication(id)` but are not pending seed sources.
Limits are applied only after every read source is combined.

`publish` can refuse admission before anything is retained, two ways. `PublishError::NoDeliveryPath`
is for a scope with relay work turned off entirely, or with an empty exclusive set and no routers in
play (`ResolvedScope::relays()` false, or `work_relays()` empty with `uses_routers()` false); it's
checked before the store is touched at all, so it never calls `save` and leaves nothing to retry.
`PublishError::Store(StoreFailure)` is for a failure of that first `save` itself. That failure means
`Publications` retains no in-memory entry for the attempt, pushes nothing through the `EventRecordCallback`,
starts no delivery task, and returns no `PublicationId` — it does *not* mean the backend has no
physical trace at all. Whether a failed `save` left a partially- or fully-written record on disk is
the adapter's own write-atomicity contract, not something `Publications` controls or checks. If a
later `load` (on a subsequent `open`/`open_with_delivery`) does find a record from it anyway, that
record is loaded and treated exactly like any other restored one, resuming whatever work it's still
missing if delivery is attached.

### The store contract

```text
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}
```

`load` runs exactly once, at `Publications::open`/`open_with_delivery`, to seed the in-memory
ledger; the order of its result doesn't matter, but a `load` failure aborts construction entirely —
`open`/`open_with_delivery` propagate it as `Err(StoreFailure)` and produce no `Publications` value
at all, so there's nothing yet to call `publish`/`answer`/`stop`/`publication` on. `save` receives
one publication's complete current record, every time anything about it changes durably — there is
no partial update and no `delete`. An implementation already keyed by id is expected to replace
whatever it has stored for that id each call; `fava-publications-store-json`'s
`JsonPublicationStore` is the real, persistent one built this way (see that crate's own README); the
in-memory stand-in in [Using it](#using-it) below does it with a `retain`-then-`push` and is only
that — volatile, not a durable provider. `PublicationRecord`, `PublicationId` and `RelayAnswer` all
derive `serde::{Serialize, Deserialize}` (so do `EventRecord` and `ResolvedScope`, the nested types
a record carries) — an implementation can lean on that directly instead of writing its own
encoding, which is exactly what `JsonPublicationStore` does.

`save` runs under different conditions depending on the caller. `publish`'s own first `save` runs
before the in-memory records map is touched at all, with no lock held. Every later
`save` — from `answer`, `stop`, or routing/signing progress during delivery — runs while the
records `Mutex` is still held (it's released only afterward, before the `EventRecordCallback` push): a slow
or blocking `save` implementation delays every other `answer`/`stop`/`publication`/`publish` call on
this `Publications` value for its duration, and one that calls back into the same `Publications`
value would deadlock on that mutex.

A `save` failure is only sometimes visible to the caller. The first one — inside `publish` —
fails admission and reaches the caller as `PublishError::Store`, and the publication is never
created. Every later `save` goes through an internal path that always resolves `Ok(())` regardless
of what the store actually did: `answer` and `stop` are declared `Result<(), StoreFailure>`, but
nothing in current code ever returns their `Err` case. In-memory progress and the `EventRecordCallback` push
continue either way; a store failure on a later write loses that write without stopping anything
else, and a caller cannot detect the loss from a return value.

`answer` and `stop` share that one internal update path: an unknown `id` is simply ignored — no
`save`, no `EventRecordCallback` push, `Ok(())` regardless. A known `id` always goes through `save` and the
sink, even when the call changes nothing: calling `answer` again for a relay already in `answers`,
or calling `stop` on an already-`stopped` publication, still re-saves and re-emits that otherwise
unchanged record.

## Relay answers

`RelayAnswer` is one relay's first answer:

```text
pub enum RelayAnswer {
    Accepted { message: String, at: Timestamp },
    Refused { message: String },
}
```

`Publications::answer(id, relay, answer)` records it. It doesn't check that `relay` is one of the
publication's `targets` — any relay can be answered for, and an `Accepted` answer for a relay that
was never a target still sets that relay's observed timestamp in the retained `EventRecord` without
adding it to `targets`. It also only accepts the *first* answer for a given relay: calling it again
for a relay already in `answers` doesn't change `answers` (see the store contract above for what it
still does). An `Accepted` answer sets that relay's observed timestamp (`Refused` leaves it `None`,
i.e. still only "intended"). Nothing in `PublicationRecord` aggregates these into one pass/fail
outcome for the whole publication — a `Refused` from one relay doesn't stop delivery to the others,
and doesn't set any flag; a caller wanting "is this publication done" reads `targets`, `answers` and
`unanswered_relays()` itself. Two things the product's own spec states as settled requirements
aren't implemented against today's `PublicationRecord`/`Publications` at all: watching one
publication's destinations and answers change without re-reading `publication(id)` yourself
(`docs/specs/publications.md` A15), and an app-defined "done" condition over them instead of a
caller deriving one itself (A13a). Neither has a settled interface yet — this isn't a case of an
existing method or field being incomplete, the capability itself doesn't exist here.

With `open_with_delivery`, every destination without a settled answer is held with
`relay.send(event)` (`fava-relay`'s own contract: it keeps the relay connected, resends after a
dropped connection, and completes with the relay's `OK`). Its `Sent::Accepted`/`Sent::Refused` are
turned into the `RelayAnswer` above automatically (`Accepted` gets `at: Timestamp::now()`). If a
destination has made twenty live connection attempts with no answer while some other destination
has already been accepted, `Publications` releases that send (`fava_relay::Send::release`) instead
of continuing to hold and retry it: the send stops reconnecting and rewriting the event, but can
still receive an answer that arrives on the connection that was open at the moment of release. Once
that connection ends, `fava-relay` drops the released answer along with it — there's no later
reconnect or rewrite on its behalf, and if no answer arrived first, that relay simply goes
unanswered for the rest of this delivery run. There's no separate knob for the twenty: it isn't
exposed, only current delivery behavior; the bound itself, and the resend/connection-keeping rules
around it, belong to `fava-relay`'s own README.

## Signing during delivery

Only `open_with_delivery` signs anything. `publish` accepts an `EventRecord` whose event may already
carry a valid signature (`fava_event_model::Event::signed()` returns `Some`) — that one is sent as
is, no wait involved. For one admitted without a signature, the per-publication delivery work asks
`fava_accounts::Accounts::wait_and_sign(builder, author)`, rebuilding a fresh `EventBuilder` from
the draft's `kind`, `tags`, `content` and `created_at`, with `author` being `scope.account()` if
set, else the draft's own `pubkey`, and reads its `SigningRequest::live()`. Rebuilding means the
final signed event's `pubkey` — and so its `id`, since both are hashed into it — can differ from
the originally admitted draft's, whenever `scope.account()` names a different key; that's current
implementation behavior, not a documented product contract.

A `SigningRequest` only ends three ways, and `fava-accounts` decides which (see that crate's own
README for when):

- a signer becomes available for `author` and signs successfully: `Ok(event)`. The now-signed event
  replaces the unsigned one in the durable record (a real `save`, through the same `change` path as
  `answer`/`stop`), and sending proceeds.
- a signer is available for `author` but its own `sign` call fails: `Err(SignError::Signer(error))`.
- the request is released while still waiting (the caller drops its retaining handle): its `Live`
  closes without ever producing a value at all — not an `Err`, just nothing.

A missing or currently-unavailable signer for `author`, an unknown account, or no account selected
at all are **not** errors on this path: `fava-accounts`'s scheduler simply leaves the request
waiting and re-checks it on every later account-state change, for as long as it's retained.
`SignError::NoCurrentAccount`/`UnknownAccount`/`SignerUnavailable` come from `Accounts::sign`, the
separate, immediate, non-waiting method reachable as `Scoped::sign` (via `fava`'s `Fava::scoped`/
`Fava::default`) for interactive signing — `wait_and_sign` never produces them. A required, single
async, scope-respecting signing operation is meant to replace that immediate `Scoped::sign` door for
an app: the product's own settled direction is one way to sign, not two ("one way of signing,"
"signing to go through one door," 2026-08-19; architected around signing being able to "take actual
real time," 2026-08-12) — but the exact mechanism and interface for it aren't settled yet. That's a
separate question from whichever async interface the `Signer` trait itself might get, which the
spec parks on its own (`docs/specs/accounts.md` A5); this crate has no part in either.

Either of the last two outcomes above ends the per-publication delivery task the same way: nothing
is written to `PublicationRecord` about why, no `PublishError`-like type is produced, and the draft
stays unsigned. This is a runtime delivery failure, separate from durable intent and from relay
answers: no relay is contacted for it, no `RelayAnswer::Refused` is recorded, and nothing marks the
publication done or failed. The product requires a runtime signing failure like this to be visible
to the app somehow (`docs/specs/publications.md` A7); today's `PublicationRecord` carries nothing
about it, and the interface that would make it visible is unsettled, not just missing. There is no
public method to retry it; `resume`, the only thing that
starts a delivery task for an already-admitted publication, is private. `stop(id)` cancels a
publication's delivery task outright, including a signing wait still in progress, without erasing
its durable intent; `answer(id, ...)` keeps working on it regardless — delivery state and the
durable record are different things.

## Routing

With an exclusive relay set in scope (`fava-scope`'s `ResolvedScope::uses_routers()` false, which an
exclusive set forces regardless of `on_relays`), `targets` is exactly that exclusive set from the
start and `routing_finished` is `true` immediately — `on_relays` plays no part in delivery while an
exclusive set is present. Otherwise `open_with_delivery` opens a fresh `fava_routing::Route` for
*this* publication alone (each publication that routes gets its own `Route`, not a shared one) and
adds every relay it names to `targets` as it reports them — including while the event is still
unsigned or other relays already have answers — until the route reports `finished()`, at which point
`routing_finished` becomes `true` and the route is dropped. Publications knows nothing about how a
router decides; that contract, and what a real one looks like, is `fava-routing`'s own README.

Only delivery ever flips `routing_finished` — that happens inside `apply_route`, which only runs
during `open_with_delivery`'s delivery work. A publication admitted through storage-only
`Publications::open` with a non-exclusive scope (`uses_routers()` true) starts with
`routing_finished: false` at `publish()` time and stays `false` forever on that `Publications`
value: there's no delivery there to ever finish it.

## API

```text
struct PublicationId(/* private */); // allocated by Publications::publish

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
    NoDeliveryPath,
    Store(StoreFailure),
}
// PublishError: Display + std::error::Error

impl Publications { // Clone
    fn open(store: impl PublicationStore, emitted: EventRecordCallback)
        -> Result<Publications, StoreFailure>
    fn open_with_delivery(
        store: impl PublicationStore,
        accounts: fava_accounts::Accounts,
        routing: fava_routing::Routing,
        relay: impl Fn(RelayUrl, Option<PublicKey>) -> fava_relay::Relay + Send + Sync + 'static,
        emitted: EventRecordCallback,
    ) -> Result<Publications, StoreFailure>
    fn publish(&self, record: fava_event_model::EventRecord, scope: fava_scope::ResolvedScope)
        -> Result<PublicationId, PublishError>
    fn publication(&self, id: PublicationId) -> Option<PublicationRecord>
    fn pending(&self, filters: &[nostr::prelude::Filter]) -> Vec<fava_event_model::EventRecord>
    fn answer(&self, id: PublicationId, relay: RelayUrl, answer: RelayAnswer)
        -> Result<(), StoreFailure>
    fn stop(&self, id: PublicationId) -> Result<(), StoreFailure>
}

type EventRecordCallback = std::sync::Arc<dyn Fn(fava_event_model::EventRecord) + Send + Sync>;
```

An external crate names these shared values from its own dependencies:
`fava-event-model` (`EventRecord`, `Event`, `EventRecordCallback`),
`fava-scope` (`ResolvedScope`, `Scope`, `Sources`, `Update`), `fava-accounts` (`Accounts`,
`SignError`) and `fava-relay`/`fava-routing` for the delivery assembly (`Relay`, `Routing`).

## Using it

### Record a publication without built-in delivery

`Publications::open` is the constructor without a delivery assembly: nothing about accounts,
routing or relays is involved, so the app itself decides how to reach each relay and reports back
through `answer`. It's also the clearest way to see exactly when `save` and the `EventRecordCallback` fire,
without delivery's own calls to the same path mixed in. The store below is a minimal in-memory
stand-in to make that visible — not a real persistence example; see the store contract above for
a real one.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, Publications, RelayAnswer, StoreFailure,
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

let publications = Publications::open(MemoryStore::default(), emitted).unwrap();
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

// Repeating that same relay's answer doesn't change `answers`...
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
// ...but still saves and re-emits the otherwise-unchanged record.
assert_eq!(emitted_count.load(Ordering::SeqCst), 3);

```

### Every way admission can be refused

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationRecord, PublicationStore, Publications, PublishError, StoreFailure,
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

let publications = Publications::open(AlwaysFailingStore, Arc::new(|_record| {})).unwrap();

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
Standing up a real network relay isn't needed to exercise this honestly: the `Transport` below is a
minimal, fully functional one over in-process channels instead of a socket — the same shape
`fava-relay`'s own tests use to prove this exact path — and the factory pools one `Relay` per
`(RelayUrl, Option<PublicKey>)` pair it's asked for, exactly like `fava`'s own real assembly does,
rather than returning one fixed relay for every input.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use fava_accounts::Accounts;
use fava_event_model::{Event, EventRecord};
use fava_publications::{
    PublicationRecord, PublicationStore, Publications, RelayAnswer, StoreFailure,
};
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Relay, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_routing::Routing;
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
let accounts = Accounts::new();
let publications = Publications::open_with_delivery(
    store.clone(),
    accounts.clone(),
    Routing::new(),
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

// First push: the admitted, still-unsigned draft. No signer is attached yet, so
// delivery is waiting on `wait_and_sign` — not failing, just waiting.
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

// Reopening the same store resumes only missing work. There is none here, so no
// new connection is made — but open_with_delivery still re-emits every restored
// record once, which `open` never does.
let (sent_again, mut received_again) = mpsc::unbounded_channel::<EventRecord>();
let emitted_again: fava_event_model::EventRecordCallback = Arc::new(move |record| {
    let _ = sent_again.send(record);
});
let reopened = Publications::open_with_delivery(
    store,
    Accounts::new(),
    Routing::new(),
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
