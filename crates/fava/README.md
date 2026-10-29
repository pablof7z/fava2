# fava

`fava` is the Nostr SDK entry point for scoped signing, publishing, queries and live subscriptions.
It assembles the domain owners and operation defaults behind `Fava` and its `Scoped` handles.

## How it works

`Fava` assembles `fava-relay-pools`, `fava-routing`, `fava-publications`,
`fava-events`, `fava-observations` and `fava-subscriptions`.
Relay arrivals and publication updates feed the same `fava-events` input. `fava-events` resolves
event changes; `fava-observations` selects events for queries and live subscriptions.

An operation handle carries resolved defaults and overrides, including the signer
(`fava-signer`'s `Signer`, carried by `fava-scope`). Signing asks that signer directly; publication
goes to `fava-publications` and subscription work to `fava-observations` and `fava-subscriptions`.

## Construct the SDK

`Fava::new(publication_store, event_cache, transport, signers)` takes four application-supplied dependencies:

- `PublicationStore` persists publication intent: event, connection account, destinations and answers.
- `Arc<dyn EventCache>` supplies stored events and accepts interpreted event changes.
- `Arc<dyn Transport>` supplies relay connections and relay-information documents.
- `signers` (`impl IntoIterator<Item = Arc<dyn Signer>>`) bind only the unsigned publications
  restored from the store, each by its event's author. They do not become the default signer.

```rust
# use std::sync::Arc;
# use fava::{Fava, Signer};
# use fava_event_store::EventCache;
# use fava_publications::{PublicationStore, StoreFailure};
# use fava_relay::Transport;
# fn example(store: impl PublicationStore, cache: Arc<dyn EventCache>, transport: Arc<dyn Transport>, signers: Vec<Arc<dyn Signer>>) -> Result<Fava, StoreFailure> {
let fava = Fava::new(store, cache, transport, signers)?;
# Ok(fava)
# }
```

Construction loads retained publications silently, connects their event and stop callbacks, then
resumes delivery. Stored events come from the supplied cache. The application restores its signers
(an offline remote signer included, since a signer object always exists) and operation defaults
on each launch, before constructing `Fava`. A restored unsigned publication whose author has no
signer in `signers` waits, saved and unsigned, with `SignError::SignerUnavailable(pubkey)`, and
signs on a later start that passes that signer.

`routing()` and `relays()` return the shared `FavaRouting` and `FavaRelayPools` owners. Router
installation and direct relay lookup go through those owners. Which accounts an app knows and
offers is app state: the app holds its signers.

```rust
# use fava::Fava;
# use fava_primitives::{PublicKey, RelayUrl};
# fn example(fava: &Fava, url: RelayUrl, account: PublicKey) {
let relay = fava.relays().relay(url, Some(account));
# }
```

## Choose an operation scope

`apply(scope)` updates defaults for later handles; `Scope::new().with_signer(signer)` is the one way
to tell fava which signer to use by default. `defaults()` returns the defaults as a
`Live<ResolvedScope>`, so something that follows the current account (a query on its own notes)
sees a switch. `default()` captures those defaults; `scoped(scope)` applies overrides to them. A
handle's scope stays fixed. The scope's account is its signer's public key.

```rust
# use std::sync::Arc;
# use fava::{Fava, Scope, Signer};
# use fava_primitives::RelayUrl;
# fn example(fava: &Fava, signer: Arc<dyn Signer>, relay: RelayUrl) {
fava.apply(Scope::new().with_signer(signer.clone()));
let scoped = fava.scoped(Scope::new().with_signer(signer).with_exclusive_relays([relay]));
# }
```

## Sign an event

`Scoped::sign(draft)` takes an `EventBuilder`, or an `Event` or `&Event`, and returns a future
yielding the event finalized as the scope's signer and signed. What the draft keeps and replaces is
the `Signer::sign` contract of `fava-signer`. The scope alone chooses the signer: a scope with
no signer fails with `SignError::NoSigner`, whatever the event's author. `Scoped::account()`
returns the signer's public key (`None` when the scope has none).

```rust
# use std::sync::Arc;
# use fava::{Fava, Scope, SignError, Signer};
# use fava_event_builder::EventBuilder;
# use fava_primitives::Kind;
# async fn example(fava: &Fava, signer: Arc<dyn Signer>) -> Result<(), SignError> {
let scoped = fava.scoped(Scope::new().with_signer(signer));
let event = scoped.sign(EventBuilder::new().kind(Kind::TEXT_NOTE).content("hello")).await?;
println!("{} signed {}", event.pubkey, event.id);
# Ok(())
# }
```

A signer that cannot answer right now (a remote signer that is offline) keeps the future pending
and owns that waiting; `Err` is its final refusal. Later default changes cannot retarget the event.
The future returns one result; dropping it abandons the request.

## Publish an event

`publish(event)` admits an `Arc<Event>` and returns its `PublicationId`. An event with an absent
signature is admitted when the scope's signer is its author (`PublishError::NoSigner` and
`PublishError::SignerMismatch` otherwise); the event is retained and signed with that signer before
relay delivery. Signing adds the signature and changes nothing else: id, author, creation time,
kind, tags and content stay as published. A signed event goes through the scope's account
connection whoever authored it, which is how you republish someone else's event.

```rust
# use std::sync::Arc;
# use fava::Fava;
# use fava_primitives::Event;
# fn example(fava: &Fava, event: Arc<Event>) -> Result<(), fava_publications::PublishError> {
let publication = fava.default().publish(event)?;
let progress = fava.default().publication(publication).expect("admitted publication");
println!("targets: {:?}", progress.snapshot().record.targets);
# Ok(())
# }
```

The publication's `targets` hold the relays it is intended for; the event cache links the event to
a relay only once that relay accepts it or shows it. Publishing and resuming unfinished delivery
work require Tokio.

## Follow publication progress and stop delivery

`publication(id)` returns the owner's `Live<PublicationState>` from any scope. Read its
`record` for the event, targets, relay answers, routing and stopping; `signing_error` reports a
failed signing attempt. An unstopped unsigned event with no error is awaiting its signature.

```rust
# use fava::Fava;
# use fava_publications::PublicationId;
# async fn example(fava: &Fava, id: PublicationId) -> Result<(), Box<dyn std::error::Error>> {
let scoped = fava.default();
let mut progress = scoped.publication(id).expect("retained publication");
loop {
    let state = progress.snapshot();
    println!("answers: {:?}", state.record.answers);
    if let Some(error) = &state.signing_error {
        eprintln!("signing failed: {error}");
        break;
    }
    if state.record.is_terminal() {
        break;
    }
    progress.changed().await?;
}
# Ok(())
# }
```

`stop_publication(id)` forwards cancellation to the same owner and leaves the receipt readable:

```rust
# use fava::Fava;
# use fava_publications::{PublicationId, StoreFailure};
# fn example(fava: &Fava, id: PublicationId) -> Result<(), StoreFailure> {
fava.default().stop_publication(id)?;
assert!(fava.default().publication(id).unwrap().snapshot().record.stopped);
# Ok(())
# }
```

## Query and subscribe

`Scoped::query(filters)` performs a one-shot stored selection and returns `Vec<Arc<Event>>`.
`subscribe(filters, on_change)` combines a live observation with this scope's relay demand.
Both use `fava-observations` selection over `FavaEvents::query`, which is the cache's query;
new publications enter that cache through the same event-processing path as relay arrivals.

```rust
# use std::sync::Arc;
# use fava::Fava;
# use fava_primitives::{Filter, Kind};
# fn example(fava: &Fava) {
let scoped = fava.default();
let filter = Filter::new().kind(Kind::TEXT_NOTE).limit(20);
for event in scoped.query(std::slice::from_ref(&filter)) {
    println!("{}: {}", event.id, event.content);
}
let subscription = scoped.subscribe(filter, Arc::new(|change| {
    for event in &change.added_or_updated {
        println!("{}: {}", event.id, event.content);
    }
    for id in &change.removed {
        println!("removed: {id}");
    }
}));
# }
```

`subscribe_with_options(filters, SubscribeOptions { accepted_staleness: Some(d) }, on_change)`
asks each relay only for the authors of replaceable events (`kind:author`, or `kind:author:d`
with `#d`) not checked there within `d`; other filters are sent whole. Checks come from earlier
subscriptions' REQs that had EOSE, are kept in memory (100,000 keys, set with
`Fava::with_recent_check_capacity`) and are lost on restart.

The whole initial backfill arrives as one change before `subscribe` returns. Later event
membership and signature changes use the same callback, one change per store step (a replacement
lists the new event as added and the old ID as removed), serialized per observation. The cache limits each filter's one-shot query
result (500 when a filter has none). A subscription's limits bound only the stored backfill at opening or refiltering;
matching held events survive refiltering, and later arrivals can grow beyond the limit.
`requests()` exposes relay demand and each relay's progress independently; each `RelayRequest::relay`
is the `Relay` connection holding the REQ, so its `connected()` and `connect_error()` say whether
a `Pending` request is waiting for the relay to come online. EOSE reports that a
relay finished its initial response; the subscription continues delivering later events.
`eose()` folds that progress into one `Live<Eose>`: `Waiting` (also while no relay is asked),
`Received` once every relay request has EOSE, or `Closed { relay, message }` once a relay closes
its request. fava-subscriptions owns the rule.

Keeping a subscription, its `requests()` or its `eose()` value retains its observation and demand
independently of the original `Fava` handle, until the last holder drops. `close()` ends only the
relay demand at once, even while such values are held; matching events that reach the event cache by
other means (a publish, another subscription) still arrive. `stop()` also ends the observation.
Both are idempotent. Relay-enabled subscriptions require Tokio.
