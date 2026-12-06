# fava-publications

Publishes Nostr events and exposes their changing signing, routing and relay-delivery progress.
Callers supply an event, delivery settings and a publication store. Each publication has a stable
ID and one live state containing its saved record and any runtime signing error.

The owner saves the intent before starting delivery. Signing, discovered destinations and relay
answers update that state; readers wake and read the latest snapshot. Event and stop callbacks
separately deliver the changes needed by event consumers.

## Open and resume publications

`FavaPublications::open(store)` silently loads the records returned by the supplied `PublicationStore`.
Clones share the same publications. Attach event consumers, then supply routing and
relay lookup through `start_delivery` to resume unfinished delivery inside Tokio.

```rust
# use std::sync::Arc;
# use fava_publications::{FavaPublications, PublicationStore, StoreFailure};
# fn example(store: impl PublicationStore) -> Result<FavaPublications, StoreFailure> {
let publications = FavaPublications::open(store)?;
publications.on_event(Arc::new(|record| {
    println!("event {} accepted by {:?}", record.event.id, record.relays);
}));
publications.on_stop(Arc::new(|id| println!("stopped event: {id}")));
# Ok(publications)
# }
```

```rust
# use std::sync::Arc;
# use fava_publications::FavaPublications;
# use fava_relay::Relay;
# use fava_routing::FavaRouting;
# use fava_primitives::{PublicKey, RelayUrl};
# fn example(publications: &FavaPublications, routing: FavaRouting,
#     relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static) {
publications.start_delivery(routing, relay_for);
# }
```

Delivery continues independently of progress readers; dropping a view leaves the intent retained
by the owner.

## Publish and observe progress

`publish(impl Into<Publishable>, Scope)` saves the event and the publishing session and
returns a `PublicationId`. A builder (an `EventBuilderExt` that converts into an `EventBuilder`) is finalized first, authored
by the scope's session key unless it names an author; an `Event` or `Arc<Event>` is saved as it
is. A builder with no session fails with `PublishError::NoSigner`, one with no kind with
`PublishError::Build`.
`publication(id)` returns `Option<Live<PublicationState>>`, including for retained stopped or
finished publications. Unknown IDs return `None`. `publications()` returns every currently retained
publication (restored and in-session) as `Vec<Live<PublicationState>>` in `PublicationId` order.

`PublicationState::record` is the publication's `PublicationRecord`:

- `event`: the event, with its signature when available.
- `session`: the publishing scope's session key. It differs from the event's author when you republish someone else's event.
- `targets`, `answers`, and `gave_up`: intended destinations, each relay's first factual `Accepted`
  or `Refused` answer (including its message), and target relays where local delivery gave up after
  20 connection attempts once another relay accepted. `unanswered_relays()` identifies pending
  targets (neither answered nor given up). `deliveries()` is what an app lists: each relay once,
  with its factual answer or give-up flag, and `RelayDelivery::status()` is the line to show
  (`accepted`, `refused: <relay's text>`, `gave up`, `waiting`). `RelayAnswer` displays factual
  answers the same way.
- `routing_finished` and `stopped`: destination discovery has finished, and delivery was
  cancelled.

`PublicationState::signing_error` is an `Option<fava_signer::SignError>`. An unstopped unsigned
event with no error is awaiting a signature, including while the signing call is running. An error
reports why that delivery attempt ended. This error is runtime state; `PublicationStore` saves
the `PublicationRecord`. `PublicationState::signature_state()` folds the signature and the error
into one `SignatureState` (`Signed`, `Failed` or `Waiting`) whose `Display` is the signature in
hex, the failure's text, or `waiting for the signer`.

Read the snapshot first, then await `changed()` and reread it:

```rust
# use std::sync::Arc;
# use fava_primitives::Event;
# use fava_publications::FavaPublications;
# use fava_scope::Scope;
# async fn example(publications: &FavaPublications, event: Arc<Event>, scope: Scope)
#     -> Result<(), Box<dyn std::error::Error>> {
let id = publications.publish(event, scope)?;
let mut progress = publications.publication(id).expect("admitted publication");
loop {
    let state = progress.snapshot();
    let record = &state.record;
    println!("{} signed: {}", record.event.id, record.event.sig.is_some());
    for relay in record.unanswered_relays() {
        println!("{relay}: pending");
    }
    for (relay, answer) in &record.answers {
        println!("{relay}: {answer:?}");
    }
    if let Some(error) = &state.signing_error {
        eprintln!("signing failed: {error}");
        break;
    }
    if record.is_terminal() {
        break;
    }
    progress.changed().await?;
}
# Ok(())
# }
```

`PublicationRecord::is_terminal()` means stopped, or signed with routing finished and every
target answered or given up on. A refusal or local give-up settles its target too. Signing errors
remain distinct from this durable terminality.

Publishing requires a relay delivery path in the scope and a successful initial save. An unsigned
event is signed by the signer whose key is its author. `publish` refuses an unsigned event
immediately when the scope has no signer (`PublishError::NoSigner`) or its signer is not the
author (`PublishError::SignerMismatch`). The signer lives in memory beside the record only while
signing is pending or in flight and is dropped immediately once `Signer::signature` resolves (or on
`stop(id)`), before relay delivery completes; a pre-signed event never retains a signer. The record
stores only `session` (`Option<PublicKey>`), which is forwarded directly to `Relay::send` for
NIP-42 AUTH (policies obtain signers themselves). A signer whose remote end is offline leaves the
sign request pending in the signer. Signing preserves the finalized event's author, fields and ID.

After a restart, a restored unsigned publication stays saved and unsigned with
`SignError::SignerUnavailable(pubkey)` as its signing error until `bind_signer(signer)` provides
the signer whose key is its event's author. `bind_signer` binds that signer solely to unsigned,
unfinished publications by that key that have no signer of its own and was not refused by one
(`SignError::Signer(..)`), then resumes each (retaining nothing when no unsigned publication
matches). It is safe to repeat, and it takes nothing back: an unsigned publication already bound
keeps its signer until signing settles or `stop(id)` runs.

## Stop delivery and drop teardown

`stop(id)` marks the record stopped and cancels unfinished signing, routing and sends. Its
in-memory receipt remains readable through the same progress view. A late factual relay answer
can still update a stopped publication.

```rust
# use fava_publications::{FavaPublications, PublicationId};
# fn example(publications: &FavaPublications, id: PublicationId) {
let progress = publications.publication(id).expect("retained publication");
publications.stop(id);
assert!(progress.snapshot().record.stopped);
# }
```

Dropping the last `FavaPublications` handle cancels every in-flight delivery task promptly (releasing
routing, relay send, and signing handles) without marking records `stopped`, calling
`PublicationStore::save`, deleting durable files, or invoking callbacks, so reopening against the
same store resumes unfinished publications normally.

## Receive event and stop callbacks

`on_event(callback)` supplies `EventWithRelays` on admission, signing and each new `Accepted`
answer. Its relay set contains accepting relays, initially empty; intended destinations remain
in `record.targets`. Routing changes and refusals notify progress readers.

`on_stop(callback)` receives the event ID when a publication becomes stopped. Event and stop
callbacks run synchronously in transition order. A stopped publication can emit an event after
a late acceptance; its `stopped` flag remains set.

## Route and deliver to relays

With an exclusive relay set, those relays are the complete target set. Otherwise delivery starts
with the scope's relays and adds destinations reported by its `fava_routing::Route`, setting
`routing_finished` when the route finishes. Targets accumulate as routing proceeds.

Each unanswered target retains a `Relay::send`. After another target accepts, a send with twenty
connection attempts is released and recorded in `gave_up`, settling that target for
`unanswered_relays()`, `is_terminal()`, and intended-relay projections without fabricating a
factual `RelayAnswer`; if a late factual reply still arrives on the open connection, it is recorded
in `answers` and removed from `gave_up`.

Callers can drive relay delivery for a signed event and an exclusive relay set using `open`,
`publish`, `answer` and `stop`. `answer(id, relay, answer)` records a relay's first factual answer;
accepted relays can include relays outside the intended targets.

```rust
# use fava_publications::{FavaPublications, PublicationId, RelayAnswer};
# use fava_primitives::RelayUrl;
# fn example(publications: &FavaPublications, id: PublicationId, relay: RelayUrl, message: String) {
publications.answer(id, relay, RelayAnswer::Accepted { message });
# }
```

## Supply a publication store

```text
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}
```

`load` runs once at `open`; its failure aborts construction. `save` receives one complete record
on admission and every durable transition, including stopping and completion. The adapter owns
encoding, files and terminal-record retention. `PublicationRecord`, `PublicationId` and
`RelayAnswer` support Serde serialization.

The first save precedes in-memory admission. Its failure returns `PublishError::Store`.
Later save failures leave in-memory progress and event delivery running. The owner keeps its
records lock across later saves and event/stop callbacks; implementations must return without
reading or changing publications through that same owner. Progress readers are notified after
the updated state is committed and the records lock is released.

## Swift

With the `uniffi` feature `PublicationId`, `PublicationRecord`, `PublicationState` and
`StoreFailure` are Swift objects whose fields Swift reads one call at a time, `RelayAnswer` is a
Swift enum, `PublishError` is a thrown error, and `AnyPublicationStore` is the empty trait a store
crate implements and hands out as an `Arc<dyn AnyPublicationStore>`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
