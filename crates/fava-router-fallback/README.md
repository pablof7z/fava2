# fava-router-fallback

`Fallback` is a pure `fava_routing::Router` that proposes a fixed fallback relay set and declares no supporting queries.

```rust,ignore
let routers = fava_routing::Routers::new()
    .with(fava_router_fallback::Fallback::new([fallback]));
```

Its proposals remain inspectable with `DestinationReason::Fallback`. Pure request-wide composition selects them only when every ordinary contribution has no proposal.
