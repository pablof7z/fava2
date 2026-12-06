# fava-subscriptions

Owns routing and relay demand for a live filter set. It watches filters and route changes, acquires
the required relay REQs, moves them to new filters when the wanted filters change, and releases them when the last demand
handle drops, deciding which relay gets asked for a filter and with what.

## State and ownership

- `FavaSubscriptions::builder(relay_for, settled)` takes a relay factory that supplies the
  `fava_relay::Relay` for one relay URL and acting account, and the `settled` input of the event worker
  (`fava_event_model::EventInput::settled`), which orders a subscription's `on_skipped` after the
  worker's own work. `FavaSubscriptions` does not retain `FavaRouting`; every hook of a subscription
  is called through the same worker, so they arrive in one order and never under a lock of this crate.

## `RelayRequest`

```text
#[derive(Clone)]
pub struct RelayRequest {
    pub relay: Relay,
    pub filters: Arc<[FilterSnapshot]>,
    pub progress: Live<ReqProgress>,
}
```

One `RelayRequest` per relay this subscription currently asks something of: `relay`, the
`fava_relay::Relay` connection the REQ was opened on (its `url()`, `connection()` and
`connect_error()` are that connection's status; `Pending` progress with `connection()` not
`Connected` is a REQ waiting for the relay to come online); the filters this subscription
asked of that relay (which can be narrower than the subscription's own filters — see Routing
below; the relay may serve them from REQs it already had open, so they are not necessarily the
filters written on the wire) and that
relay's own REQ progress (`fava_relay::ReqProgress`; see `fava-relay`'s README for `ReqState` and
what EOSE means there).

## Hearing the relays: `Hooks`

```text
pub struct Hooks {
    on_event_seen: Option<Arc<dyn Fn(&RelayRequests, &Arc<Event>, &RelayUrl)>>,
    on_eose:       Option<Arc<dyn Fn(&RelayRequests, &RelayUrl)>>,
    on_closed:     Option<Arc<dyn Fn(&RelayRequests, &RelayUrl, &str)>>,
    on_skipped:    Option<Arc<dyn Fn(&RelayRequests, &RelayUrl)>>,
}
```

Each hook gets the subscription's handle and the relay's URL, which this crate adds to what
`fava-relay` reports; it keeps no record of what it heard.

- `on_event_seen`: an `EVENT` frame arrived on one of the subscription's requests and
  `fava-events` handled its event; the hook gets the verified event (repeats included, the held
  copy) and is not called for an invalid, deleted or expired event.
- `on_eose`: a relay's `EOSE` on one of its requests, after the events sent before it were handled.
  A request that joins one that already had its `EOSE` hears it at once and only the frames after.
- `on_closed`: a relay closed one of its requests, with its message.
- `on_skipped`: the relay was wanted but not asked, because recent checks cover everything wanted
  from it (see below).

`on_eose` and `on_closed` are per connection, not terminal: after a reconnect the request is
rewritten and either can run again. `on_skipped` can repeat on every refresh, and a later refresh
can overturn it by asking the relay. A hook still queued when the subscription closes is not called;
the hooks hold the handle weakly, so they keep nothing alive.

## `subscribe(input, routing)` and `subscribe_unrouted(input)`

```text
impl FavaSubscriptions { // Clone
    fn builder(
        relay_for: Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>,
        settled: EventSettledCallback,
    ) -> FavaSubscriptionsBuilder
    fn subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests
    fn subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests
}
impl FavaSubscriptionsBuilder {
    fn recent_check_capacity(self, capacity: NonZeroUsize) -> Self // default 100,000 keys
    fn build(self) -> FavaSubscriptions
}
pub struct SubscribeInput {
    filters: Live<Vec<FilterSnapshot>>,
    scope: Scope,
    accepted_staleness: Option<Duration>,
    groupable: bool,   // SubscribeInput::new(filters, scope): true
    close_on_eose: bool, // SubscribeInput::new(filters, scope): false
    hooks: Hooks,
}
```

`subscribe(input, routing)` consults and retains `routing` only when `input.scope.uses_routers()`
is true; fixed-relay scopes never retain `FavaRouting` in their refilter task. `subscribe` and
`subscribe_unrouted` extract only the scope's relay settings and acting account
(`Option<PublicKey>`) before spawning, dropping any `Arc<dyn Signer>` immediately and forwarding
only `ReqOptions::with_account(account)` to `fava-relay`.
`subscribe_unrouted(input)` shares the exact same recent-check memory, hooks, `close_on_eose`, and
refiltering implementation with `routing: None` (used by routers via `RouterContext::subscribe`).

`groupable: false` gives each of the subscription's requests a relay `REQ` of its own, which no
other request joins.

`close_on_eose: true` ends each relay's request at that relay's `EOSE`, after the `on_eose` hook ran,
without waiting for any other relay; a `REQ` another subscription holds stays on the wire. The
subscription remembers the filters it holds and what it wanted from each finished relay (before
`accepted_staleness` narrows it). Other filters start over, so A, B, A asks for A twice. For the same
filters a route change asks a new relay, and one wanted for different filters than it finished, but
not a finished relay wanted for the same ones again (a relay the route dropped and brings back
included); a finished relay is neither asked nor told `on_skipped`. `requests()` lists the relays still being asked. `CLOSED` does not release it, and a
reconnect rewrites the unfinished requests only. With this option a relay whose sent filters change
gets a new request, opened before the old one is dropped.

Changing the scope means calling `subscribe` again to start a new subscription. A relay-level failure surfaces inside one `RelayRequest`'s own `progress`, as
`ReqState::Closed(message)` (see `fava-relay`'s README for `ReqState`).

On the calling thread, `subscribe`:

1. If the scope uses routers (`scope.uses_routers()`, i.e. relay work is enabled and no exclusive
   relay set is in play) and the current filters are non-empty, opens one fresh
   `fava_routing::Route` for this subscription alone via `FavaRouting::route`.
2. Computes the initial demand synchronously (see Routing below), on the calling thread; if the
   factory constructs a new `Relay` here with `Relay::builder(...).build()`, that call needs a
   Tokio runtime available already, since `RelayBuilder::build` always spawns its own connection task.
3. When `scope.uses_relays()` is true, spawns one background `tokio::task` that loops on whichever
   changes first, the live filters or the route's own live state, and recomputes demand each time;
   a route, once opened, is re-opened from inside this task whenever the filters change and the
   scope still uses routers.

## Recent relay checks: `accepted_staleness`

```text
impl FavaSubscriptionsBuilder {
    fn recent_check_capacity(self, capacity: NonZeroUsize) -> Self // default 100,000 keys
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
gets no REQ and hears `on_skipped`. Narrowing runs when demand is recomputed; nothing polls. Checks are evicted least recently used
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
    fn close(&self)
}
// RelayRequests: Clone
```

Dropping every clone of a `RelayRequests`'s `requests()` `Live` value, and the `RelayRequests`
value itself, is what actually ends the subscription: it aborts the background refilter task (if any),
drops every currently held `fava_relay::Req`, and closes the `requests()` `Live` value so an
outstanding `changes()` waiter on it ends.

`close()` ends the demand at once while an app still holds `requests()` or a `RelayRequest`: every
`Req` is dropped (its relay is told to close the REQ), the refilter task ends and a refilter
already running opens nothing, a hook still queued is not called, and `requests()` publishes an
empty set and closes. It is idempotent, and a hook may call it. A REQ that had EOSE still records
its recent check when `close()` runs inside `on_eose`.

A `RelayRequest`'s `progress` does not retain its `Req`; this crate is the only owner. Once a
refresh drops that relay's REQ, or `close()` or the last drop releases it, `progress` reads closed
with its last value. A refilter does not drop the REQ; its filters move and its `progress` keeps
reporting.

## Using it

```rust
use std::sync::Arc;
use fava_live::Value;
use fava_routing::FavaRouting;
use fava_scope::Scope;
use fava_subscriptions::{FavaSubscriptions, SubscribeInput};
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};

// A local-only scope never calls the relay factory.
let routing = FavaRouting::new();
let subscriptions = FavaSubscriptions::builder(
    Arc::new(|_, _| unreachable!("local-only scope must not create a relay")),
    Arc::new(|task| task()),
)
.build();
let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
let local = Scope::default().with_use_relays(false);
let demand = subscriptions.subscribe(SubscribeInput::new(filters.live(), local), &routing);
assert!(demand.requests().snapshot().is_empty());
```

```rust
# #[tokio::main]
# async fn main() {
use std::sync::Arc;
use fava_live::Value;
use fava_relay::Relay;
use fava_routing::FavaRouting;
use fava_scope::Scope;
use fava_subscriptions::{FavaSubscriptions, SubscribeInput};
use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
use fava_transport_mock::MockTransport;

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let routing = FavaRouting::new();
let owner = FavaSubscriptions::builder(
    Arc::new(|url, _| Relay::builder(url.clone(), Arc::new(MockTransport::new()), fava_event_model::EventInput { record: Arc::new(|_, _| {}), settled: Arc::new(|task| task()) }).build()),
    Arc::new(|task| task()),
)
.build();
let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
let scope = Scope::default().with_exclusive_relays([relay.clone()]);

let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
let demands = subscription.requests();
assert_eq!(demands.snapshot()[0].relay.url(), &relay);
let mut changes = demands.changes();

filters.set(vec![FilterSnapshot::new().kind(KIND_METADATA)]).unwrap();
changes.changed().await.unwrap();
assert_eq!(demands.snapshot()[0].filters.as_ref(), &[FilterSnapshot::new().kind(KIND_METADATA)]);

filters.set(vec![]).unwrap(); // no filters: every REQ is released
changes.changed().await.unwrap();
assert!(demands.snapshot().is_empty());
# }
```
