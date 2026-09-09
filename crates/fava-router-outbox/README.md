# fava-router-outbox

`Outbox` is a pure NIP-65 router. It declares explicit-source kind-10002 `Query<Event>` support for relevant authors and calculates destinations from the ordered `QueryResult<Event>` values supplied by the retained executor.

```rust,ignore
let routers = fava_routing::Routers::new()
    .with(fava_router_outbox::Outbox::new([indexer]))
    .with(fava_router_fallback::Fallback::new([fallback]));
```

The router distinguishes an accepted applicable list, an accepted list with no applicable direction, no accepted list in successfully processed responses, and unresolved discovery. Failure or interruption remains factual source state and is never converted to successful emptiness. Indexers are support sources, not automatic destinations.
