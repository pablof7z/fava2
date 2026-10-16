# fava-router-fallback

`Fallback` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract) that
covers whoever earlier routers in the same pass left uncovered. It is not a special role the engine
knows about — it is an ordinary router written entirely against `fava-routing`'s public `Router`
boundary, using `earlier`'s `covers` the same way any other router could. Install it **last** in
the app's router list; its only behavior depends on what the routers before it already picked in
that same pass.

## What it picks

Reading `FallbackWork::routes`'s own two cases (`fava-router-fallback`'s only `RouterWork`
implementation, not part of its public API) plainly:

- A **read filter naming `authors`**: `Fallback` picks its relays only for the authors not already
  in `covered` (every pubkey any earlier destination's `covers` named), sending each of its relays
  that narrowed filter — unless the filter has a `limit`, in which case it sends the filter
  unnarrowed, same reasoning as `fava-router-outbox`'s own `limit` handling.
- A **read filter with no `authors`** (an authorless filter, e.g. a tag-only or kind-only search):
  `Fallback` includes it, exactly as given, only if no earlier destination's own `filters` already
  carries that *exact* filter — not merely one covering an overlapping set of pubkeys. `fava-router-
  outbox`'s own `#p`-tagged picks, for instance, narrow the filter before sending it, so they don't
  suppress `Fallback` here even though they picked relays for the same pubkeys (see that crate's
  README). It covers nobody specific for an authorless filter (`covers` stays empty) — there is no
  author set to subtract from.
- A **publication**: `Fallback` picks its relays for the author and every `p`-tagged recipient not
  already in `covered`, with no filters (publications are not filtered reads).

A composed example makes both rules concrete — `Stub` below stands in for whatever earlier router
produced the `earlier` destinations `Fallback` reacts to:

```rust
use std::collections::BTreeSet;

use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use nostr::prelude::{Filter, Keys, Kind, RelayUrl};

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

let alice = Keys::generate();
let bob = Keys::generate();
let already: RelayUrl = "wss://already.example".parse().unwrap();
let fallback_relay: RelayUrl = "wss://fallback.example".parse().unwrap();

// Covers subtraction: an earlier destination already covers alice. Fallback narrows the filter
// it sends to bob alone -- not the whole {alice, bob} author set the request named.
let filter = Filter::new().kind(Kind::TextNote).authors([alice.public_key(), bob.public_key()]);
let routing = Routing::new();
routing.install(
    Routers::new()
        .with(Stub(RouterObservation {
            destinations: vec![Destination {
                relay: already.clone(),
                filters: vec![filter.clone()],
                covers: BTreeSet::from([alice.public_key()]),
            }],
            finished: true,
        }))
        .with(fava_router_fallback::Fallback::new([fallback_relay.clone()])),
);
let route = routing.route(RouteRequest::read([filter], []));
let state = route.snapshot();
let picked = state.destinations().iter().find(|d| d.relay() == &fallback_relay).unwrap();
assert_eq!(picked.filters()[0].authors, Some(BTreeSet::from([bob.public_key()])));

// Authorless suppression, case 1: an earlier destination already carries this exact filter --
// Fallback adds nothing for it.
let authorless = Filter::new().kind(Kind::TextNote);
let routing = Routing::new();
routing.install(
    Routers::new()
        .with(Stub(RouterObservation {
            destinations: vec![Destination { relay: already.clone(), filters: vec![authorless.clone()], covers: BTreeSet::new() }],
            finished: true,
        }))
        .with(fava_router_fallback::Fallback::new([fallback_relay.clone()])),
);
let route = routing.route(RouteRequest::read([authorless.clone()], []));
assert!(route.snapshot().destinations().iter().all(|d| d.relay() != &fallback_relay));

// Case 2: an earlier destination carries a different (narrowed) filter for the same relay -- not
// an exact match, so Fallback still sends the whole authorless filter, unnarrowed.
let narrowed = authorless.clone().limit(10);
let routing = Routing::new();
routing.install(
    Routers::new()
        .with(Stub(RouterObservation {
            destinations: vec![Destination { relay: already.clone(), filters: vec![narrowed], covers: BTreeSet::new() }],
            finished: true,
        }))
        .with(fava_router_fallback::Fallback::new([fallback_relay.clone()])),
);
let route = routing.route(RouteRequest::read([authorless.clone()], []));
let state = route.snapshot();
let picked = state.destinations().iter().find(|d| d.relay() == &fallback_relay).unwrap();
assert_eq!(picked.filters(), &[authorless]);
```

The same uncovered-only subtraction applies to a publication's author and `p`-tagged recipients —
`covered` is read the same way regardless of request kind — but a publication destination carries
no `filters` to inspect independently, so it isn't shown as a separate assertion here; the rule is
one `FallbackWork::routes` match arm away from the read case above, not a different mechanism.

`Fallback` always reports `finished: true` — it answers once from the `earlier` it is handed and
the fixed relay set it was built with; it has nothing further to learn, so it starts no lookups,
makes no connections, and never wakes the route on its own. Because `RouterWork::changes()` is not
overridden, it defaults to `None`: a later pass (triggered by some other router's own wake) will
still include `Fallback` and reflect whatever is newly covered by then — "a relay added once stays
until the route is dropped" (routes only grow) holds for `Fallback`'s own picks exactly as it does
for every other router.

## Scope

`Fallback` carries no cache, no configuration beyond its relay set, and no error type: every answer
it gives is a synchronous function of its fixed relays and the `earlier` destinations it's handed,
so there is nothing in it that can fail. It has no built-in understanding of NIP-65, indexers, or
any other discovery mechanism — pair it with a discovery router like `fava-router-outbox`, listed
before it, if the app wants destinations found before `Fallback` has to cover the gap.

## API

```text
impl Fallback {
    fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self
}
impl Router for Fallback { .. } // see fava-routing's README for the trait itself; no shutdown override
```

`fava-router-fallback` re-exports nothing; an external crate names `Routers`/`Router`/`RouteRequest`
from `fava-routing` on its own to install and route against it. See
[routing](../../docs/specs/routing.md) for the built-in router table `Fallback`'s row belongs to,
including the worked example of it running alongside `Outbox`.
