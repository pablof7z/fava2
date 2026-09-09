# fava-routing

`fava-routing` defines pure typed relay-route calculation for reads and implicit publications. It owns request, contribution, attribution, selection, and route-state vocabulary. It does not depend on `fava-subscriptions` and owns no retained handles, tasks, watches, stores, or I/O.

```rust,ignore
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_routing::Routers;

let routers = Routers::new()
    .with(AppRelays::new([primary]))
    .with(Fallback::new([fallback]));
let fava = Fava::with_routing(accounts, events, publications, routers);
```

Each `Router` selects an associated input type, returns an ordered `Vec<Query<T>>`, and receives the corresponding `&[QueryResult<T>]`. `compose` chooses ordinary proposals request-wide before fallback proposals and merges equal selected relays while retaining all router/reason attribution.

`fava-routing` defines the read-only retained `Route` view beside `RouteState`; Subscriptions alone executes, replaces, and closes it. `RouteState` keeps each router's proposals beside ordered source facts, revisions, accepted-record associations, and the final selected destinations. Arbitrary typed support values remain private to their router.
