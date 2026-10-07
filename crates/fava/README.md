# fava

`fava` builds Accounts, Events, Publications, Subscriptions, the relay pool,
Routing and the WebSocket transport, and gives the app one entry point. It
delegates each call to its owner and joins their shutdown. It holds no domain
state.

## Build it

```rust
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let dir = std::env::temp_dir().join(format!("fava-readme-{}", std::process::id()));
# std::fs::create_dir_all(&dir)?;
# std::env::set_current_dir(&dir)?;
# let indexer: nostr::prelude::RelayUrl = "wss://indexer.example".parse()?;
# let fallback: nostr::prelude::RelayUrl = "wss://fallback.example".parse()?;
use fava::{Fava, Stores};
use fava_event_store_sqlite::SqliteEventStore;
use fava_publications_store_json::JsonPublicationStore;
use fava_router_fallback::Fallback;
use fava_router_hints::RelayHints;
use fava_router_outbox::Outbox;
use fava_routing::Routers;

let event_cache: SqliteEventStore =
    SqliteEventStore::create("events.sqlite", Default::default())?;
let fava = Fava::builder(Stores {
    event_cache,
    publication_store: JsonPublicationStore::new("publications"),
})
.build()?
.routers(|fava| {
    Routers::new()
        .with(RelayHints::new(fava))
        .with(Outbox::new(fava, [indexer]).expect("outbox opens"))
        .with(Fallback::new([fallback]))
});
# fava.shutdown().await;
# std::fs::remove_dir_all(&dir)?;
# Ok(())
# }
```

The `routers` closure receives the otherwise complete `Fava`, so routers use it
like app code. Call `routers` once. Without it, `Fava` routes nothing;
explicit relays and destinations still work.

## Use it

```rust,no_run
# use std::collections::BTreeSet;
# use fava::{Fava, Scope, Sources, Stores, Update};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let fava = Fava::builder(Stores { event_cache, publication_store: JsonPublicationStore::new("publications") })
#     .build()?;
# let bob = Keys::generate().public_key();
# let relay: nostr::prelude::RelayUrl = "wss://relay.example".parse()?;
# let signed_event = EventBuilder::new(Kind::TextNote, "gm").finalize(&Keys::generate())?;
// Bob's notes: the cached ones at once, then what relays send.
let mut notes = fava.subscribe(Filter::new().kind(Kind::TextNote).author(bob))?;
while let Some(item) = notes.next().await {
    /* Item::Event, Removed, RelayAdded, RelayRemoved, Eose, Closed */
}

// Publish with the defaults, or with one scoped snapshot.
let publication = fava.publish(EventBuilder::new(Kind::TextNote, "gm"))?;
fava.scoped(Scope {
    account: Update::set(Some(bob)),
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay.clone()])),
        ..Default::default()
    },
})?.publish(signed_event)?;

// One relay, for what only that relay says.
let relay = fava.relays().relay(relay, None);
let req = relay.req([Filter::new().kind(Kind::TextNote)]);
let count = relay.count([Filter::new().kind(Kind::Reaction)]).await;
let document = relay.nip11();
# Ok(())
# }
```

`Fava::apply(scope)?` atomically changes the shared defaults seen by later
ordinary calls. `Fava::scoped(scope)?` snapshots those defaults, applies the
partial scope, and returns a cloneable `FavaHandle`. Its `sign`, `publish`,
`query`, `count`, `watch`, and `subscribe` methods all use that immutable
snapshot; later `apply` calls cannot change admitted work. `watch` still forces
both relay work and routing off: it consults no router and opens no relay
request, regardless of that snapshot.

`sources.on_relays` names relay URLs to ask or publish on. Routers may add URLs
when `routing` is true. `exclusive_relays` limits admitted event sources to
those relays or retained publications intended for those relays; a bare local
event does not qualify. On its own it also supplies `on_relays`,
and it limits publication destinations to those relays. Supplying either URL set defaults `routing` to false unless that
same scope explicitly sets it true. `relays: false` opens no REQ, and a publish
under it returns `PublishError::NoDeliveryPath`.
`cache: false` omits accepted history selected by the caller's filters. Query
and count still include matching retained publication records; watch and
subscribe open with those same records, retain the accepted support needed for
replacement and deletion, and observe future level changes. A scoped account
selects signing and required read AUTH without changing the current account.

A resolved scope with `exclusive_relays` set and routing enabled is rejected at
`scoped` or `apply`. `scoped` returns no handle, and `apply` leaves all shared
defaults unchanged. Exclusivity with omitted routing is valid because it
normalizes routing to false; `on_relays` without exclusivity remains valid with
routing enabled.

Scope normalization produces ordinary patch values; Fava retains no record of
whether a value was explicit or derived. Clearing `exclusive_relays` later does
not undo a previously derived `on_relays` value or restore an earlier routing
value, and the clear writes routing false when that Scope omits routing. Order
matters: an `on_relays`-only Scope after `routing: true` writes routing false
again. Callers that want a particular reset explicitly supply the desired
`on_relays` and `routing` values, together in one Scope when needed atomically.

`fava` re-exports the scope types (`Scope`, `Sources`, `Update`,
`ResolvedScope`, `ScopeError`), the subscription types (`Subscription`, `Request`,
`LiveFilter`, `EventRecord`, `Item`, `Results`, `RelayReply`, `RelayStatus`), `EventStoreError` (the one error of `query`, `count`, `watch` and
`subscribe`), the relay types (`Relay`, `Req`, `ReqPhase`, `ReqState`, `Count`, `Sent`,
`RelayDocument`) and `RelayPool`.

The builder declines every AUTH challenge and uses the WebSocket transport.
`.transport(..)` takes another transport and `.auth_policy(..)` an AUTH
policy; AUTH events are signed through Accounts. A publish needs relay work
and either an explicit relay or routing; otherwise it returns
`PublishError::NoDeliveryPath` before admission. A routed publication may start
with no destination. Dropping a `Publication` handle does not cancel the
publication.

`Fava` is cloneable. Awaiting `fava.shutdown()` stops all owners and proves
their tasks have finished; a `Fava` that is never shut down keeps its store and
connections alive. See [fava](../../docs/specs/fava.md)
and [product](../../docs/specs/product.md).
