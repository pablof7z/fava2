# fava-routing

`fava-routing` owns the shared retained routing engine for reads and implicit publications. Routers return live, accumulated candidates plus per-portion checking/success/failure. The engine owns composition, fallback gates, Route lifetime, and shutdown. It imports no router crate, Subscriptions, or Publications.

```rust,ignore
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_routing::Routers;

let routers = Routers::new()
    .with(AppRelays::new([primary]))
    .fallback(Fallback::new([fallback]));
let fava = Fava::with_routing(accounts, events, publications, routers);
```

Routers own discovery and may use I/O. Built-in discovery routers use weak Subscriptions access and accepted-only fixed-source queries. `RouteState` exposes selected relay/filter assignments only; router identity and policy reasons are not consumer state. Dropping the final Route releases every router request and its support work.
