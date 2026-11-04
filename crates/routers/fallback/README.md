# fava-router-fallback

`FallbackRouter` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract) that
covers whoever earlier routers in the same pass left uncovered. Install it **last** in the app's
router list.

## What it picks

- A **read filter naming `authors`**: `FallbackRouter` picks its relays only for the authors not already
  in `covered` (every pubkey any earlier destination's `covers` named), sending each of its relays
  that narrowed filter — unless the filter has a `limit`, in which case it sends the filter
  unnarrowed, same reasoning as `fava-router-outbox`'s own `limit` handling.
- A **read filter with no `authors`** (an authorless filter, e.g. a tag-only or kind-only search):
  `FallbackRouter` includes it, exactly as given, only if no earlier destination's own `filters` already
  carries that *exact* filter. Its `covers` stays empty.
- A **publication**: `FallbackRouter` picks its relays for the author and every `p`-tagged recipient not
  already in `covered`, with no filters.

A composed example makes both rules concrete — `Stub` below stands in for whatever earlier router
produced the `earlier` destinations `FallbackRouter` reacts to:

```rust
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
use std::collections::BTreeSet;

use fava_router_fallback::FallbackRouter;
use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, FavaRouting,
};
use fava_test_support::TestAccount;
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};

struct Stub(RouterObservation);
impl Router for Stub {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(StubWork(self.0.clone()))
    }
}
struct StubWork(RouterObservation);
impl RouterWork for StubWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        self.0.clone()
    }
}

let alice = TestAccount::new("alice").public_key();
let bob = TestAccount::new("bob").public_key();
let already: RelayUrl = "wss://already.example".parse().unwrap();
let fallback_relay: RelayUrl = "wss://fallback.example".parse().unwrap();
let fallback = FallbackRouter::new();
fallback.add(fallback_relay.clone());

// Covers subtraction: an earlier destination already covers alice. FallbackRouter narrows the filter
// it sends to bob alone -- not the whole {alice, bob} author set the request named.
let filter = FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors([alice, bob]);
let routing = FavaRouting::new();
routing.install(
    Routers::new()
        .with(Stub(RouterObservation {
            destinations: vec![Destination {
                relay: already.clone(),
                filters: vec![filter.clone()],
                covers: BTreeSet::from([alice]),
            }],
            finished: true,
        }))
        .with(fallback.clone()),
);
let route = routing.route(RouteRequest::read([filter]));
let state = route.snapshot();
let picked = state.destinations().iter().find(|d| d.relay() == &fallback_relay).unwrap();
assert_eq!(picked.filters()[0].authors, Some(BTreeSet::from([bob])));

// Authorless suppression, case 1: an earlier destination already carries this exact filter --
// FallbackRouter adds nothing for it.
let authorless = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
let routing = FavaRouting::new();
routing.install(
    Routers::new()
        .with(Stub(RouterObservation {
            destinations: vec![Destination { relay: already.clone(), filters: vec![authorless.clone()], covers: BTreeSet::new() }],
            finished: true,
        }))
        .with(fallback.clone()),
);
let route = routing.route(RouteRequest::read([authorless.clone()]));
assert!(route.snapshot().destinations().iter().all(|d| d.relay() != &fallback_relay));

// Case 2: an earlier destination carries a different (narrowed) filter for the same relay -- not
// an exact match, so FallbackRouter still sends the whole authorless filter, unnarrowed.
let narrowed = authorless.clone().limit(10);
let routing = FavaRouting::new();
routing.install(
    Routers::new()
        .with(Stub(RouterObservation {
            destinations: vec![Destination { relay: already.clone(), filters: vec![narrowed], covers: BTreeSet::new() }],
            finished: true,
        }))
        .with(fallback.clone()),
);
let route = routing.route(RouteRequest::read([authorless.clone()]));
let state = route.snapshot();
let picked = state.destinations().iter().find(|d| d.relay() == &fallback_relay).unwrap();
assert_eq!(picked.filters(), &[authorless]);
# }
```

`FallbackRouter` starts with no relays and picks nothing until the app gives it some:

```text
let fallback = FallbackRouter::new();
routing.install(Routers::new().with(outbox.clone()).with(fallback.clone()));
fallback.add(relay);        // open routes gain it on their next pass
fallback.relays()           // Live<BTreeSet<RelayUrl>>
fallback.remove(&relay);    // later routes lack it; open routes keep it
fallback.set([a, b]);       // replaces the list
```

`FallbackRouter` is cloneable and clones share one relay set, so the app keeps a clone after installing
it, or asks `fava.router::<FallbackRouter>()` for one. `add` and `set` wake every open route
(`RouterWork::changes`), which then includes the new relays for what is still uncovered. A route
only grows, so `remove` (and the relays `set` drops) affects only routes opened afterwards.
`FallbackRouter` always reports `finished: true`:
it answers from the `earlier` it is handed and the relays it holds, starts no lookups and makes no
connections.

## Scope

`FallbackRouter` has no built-in understanding of NIP-65, indexers, or
any other discovery mechanism — pair it with a discovery router like `fava-router-outbox`, listed
before it, if the app wants destinations found before `FallbackRouter` has to cover the gap.

## API

```text
impl FallbackRouter {
    fn new() -> Self                          // no relays
    fn add(&self, relay: RelayUrl)            // open routes gain it
    fn remove(&self, relay: &RelayUrl)        // only later routes lack it
    fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) // open routes gain the new ones
    fn relays(&self) -> Live<BTreeSet<RelayUrl>>
}
impl Clone for FallbackRouter { .. }                // clones share the relay set
impl Router for FallbackRouter { .. } // see fava-routing's README for the trait itself
```

`fava-router-fallback` re-exports nothing; an external crate names `Routers`/`Router`/`RouteRequest`
from `fava-routing` on its own to install and route against it. See
[fava-routing](../../docs/specs/routing.md) for the built-in router table `FallbackRouter`'s row belongs to,
including the worked example of it running alongside `OutboxRouter`.
