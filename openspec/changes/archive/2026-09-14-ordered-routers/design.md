## Context

See proposal.md for why. Master is `ad2edd6`. Today:

- `fava-routing` defines `Router::request(&RoutePortion) -> Live<RouterOutput>` (`crates/fava-routing/src/lib.rs:212-221`). The engine splits each request with `RouteRequest::portions`, reads each router's `RouterOutput { candidates, check: InitialCheck }`, caps reads at `MAX_SELECTED_RELAYS_PER_READ_PORTION = 2`, and adds fallback candidates only when every ordinary check `Succeeded` (`Registration::refresh`).
- Apps install routers after construction: `Fava::with_routing` / `Fava::install_routers` (`crates/fava/src/lib.rs:91-107`), with `Routers::new().with(..).fallback(..)`.
- `Outbox` and `RelayHints` take `&Subscriptions`, keep `execution_clone()` and run lookups through `Subscriptions::support`, each with a private 183-line `support.rs` runtime. Nothing outside the router crates and their tests uses `support`, `SupportingSubscription`, `SupportingState`, `SupportError` or `execution_clone` (`git grep` on master).
- Consumers already read only relays and filters: routed reads use `SelectedDestination::filters` (`crates/fava-subscriptions/src/lib.rs:1183-1196`); publications store only relay URLs (`crates/fava-publications/src/lib.rs:1877-1885`).
- Creating a subscription evaluates the local cache before returning (`crates/fava-subscriptions/src/lib.rs:2095-2118`).
- `Fava` implements `Drop` by running `shutdown` (`crates/fava/src/lib.rs:31-35`).

## Goals / Non-Goals

**Goals:** one routing engine with no policy of its own; routers as ordinary fava users; the Outbox behaviour in the spec; a smaller public surface in `fava-routing` and `fava-subscriptions`.

**Non-Goals:** changing how subscriptions deliver individual changes; relay ranking; age-based relay-list refresh; relay grouping, active coverage or sharing rules in `fava-relays`.

## Decisions

### 1. Router contract

Proposed API, replacing `Router::request`, `RouterOutput`, `InitialCheck`, `RoutePortion` and `PublicationRole`:

```rust
// fava-routing
pub trait Router: Send + Sync + 'static {
    /// Start work for one whole request. Dropping the result stops it.
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(async {})
    }
}

pub trait RouterWork: Send + Sync {
    /// Picks given what earlier routers picked in this pass. Memory only.
    fn routes(&self, earlier: &[Destination]) -> Vec<Destination>;
    /// Fires when `routes` may answer differently. `None`: never changes.
    fn changes(&self) -> Option<Changes> { None } // existing fava_live::Changes
}

pub struct Destination {
    pub relay: RelayUrl,
    pub filters: Vec<Filter>,          // reads: the filters to send there
    pub covers: BTreeSet<PublicKey>,   // empty: covers no one specific, included anyway
}
```

`RouteRequest` keeps its `Read` and `Publication` cases; `Publication` carries the event's author, kind, tags and content, and drops the separate recipients set.

*Alternative rejected:* keeping per-portion requests. It is what prevents cross-author selection.

### 2. Engine: ordered pass, add only

```rust
// inside Routing, per route; on open and on any RouterWork::changes
let mut earlier = Vec::new();
for work in &route.works {
    earlier.extend(work.routes(&earlier));
}
route.selected.add(earlier); // (relay, filter) pairs for reads, relays for publications
```

The first pass runs inside `Routing::route`. Passes run outside the engine's lock; the new `RouteState` is published after. Consumers keep reading `RouteState::destinations()` (`SelectedDestination { relay, filters }`); `covers` stays in the engine. The engine does not combine filters — `fava-relays` already joins compatible author filters and attaches covered filters to running REQs.

*Alternatives rejected:* keeping the fallback role and success gate (a special case the ordered list makes unnecessary); an engine relay cap (router policy).

### 3. Construction: routers get `&Fava` from a closure

```rust
let indexer: RelayUrl = "wss://purplepag.es".parse()?;
let fallback: RelayUrl = "wss://nos.lol".parse()?;
let fava = Fava::new(accounts, events, publications).routers(|fava| {
    Routers::new()
        .with(RelayHints::new(fava, []))
        .with(Outbox::new(fava, [indexer]))
        .with(Fallback::new([fallback]))
});
```

`Fava::routers(self, build: impl FnOnce(&Self) -> Routers) -> Self` calls `build` once with the otherwise complete `Fava`, installs the list and returns `self`. Router crates depend on `fava` (no cycle: `fava` never imports a router crate). A router keeps the owner handles it uses, e.g. a clone of `fava.subscriptions()`.

*Alternatives rejected:* a limited lookup trait handed to routers (a second, incomplete query API); a two-step `install_routers` after construction (the app wires owners by hand); a per-router setup trait (extra trait for what a closure does).

### 4. Breaking the ownership loop

A router holding a `Subscriptions` clone forms a loop: `Subscriptions` → `Routing` → router → `Subscriptions`. `Routing::shutdown` drops its routers, and `Fava`'s `Drop` already runs `shutdown`, so dropping `Fava` breaks the loop.

*Alternative rejected:* non-owning handles such as `execution_clone` — an API that exists only for routers.

### 5. Remove router-only subscription APIs

With routers calling `fava.subscribe`, `Subscriptions::support`, `SupportingSubscription`, `SupportingState`, `SupportError`, `execution_clone` and both router `support.rs` runtimes have no users and are deleted. `support` also rejected routed sources; that becomes a router rule — a router's own queries name their relays or none — covered by tests rather than a guard.

### 6. Coverage is declared, not inferred

Fallback reads `covers` from `earlier` instead of comparing filters. That is uniform for reads and publications and lets `AppRelays` and `RelayHints` say "include, but I cover no one". Fallback also picks its relays for an authorless read filter that no earlier destination carries.

### 7. Outbox internals

- One cache-only subscription for all kind 10002 (`Query::from([Filter::new().kind(Kind::RelayList)], [])`), taken in `Outbox::new`. On each signal Outbox rereads the snapshot and replaces LRU entries whose list is newer than the one held. An LRU miss reads the same snapshot.
- LRU of 1000 parsed entries `PublicKey -> { read, write }`.
- In `open`, pubkeys with no cached list get one combined indexer subscription naming the indexers; its results arrive through the cache subscription, and Outbox fires `changes` on the works that asked.
- Selection: repeatedly take the relay serving the most request authors still short of two relays, with a fixed tie-break; keep earlier picks for a live request and only add.

### 8. Fava's own unit tests that use routers move to integration tests

`crates/fava/src/lib.rs:310-311` unit tests import `Outbox` and `Fallback`. Once router crates depend on `fava`, a `cfg(test)` build of `fava` and the `fava` linked by a router are different crates, so those tests cannot compile in place. They move to `crates/fava/tests/`, which link the single library.

## Risks / Trade-offs

- [Reads fan out to fallback relays at cold start for every author without a cached list, and those REQs stay for the query's life] → accepted; the route only grows. Fallback relays are few and `fava-relays` groups authors per relay.
- [A third-party router can pick many relays] → no engine cap by design; built-in routers bound themselves.
- [A router could build a routed query for its own lookup and recurse] → router rule plus tests for the built-in routers.
- [Outbox rereads the whole kind-10002 snapshot on each signal] → in-memory, events shared with the store; revisit only if profiling shows a cost.
- [Relay lists are only as fresh as the last time any subscription fetched them] → accepted for now; age refresh would be Outbox-internal.

## Migration Plan

Land as one change per crate group, each keeping the workspace green: contract and engine with rewritten `fava-routing` tests; the four routers and removal of the router-only subscription APIs; `Fava::routers` with the moved tests; examples and docs. No stored data changes: publication destinations already store only relay URLs. Rollback is reverting the change.
