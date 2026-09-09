# fava-router-hints

`RelayHints` is a pure `fava_routing::Router` for configured hints, `nevent` read hints, publication tag hints, and factual occurrences of accepted referenced events. It declares ordinary local-only `Query<Event>` support and receives ordered `QueryResult<Event>` values; it does not inspect Events or Subscriptions privately.

```rust,ignore
let routers = fava_routing::Routers::new()
    .with(fava_router_hints::RelayHints::new([hint]));
```

Use `Query::routed_with_event_references` to preserve `nevent` context beside the exact native filters. Occurrence-derived proposals use the accepted record associations retained by the query result.
