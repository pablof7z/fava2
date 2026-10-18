# fava-subscriptions

Owns routing and relay demand for an observation's live filters. It watches filters and route
changes, acquires the required relay REQs, replaces them when necessary, and releases them when
the last demand handle drops. Event matching, final selection and result membership belong to
[fava-observations](../fava-observations/README.md); this crate never reads an event body or
decides what a filter matched — it only decides which relay should be asked for it and with what.

## State and ownership

- `Subscriptions::new(routing, relay_for)` is a cheap `Clone` handle onto an assembly-provided
  `fava_routing::Routing` (shared across every subscription, not owned here) and an
  assembly-supplied relay factory, `Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send +
  Sync>`, used to get or create the `fava_relay::Relay` for one `(relay, account)` pair — pooling
  one `Relay` per pair, or creating a fresh one, is entirely that closure's own choice; this crate
  only calls it.
- `subscribe(filters, scope)` returns one `Subscription`, which privately owns: a map from each
  relay it currently asks something of to its currently acquired `fava_relay::Req` and the exact
  filters it was last given, the externally visible `Live<Arc<[Demand]>>` snapshot built from that
  map, and the background refilter task's handle, if one was spawned.
- `Subscription` itself is not `Clone`; what can be cloned and shared is the `Live` value
  `demands()` returns, via `fava_live`'s registration retention (see Lifetime below).

## `Demand`

```text
#[derive(Clone)]
pub struct Demand {
    pub relay: RelayUrl,
    pub filters: Arc<[Filter]>,
    pub progress: Live<ReqProgress>,
}
```

One `Demand` per relay this subscription currently asks something of: the filters actually sent
there (which can be narrower than the subscription's own filters — see Routing below) and that
relay's own REQ progress (`fava_relay::ReqProgress`; see `fava-relay`'s README for `ReqState` and
what EOSE means there). `Demand` carries no handle of its own beyond `progress` — but that
`progress` value is exactly what keeps its REQ open: retaining a `Demand` (or just cloning its
`progress`) keeps the underlying `Arc<Req>` alive through `fava_live`'s registration retention,
independently of the subscription's own bookkeeping (see Lifetime below).

## `subscribe(filters, scope)`

```text
impl Subscriptions { // Clone
    fn new(
        routing: Routing,
        relay_for: Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>,
    ) -> Self
    fn subscribe(&self, filters: Live<Vec<Filter>>, scope: ResolvedScope) -> Subscription
}
```

`filters` is a `fava_live::Live<Vec<Filter>>` — the same filters an `fava-observations`
`Observation` exposes — and `scope` is a fixed `fava_scope::ResolvedScope`, not itself live: a
scope change means calling `subscribe` again. `subscribe` never returns an error or a `Result`;
nothing about relay demand can fail this crate's own API — a relay-level failure only ever shows
up inside one `Demand`'s own `progress` (as `ReqState::Closed(message)`), which is `fava-relay`'s
concern, not a `Subscriptions`-level error.

On the calling thread, `subscribe`:

1. If the scope uses routers (`scope.uses_routers()`, i.e. relay work is enabled and no exclusive
   relay set is in play) and the current filters are non-empty, opens one fresh
   `fava_routing::Route` for this subscription alone via `Routing::route`. Opening a route can
   itself spawn a Tokio task if the installed routers are already live with their own change
   watchers (`fava-routing`'s own concern); when the scope does not use routers, or the current
   filters are empty, no route is opened at all.
2. Computes the initial demand synchronously (see Routing below) — this is the only place
   `relay_for` is called before a background task exists, so a relay the factory newly constructs
   with `Relay::new` needs a Tokio runtime available already (`Relay::new` always spawns its own
   connection task).
3. Spawns one background `tokio::task` **only if `scope.relays()` is true** — regardless of
   whether routers are in play — that loops on whichever changes first, the live filters or the
   route's own live state, and recomputes demand each time. A scope with relay work disabled
   entirely spawns no task and needs no Tokio runtime at all, even with live filters (see Using
   it); a route, once opened, is only re-opened from inside this task when the filters themselves
   change and the scope still uses routers.

## Routing: what gets sent where

Demand is computed fresh on every refresh from the current filters, the scope and the current
route state, not accumulated incrementally:

- If the scope has no relay work enabled (`!scope.relays()`) or the current filters are empty,
  demand is empty — no relay is asked for anything.
- Otherwise, every relay in `scope.work_relays()` (the scope's exclusive set if one is set,
  otherwise its explicit `on_relays`) is asked the **full, unnarrowed** current filter set.
- If the scope uses routers, every destination the current route currently reports is *also*
  asked — but only the narrower filters that destination's router gave it — unioned with whatever
  that relay was already asked under the explicit set (deduplicated, not replacing one with the
  other). Routing discoveries that arrive incrementally are reflected on the very next refresh,
  without waiting for the route to report `finished()`.

For each relay that ends up wanted, its current REQ is left completely alone — no CLOSE, no new
REQ, not even written to again — only when the new filter list is equal, element for element in
the same order, to what it was last given (`existing.filters.as_ref() == filters.as_slice()`:
ordered slice equality, not set equality). Because a relay's router-discovered filters are
appended after its `work_relays()` filters, the same relay wanting the same *set* of filters in a
different order — for instance when the order routing contributes destinations shifts between
refreshes — still counts as changed and acquires a fresh REQ, dropping the old one. A relay whose
wanted filters changed gets a brand-new REQ *before* its old one is released:
the replacement is acquired and installed into the subscription's own map first, and only then do
the old, displaced entries (and so their REQs) go out of scope — which is also the point an
unwanted relay's REQ is finally dropped. A dropped `fava_relay::Req`
sends `CLOSE` if the relay happens to be connected at that moment; it is `fava-relay`'s own
reconnect/connection-attempt behavior otherwise.

## Lifetime: what keeps a REQ open, and the one surprise

```text
pub struct Subscription; // not Clone
impl Subscription {
    fn demands(&self) -> Live<Arc<[Demand]>>
}
```

Dropping every clone of a `Subscription`'s `demands()` `Live` value, and the `Subscription` value
itself, is what actually ends the subscription: it aborts the background refilter task (if any),
drops every currently held `fava_relay::Req` (sending `CLOSE` for each one still connected), and
closes the `demands()` `Live` value so an outstanding `changes()` waiter on it ends rather than
hanging forever.

`demands()` retains the whole subscription owner (`fava_live`'s registration retention,
`retain_registration`) for as long as that particular `Live` handle (or any clone of it) is kept —
**dropping the `Subscription` value itself is not enough** if a caller is still holding a clone of
`demands()` taken from it; the background task and every current REQ stay alive until that clone
is also dropped. Symmetrically, a *clone of one `Demand`'s own `progress`* retains only that one
REQ (`Arc<Req>`), independently of the subscription's own bookkeeping: if a refresh later replaces
that relay's REQ in the subscription (a refilter, or the relay dropping out of `work_relays()`),
a caller who kept the superseded `Demand`'s `progress` clone from before the replacement keeps that
specific, now-orphaned REQ open on the relay until that clone, too, is dropped — `Subscriptions`
itself has already moved on and no longer tracks it.

## Using it

```rust
use std::sync::Arc;
use fava_live::Value;
use fava_routing::Routing;
use fava_scope::{ResolvedScope, Scope, Sources};
use fava_subscriptions::Subscriptions;
use nostr::prelude::Filter;
use nostr::prelude::Kind;

// A scope with relay work disabled never calls the relay factory at all, so
// this one panics if it's ever actually invoked, to prove that.
let subscriptions = Subscriptions::new(
    Routing::new(),
    Arc::new(|_, _| unreachable!("local-only scope must not create a relay")),
);
let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let local = ResolvedScope::from(Scope {
    sources: Sources { relays: Some(false), ..Default::default() },
    ..Default::default()
});
let demand = subscriptions.subscribe(filters.live(), local);
assert!(demand.demands().snapshot().is_empty());
```

Local-only demand creates neither a relay nor a background task. Relay-enabled demand uses Tokio.
Retaining a `demands()` live value keeps its demand handle alive; retaining a demand's progress
keeps that particular relay REQ alive.

Refiltering replaces a relay's REQ only when the filters it was asked actually change, and empty
filters release demand entirely:

```rust
# #[tokio::main]
# async fn main() {
use std::sync::Arc;
use fava_live::Value;
use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
use fava_routing::Routing;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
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
let owner = Subscriptions::new(
    Routing::new(),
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
let demands = subscription.demands();
assert_eq!(demands.snapshot()[0].relay, relay);
let mut changes = demands.changes();

filters.set(vec![Filter::new().kind(Kind::Metadata)]).unwrap();
changes.changed().await.unwrap();
assert_eq!(demands.snapshot()[0].filters.as_ref(), &[Filter::new().kind(Kind::Metadata)]);

filters.set(vec![]).unwrap(); // no filters: no relay is asked for anything
changes.changed().await.unwrap();
assert!(demands.snapshot().is_empty());
# }
```
