# fava-subscriptions

Owns routing and relay demand for a live filter set. It watches filters and route changes, acquires
the required relay REQs, replaces them when necessary, and releases them when the last demand
handle drops, deciding which relay gets asked for a filter and with what.

## State and ownership

- `FavaSubscriptions::new(routing, relay_for)` takes a `fava_routing::FavaRouting` and a relay factory,
  `Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>`, that supplies the
  `fava_relay::Relay` for one `(relay, account)` pair.
- `subscribe(filters, scope)` returns one `RelayRequests`, whose `requests()` exposes the live
  `RelayRequest` set it currently holds (see `RelayRequest` below). What can be cloned and shared
  is the `Live` value `requests()` returns, via `fava_live`'s registration retention (see Lifetime
  below).

## `RelayRequest`

```text
#[derive(Clone)]
pub struct RelayRequest {
    pub relay: RelayUrl,
    pub filters: Arc<[Filter]>,
    pub progress: Live<ReqProgress>,
}
```

One `RelayRequest` per relay this subscription currently asks something of: the filters actually sent
there (which can be narrower than the subscription's own filters — see Routing below) and that
relay's own REQ progress (`fava_relay::ReqProgress`; see `fava-relay`'s README for `ReqState` and
what EOSE means there). Retaining a `RelayRequest`, or just cloning its `progress`, keeps the
underlying `Arc<Req>` alive through `fava_live`'s registration retention, independently of the
subscription's own bookkeeping (see Lifetime below).

## `subscribe(filters, scope)`

```text
impl FavaSubscriptions { // Clone
    fn new(
        routing: FavaRouting,
        relay_for: Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>,
    ) -> Self
    fn subscribe(&self, filters: Live<Vec<Filter>>, scope: ResolvedScope) -> RelayRequests
}
```

`subscribe` accepts the caller's own `filters: fava_live::Live<Vec<Filter>>` and a
`scope: fava_scope::ResolvedScope`; changing the scope means calling `subscribe` again to start a
new subscription. A relay-level failure surfaces inside one `RelayRequest`'s own `progress`, as
`ReqState::Closed(message)` (see `fava-relay`'s README for `ReqState`).

On the calling thread, `subscribe`:

1. If the scope uses routers (`scope.uses_routers()`, i.e. relay work is enabled and no exclusive
   relay set is in play) and the current filters are non-empty, opens one fresh
   `fava_routing::Route` for this subscription alone via `FavaRouting::route`.
2. Computes the initial demand synchronously (see Routing below), on the calling thread; if the
   factory constructs a new `Relay` here with `Relay::new`, that call needs a Tokio runtime
   available already, since `Relay::new` always spawns its own connection task.
3. When `scope.uses_relays()` is true, spawns one background `tokio::task` that loops on whichever
   changes first, the live filters or the route's own live state, and recomputes demand each time;
   a route, once opened, is re-opened from inside this task whenever the filters change and the
   scope still uses routers.

## Routing: what gets sent where

Demand is computed fresh on every refresh, from the current filters, the scope and the current
route state:

- With relay work enabled and the current filters non-empty, every relay in `scope.work_relays()`
  (the scope's exclusive set if one is set, otherwise its explicit `on_relays`) is asked the
  **full, unnarrowed** current filter set; otherwise demand is empty.
- If the scope uses routers, every destination the current route currently reports is also asked,
  with the narrower filters that destination's router gave it, deduplicated against whatever that
  relay was already asked under the explicit set. A newly discovered destination appears on the
  very next refresh.

A relay's current REQ stays untouched when the new filter list for it is equal, element for
element in the same order, to what it was last given; the same *set* of filters in a different
order still counts as changed. A relay whose wanted filters changed gets a brand-new REQ acquired
and installed before its old one is released — which is also when an unwanted relay's REQ is
finally dropped. A dropped `fava_relay::Req` sends `CLOSE` if the relay happens to be connected at
that moment.

## Lifetime: what keeps a REQ open

```text
pub struct RelayRequests;
impl RelayRequests {
    fn requests(&self) -> Live<Arc<[RelayRequest]>>
}
```

Dropping every clone of a `RelayRequests`'s `requests()` `Live` value, and the `RelayRequests` value
itself, is what actually ends the subscription: it aborts the background refilter task (if any),
drops every currently held `fava_relay::Req` (sending `CLOSE` for each one still connected), and
closes the `requests()` `Live` value so an outstanding `changes()` waiter on it ends.

`requests()` retains the whole subscription (`fava_live`'s registration retention) for as long as
that particular `Live` handle, or any clone of it, is kept: the background task and every current
REQ stay alive until every such clone is dropped, even after the `RelayRequests` value itself is.
Symmetrically, a clone of one `RelayRequest`'s own `progress` retains only that one REQ
(`Arc<Req>`), independently of the subscription's own bookkeeping: if a refresh later replaces
that relay's REQ (a refilter, or the relay dropping out of `work_relays()`), a caller who kept the
replaced `RelayRequest`'s `progress` clone keeps that specific REQ open on the relay until that
clone, too, is dropped.

## Using it

```rust
use std::sync::Arc;
use fava_live::Value;
use fava_routing::FavaRouting;
use fava_scope::{ResolvedScope, Scope, Sources};
use fava_subscriptions::FavaSubscriptions;
use nostr::prelude::Filter;
use nostr::prelude::Kind;

// A local-only scope never calls the relay factory.
let subscriptions = FavaSubscriptions::new(
    FavaRouting::new(),
    Arc::new(|_, _| unreachable!("local-only scope must not create a relay")),
);
let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let local = ResolvedScope::from(Scope {
    sources: Sources { use_relays: Some(false), ..Default::default() },
    ..Default::default()
});
let demand = subscriptions.subscribe(filters.live(), local);
assert!(demand.requests().snapshot().is_empty());
```

Retaining a `requests()` live value keeps its demand handle alive; retaining a demand's progress
keeps that particular relay REQ alive.

Refiltering replaces a relay's REQ only when the filters it was asked actually change, and empty
filters release demand entirely:

```rust
# #[tokio::main]
# async fn main() {
use std::sync::Arc;
use fava_live::Value;
use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
use fava_routing::FavaRouting;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::FavaSubscriptions;
use nostr::prelude::{Filter, Kind, RelayUrl};

struct Offline;
impl Transport for Offline {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("offline")) })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Ok(None) })
    }
}

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let owner = FavaSubscriptions::new(
    FavaRouting::new(),
    Arc::new(|url, _| Relay::new(url.clone(), Arc::new(Offline), Arc::new(|_| {}))),
);
let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let scope = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some([relay.clone()].into())),
        ..Default::default()
    },
    ..Default::default()
});

let subscription = owner.subscribe(filters.live(), scope);
let demands = subscription.requests();
assert_eq!(demands.snapshot()[0].relay, relay);
let mut changes = demands.changes();

filters.set(vec![Filter::new().kind(Kind::Metadata)]).unwrap();
changes.changed().await.unwrap();
assert_eq!(demands.snapshot()[0].filters.as_ref(), &[Filter::new().kind(Kind::Metadata)]);

filters.set(vec![]).unwrap(); // no filters: every REQ is released
changes.changed().await.unwrap();
assert!(demands.snapshot().is_empty());
# }
```
