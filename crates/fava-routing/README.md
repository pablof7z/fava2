# fava-routing

`fava-routing` owns the shared routing engine for routed reads and implicit publications. The app lists its routers in order; for each request the engine runs them in that order, gives each the whole request and the destinations earlier routers picked, and adds every pick to the `Route`. It has no fallback role, relay cap or request splitting, and imports no router crate, Subscriptions or Publications.

```rust
use std::collections::BTreeSet;

use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use nostr::prelude::{Filter, RelayUrl};

struct AppRelay(RelayUrl);

impl Router for AppRelay {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(AppRelayWork {
            relay: self.0.clone(),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
        })
    }
}

struct AppRelayWork {
    relay: RelayUrl,
    filters: Vec<Filter>,
}

impl RouterWork for AppRelayWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![Destination {
                relay: self.relay.clone(),
                filters: self.filters.clone(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

let primary: RelayUrl = "wss://app.example".parse().expect("valid relay URL");
let routing = Routing::new();
routing.install(Routers::new().with(AppRelay(primary.clone())));

let route = routing.route(RouteRequest::read([Filter::new()], []));
let state = route.snapshot();
assert_eq!(state.destinations()[0].relay(), &primary);
assert!(state.finished());
```

A read request is `RouteRequest::read(filters, event_references)`; the references are the read's NIP-19 event references. A router implements `Router::open(&RouteRequest) -> Box<dyn RouterWork>`. `RouterWork::routes(earlier)` returns `RouterObservation { destinations, finished }` from one state read in memory. Each `Destination { relay, filters, covers }` names a pick; `covers` names the pubkeys served, and an empty set covers no one but is still included. `finished` says discovery is complete; the destinations are usable before then. `RouterWork::changes()` returns `Some(Changes)` to ask for another observation, or `None` if the answer never changes. `RouteState::finished()` is true once every router's observation says so.

`RouteRequest::publication(event)` carries the retained `Event` in a shared, fixed snapshot when the route opens, including before signing. `as_publication()` returns that event; `recipients(&Event)` extracts its `p`-tagged public keys. Signing later does not update the request or reopen routing.

A route only grows while held. `RouteState` exposes selected relays and, for reads, their filters; router identity, coverage and order are not consumer state. Dropping the last `Route` handle drops every router's work for it. `Routing::shutdown` closes routes and drops the routers. See [routing](../../docs/specs/routing.md).
