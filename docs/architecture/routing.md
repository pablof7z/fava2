# Routing

`fava-routing` owns one live routing engine. It does not know which routers the
application installed and does not import Subscriptions, Publications, or any
router crate.

```text
App installs routers once
          |
          v
       Routing  <---- Publications: route this event
          ^      <---- Subscriptions: route these filters
          |
   Router::request(portion) -> Live<RouterOutput>
          |
          +---- static app/fallback policy
          +---- Outbox/RelayHints fixed-source lookups through Subscriptions
```

## Contract

```rust
pub trait Router: Send + Sync + 'static {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput>;
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

pub struct RouterOutput {
    pub candidates: BTreeSet<RelayUrl>,
    pub check: InitialCheck, // Checking | Succeeded | Failed
}
```

A router owns its discovery work and the value it publishes. It may perform I/O;
purity is an internal implementation choice, not a trait constraint. Outbox and
RelayHints use weak access to Subscriptions and fixed indexer/hint relays. Their
support queries are never routed, so discovery cannot recurse.

The engine treats router values as levels, not commands. A router updates its own
value; that wakes the engine; the engine rereads the complete value and publishes
a complete `RouteState`. No owner calls another owner while holding its lock.

## Portions, fallback, and streaming

Unlimited multi-author read filters are split by author. Thus
`kinds:[0], authors:[alice,bob]` has independent Alice and Bob portions. Limited
filters remain indivisible. Publications have an author portion and one portion
per recipient.

Ordinary and fallback roles are assigned when routers are installed:

```rust
Routers::new()
    .with(outbox)
    .with(hints)
    .fallback(Fallback::new(relays))
```

For each portion:

```text
ordinary candidate arrives             -> select it now
all ordinary checks Succeeded, no hit   -> fallback may start
any ordinary check still Checking       -> fallback waits
ordinary check Failed, no hit           -> fallback waits
fallback already selected, ordinary hit -> keep fallback; add ordinary
```

Candidates accumulate for the lifetime of the route. Selection is bounded to two
ordinary and two fallback relays per read portion. Alice can progress while Bob
is still unresolved; later Bob routes add exact Bob filter fragments without
rewriting Alice's already acquired or sent work.

`SelectedDestination` exposes only a relay and its applicable filters. Router
identity, order, reason, and supporting-query attribution are not consumer state.

## Ownership and cleanup

`Routing::route(RouteRequest)` returns a retained `Route`. Routing owns route
composition and router-request lifetime. Dropping the final Route releases every
router request and its support subscriptions. `Routing::shutdown()` stops
admission, closes routes, asks routers to shut down, and waits for their actual
tasks/resources to be destroyed.

Subscriptions owns the one query evaluator, query-result cache projection,
relay-level REQ aggregation, and read handles. Router support uses that evaluator
through an accepted-only fixed-source entry point: pending Publications are not
discovery facts, and static or dynamically produced routed sources are rejected
before I/O.

The startup order breaks the potential object cycle:

```text
1. construct Routing (unconfigured)
2. construct Subscriptions with that Routing
3. construct routers with weak Subscriptions access
4. install Routers into Routing once
5. waiting Routes activate
```

`Fava::install_routers` provides step 4 after callers construct routers with
`fava.subscriptions()`. Static-only configurations may use `Fava::with_routing`.

## Explicit selection

`EventSource::From`/`OnlyFrom` and explicit publication destinations bypass
routing. An explicit empty publication destination set is rejected at the Fava
boundary.

## Crate ownership

| Crate | Owns |
|---|---|
| `fava-routing` | Router contract, installed router set, live composition, fallback gates, Route lifetime |
| `fava-router-*` | Policy and any discovery subscriptions needed to produce candidates |
| `fava-subscriptions` | Query evaluator, accepted/cache projection, relay REQ aggregation and read demand |
| `fava-publications` | Durable publication destinations and per-relay sends |
| `fava-relays` | Connections, grouped REQs, EVENT attempts, AUTH, documents and wire outcomes |

This supersedes the former pure-router, Subscriptions-owned route executor.
