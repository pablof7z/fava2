# fava-router-app

`AppRelays` is a pure `fava_routing::Router` that contributes a fixed ordinary relay set to routed reads and implicit publications. It declares no supporting queries and owns no execution.

```rust,ignore
let routers = fava_routing::Routers::new()
    .with(fava_router_app::AppRelays::new([primary]));
```

Every proposal uses `DestinationReason::App`. Explicit read or publication destinations bypass the router.
