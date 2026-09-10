# fava-router-app

`AppRelays` is a static `fava_routing::Router` that returns a fixed ordinary relay set for routed reads and implicit publications.

```rust,ignore
let routers = fava_routing::Routers::new()
    .with(fava_router_app::AppRelays::new([primary]));
```

Explicit read or publication destinations bypass the router.
