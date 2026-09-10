# fava-router-fallback

`Fallback` is a static `fava_routing::Router` that returns a fixed fallback relay set.

```rust,ignore
let routers = fava_routing::Routers::new()
    .fallback(fava_router_fallback::Fallback::new([fallback]));
```

Routing selects it independently for each request portion only after every ordinary router has successfully completed that portion without a candidate. Failure or unfinished discovery does not enable fallback.
