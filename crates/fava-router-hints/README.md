# fava-router-hints

`RelayHints` owns discovery from configured hints, `nevent` read hints, publication tags, and factual occurrences of accepted referenced events. It uses weak Subscriptions access for accepted-only local support.

```rust,ignore
let hints = fava_router_hints::RelayHints::new(fava.subscriptions(), [hint]);
fava.install_routers(fava_routing::Routers::new().with(hints))?;
```

Use `Query::routed_with_event_references` to preserve `nevent` context beside the exact native filters. Occurrence-derived proposals use the accepted record associations retained by the query result.
