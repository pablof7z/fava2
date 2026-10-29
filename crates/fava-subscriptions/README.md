# fava-subscriptions

Owns routing and relay demand for a live filter set. It watches filters and route changes, acquires
the required relay REQs, moves them to new filters when the wanted filters change, and releases them when the last demand
handle drops, deciding which relay gets asked for a filter and with what.

## State and ownership

- `FavaSubscriptions::new(routing, relay_for)` takes a relay factory that supplies the
  `fava_relay::Relay` for one `(relay, account)` pair.

## `RelayRequest`

```text
#[derive(Clone)]
pub struct RelayRequest {
    pub relay: Relay,
    pub filters: Arc<[Filter]>,
    pub progress: Live<ReqProgress>,
}
```

One `RelayRequest` per relay this subscription currently asks something of: `relay`, the
`fava_relay::Relay` connection the REQ was opened on (its `url()`, `connected()` and
`connect_error()` are that exact connection's status, since a pool keys connections by URL and
account; `Pending` progress with `connected()` false is a REQ waiting for the relay to come online);
the filters actually sent
there (which can be narrower than the subscription's own filters — see Routing below) and that
relay's own REQ progress (`fava_relay::ReqProgress`; see `fava-relay`'s README for `ReqState` and
what EOSE means there). `progress.oldest_created_at` is the oldest `created_at` among the events
that relay sent on this REQ, which `fava-feed` pages from.

## `eose()`

```text
pub enum Eose { Waiting, Received, Closed { relay: RelayUrl, message: String } }
impl RelayRequests {
    fn eose(&self) -> Live<Eose>
    fn close(&self)
}
```

Whether the subscription's relays have caught up, folded live from `requests()` and each
request's `progress`. `Closed` names the first relay, in URL order, whose request reads
`ReqState::Closed`, and wins over the rest. `Received` needs at least one request and every
request's EOSE. Anything else is `Waiting`, including holding no request at all: a scope with no
relay work, or routers that chose no relay yet. A reconnect resets a relay's progress, so
`Received` and `Closed` can go back to `Waiting`. The per-relay detail stays in `requests()`.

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

Changing the scope means calling `subscribe` again to start a new subscription. A relay-level failure surfaces inside one `RelayRequest`'s own `progress`, as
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

## Recent relay checks: `subscribe_with_options`

```text
pub struct SubscribeOptions { pub accepted_staleness: Option<Duration> }
impl FavaSubscriptions {
    fn subscribe_with_options(&self, filters: Live<Vec<Filter>>, scope: ResolvedScope, options: SubscribeOptions) -> RelayRequests
    fn with_recent_check_capacity(self, capacity: NonZeroUsize) -> Self // default 100,000 keys
}
```

`FavaSubscriptions` remembers, in memory and for every subscription it opens, when each relay
last finished showing a replaceable address, keyed `relay:kind:author` (replaceable kinds) or
`relay:kind:author:d` (addressable kinds with `#d`). A check is recorded when a subscription
drops or moves a relay's REQ that had EOSE, whether or not it accepts staleness. A filter
yields keys only when it names `kinds` and `authors` and has no `ids`, `limit`, `since`, `until`
or tag other than `#d`.

With `accepted_staleness: Some(d)`, each relay's filters lose the authors whose every key was
checked there within `d` (an author the subscription already holds on that relay stays). A filter
with a kind that yields no key is sent whole; a filter is never split. A relay left with no filter
gets no REQ, and a subscription with nothing left to ask anywhere reads `Eose::Received`.
Narrowing runs when demand is recomputed; nothing polls. Checks are evicted least recently used
first and lost on restart. A relay that caps the authors it answers and then sends EOSE still
records all of them; fava-relay will split such REQs later.

## Routing: what gets sent where

Demand is computed fresh on every refresh, from the current filters, the scope and the current
route state:

- With relay work enabled and the current filters non-empty, every relay in `scope.work_relays()`
  (the scope's exclusive set if one is set, otherwise its explicit `on_relays`) is asked the
  **full, unnarrowed** current filter set; otherwise demand is empty.
- If the scope uses routers, every destination the current route currently reports is also asked,
  with the narrower filters that destination's router gave it, deduplicated against whatever that
  relay was already asked under the explicit set.

This crate only states the wanted filters per relay. A relay not yet held gets a `fava_relay::Req`; a
held relay's `Req` gets `Req::set_filters` with the new filters (`fava-relay` decides what that means
on the wire, including doing nothing for equal filters); a relay no longer wanted has its `Req`
dropped. A held relay's `RelayRequest.progress` is the same live value across a filter change.

## Lifetime: what keeps a REQ open

```text
pub struct RelayRequests;
impl RelayRequests {
    fn requests(&self) -> Live<Arc<[RelayRequest]>>
    fn eose(&self) -> Live<Eose>
}
```

`eose()` retains the demand the same way `requests()` does. Dropping every clone of a
`RelayRequests`'s `requests()` and `eose()` `Live` values, and the `RelayRequests` value
itself, is what actually ends the subscription: it aborts the background refilter task (if any),
drops every currently held `fava_relay::Req`, and closes the `requests()` `Live` value so an
outstanding `changes()` waiter on it ends.

`close()` ends the demand at once while an app still holds `requests()`, `eose()` or a
`RelayRequest`: every `Req` is dropped (its relay is told to close the REQ), the refilter task
ends and a refilter already running opens nothing, `requests()` publishes an empty set and closes,
and `eose()` reads `Waiting` and closes. It is idempotent.

A `RelayRequest`'s `progress` does not retain its `Req`; this crate is the only owner. Once a
refresh drops that relay's REQ, or `close()` or the last drop releases it, `progress` reads closed
with its last value. A refilter does not drop the REQ; its filters move and its `progress` keeps
reporting.

## Using it

```rust
use std::sync::Arc;
use fava_live::Value;
use fava_routing::FavaRouting;
use fava_scope::{ResolvedScope, Scope};
use fava_subscriptions::FavaSubscriptions;
use fava_primitives::{Filter, Kind};

// A local-only scope never calls the relay factory.
let subscriptions = FavaSubscriptions::new(
    FavaRouting::new(),
    Arc::new(|_, _| unreachable!("local-only scope must not create a relay")),
);
let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
let local = ResolvedScope::from(Scope::new().with_use_relays(false));
let demand = subscriptions.subscribe(filters.live(), local);
assert!(demand.requests().snapshot().is_empty());
```

```rust
# #[tokio::main]
# async fn main() {
use std::sync::Arc;
use fava_live::Value;
use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
use fava_routing::FavaRouting;
use fava_scope::{ResolvedScope, Scope};
use fava_subscriptions::FavaSubscriptions;
use fava_primitives::{Filter, Kind, RelayUrl};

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
    Arc::new(|url, _| Relay::new(url.clone(), Arc::new(Offline), fava_event_model::EventInput { record: Arc::new(|_| {}), settled: Arc::new(|task| task()) })),
);
let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
let scope = ResolvedScope::from(Scope::new().with_exclusive_relays([relay.clone()]));

let subscription = owner.subscribe(filters.live(), scope);
let demands = subscription.requests();
assert_eq!(demands.snapshot()[0].relay.url(), &relay);
let mut changes = demands.changes();

filters.set(vec![Filter::new().kind(Kind::METADATA)]).unwrap();
changes.changed().await.unwrap();
assert_eq!(demands.snapshot()[0].filters.as_ref(), &[Filter::new().kind(Kind::METADATA)]);

filters.set(vec![]).unwrap(); // no filters: every REQ is released
changes.changed().await.unwrap();
assert!(demands.snapshot().is_empty());
# }
```
