# fava-router-outbox

`Outbox` owns NIP-65 discovery. It opens accepted-only kind-10002 support through weak Subscriptions access, using fixed indexer relays so discovery is never routed recursively.

```rust,ignore
let outbox = fava_router_outbox::Outbox::new(fava.subscriptions(), [indexer]);
fava.install_routers(
    fava_routing::Routers::new()
        .with(outbox)
        .fallback(fava_router_fallback::Fallback::new([fallback]))
)?;
```

Candidates stream as accepted lists arrive. A successfully processed empty result permits fallback for that person; failure or unfinished work does not. Indexers are support sources, not automatic destinations.
