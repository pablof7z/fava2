# fava-router-app

`AppRelays` includes a fixed relay set in every routed read (with all its filters) and every implicit publication. Its destinations cover no one, so a later `Fallback` still covers pubkeys nothing else covers.

```rust,ignore
let fava = Fava::builder(Stores { event_cache, unpublished_queue })
    .build()?
    .routers(|_| {
        fava_routing::Routers::new()
            .with(fava_router_app::AppRelays::new([primary]))
            .with(fava_router_fallback::Fallback::new([fallback]))
    });
```

Explicit read or publication destinations bypass routing.
