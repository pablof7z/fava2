# fava

`fava` is the Nostr SDK entry point for scoped signing, publishing, queries and live subscriptions.
It assembles the domain owners and operation defaults behind `Fava` and its `Scoped` handles.

## How it works

`Fava` assembles `fava-accounts`, `fava-relay-pools`, `fava-routing`, `fava-publications`,
`fava-events`, `fava-observations` and `fava-subscriptions`.
Relay arrivals and publication updates feed the same `fava-events` input. `fava-events` resolves
event changes; `fava-observations` selects events for queries and live subscriptions.

An operation handle carries resolved defaults and overrides. Its methods delegate signing to
`fava-accounts`, publication to `fava-publications`, and subscription work to `fava-observations`
and `fava-subscriptions`.

## Construct the SDK

`Fava::new(publication_store, event_cache, transport)` takes three application-supplied dependencies:

- `PublicationStore` persists publication intent: event, resolved scope, destinations and answers.
- `Arc<dyn EventCache>` supplies stored events and accepts interpreted event changes.
- `Arc<dyn Transport>` supplies relay connections and relay-information documents.

```rust
# use std::sync::Arc;
# use fava::Fava;
# use fava_event_store::EventCache;
# use fava_publications::{PublicationStore, StoreFailure};
# use fava_relay::Transport;
# fn example(store: impl PublicationStore, cache: Arc<dyn EventCache>, transport: Arc<dyn Transport>) -> Result<Fava, StoreFailure> {
let fava = Fava::new(store, cache, transport)?;
# Ok(fava)
# }
```

Construction loads retained publications silently, connects their event and stop callbacks, then
resumes delivery. Stored events come from the supplied cache. Restored publications keep their
saved scopes. The application restores accounts, signers and operation defaults separately on
each launch.

`accounts()`, `routing()` and `relays()` return the shared `FavaAccounts`, `FavaRouting` and
`FavaRelayPools` owners. Account management, router installation and direct relay lookup go through
those owners.

```rust
# use fava::Fava;
# use fava_primitives::{PublicKey, RelayUrl};
# fn example(fava: &Fava, url: RelayUrl, account: PublicKey) {
let relay = fava.relays().relay(url, Some(account));
# }
```

## Choose an operation scope

`apply(scope)` updates defaults for later handles. `default()` captures those defaults;
`scoped(scope)` applies overrides to them. A handle's scope stays fixed, and setting its account
leaves the current account selection unchanged.

```rust
# use fava::{Fava, Scope};
# use fava_primitives::{PublicKey, RelayUrl};
# fn example(fava: &Fava, account: PublicKey, relay: RelayUrl) {
let scoped = fava.scoped(Scope::new().with_account(account).with_exclusive_relays([relay]));
# }
```

## Sign an event

`Scoped::sign(event)` takes a `fava_primitives::Event` and returns a future yielding the same event
with its signature; await it within Tokio. It forwards the scope's account to the single
`FavaAccounts::sign` operation. The scope alone chooses the signer: a scope with no account fails
with `SignError::NoAccount`, whatever the event's author or the current account. `Scoped::account()`
returns that account (`None` when the scope has none), for an app that must finalize a draft for
the account it is about to sign with.

```rust
# use fava::{Fava, Scope};
# use fava_event_builder::EventBuilder;
# use fava_primitives::Kind;
# async fn example(fava: &Fava, author: fava_primitives::PublicKey) -> Result<(), fava_accounts::SignError> {
let event = EventBuilder::new().kind(Kind::TEXT_NOTE).content("hello").finalize(author).unwrap();
let scoped = fava.scoped(Scope::new().with_account(author));
let event = scoped.sign(event).await?;
println!("{} signed {}", event.pubkey, event.id);
# Ok(())
# }
```

Signing waits for the scope account's signer to be attached and available. Waiting yields, and
`fava-accounts` runs the blocking signer call in background work. Later account changes cannot
retarget the event. The future returns one result; dropping it releases its unfinished wait.

## Publish an event

`publish(event)` admits an `Arc<Event>` and returns its `PublicationId`. An event with an absent
signature is admitted too; `fava-publications` retains it and uses `fava-accounts` to await signing
before relay delivery.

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
# use fava::{Fava, ObservationChange};
# use fava_primitives::{Filter, Kind};
# fn example(fava: &Fava) {
let scoped = fava.default();
let filter = Filter::new().kind(Kind::TEXT_NOTE).limit(20);
for event in scoped.query(std::slice::from_ref(&filter)) {
    println!("{}: {}", event.id, event.content);
}
let subscription = scoped.subscribe(filter, Arc::new(|change| match change {
    ObservationChange::AddedOrUpdated(event) => println!("{}: {}", event.id, event.content),
    ObservationChange::Removed(id) => println!("removed: {id}"),
}));
# }
```

Initial backfill calls finish before `subscribe` returns. Later event membership and signature
changes use the same callback, serialized per observation. Each filter limits its one-shot query
result. A subscription applies limits only to stored backfill at opening or refiltering;
matching held events survive refiltering, and later arrivals can grow beyond the limit.
`requests()` exposes relay demand and each relay's progress independently. EOSE reports that a
relay finished its initial response; the subscription continues delivering later events.
`eose()` folds that progress into one `Live<Eose>`: `Waiting` (also while no relay is asked),
`Received` once every relay request has EOSE, or `Closed { relay, message }` once a relay closes
its request. fava-subscriptions owns the rule.

Keeping a subscription or its requests value retains its observation and demand independently of
the original `Fava` handle. Relay-enabled subscriptions require Tokio.
