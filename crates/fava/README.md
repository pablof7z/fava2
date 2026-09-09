# fava

`fava` assembles Accounts, Events, Publications, Subscriptions, autonomous Relays, the production WebSocket adapter, and an optional ordered router configuration. Domain state remains in the specialized owners; Subscriptions owns retained route execution and `fava-routing` remains pure.

## Production assembly

```rust,ignore
let accounts = Accounts::new();
let events = Events::new(MemoryEventStore::new())?;
let publications = Publications::new(
    MemoryPublicationStore::new(),
    accounts.clone(),
    events.clone(),
)?;
let fava = Fava::new(accounts, events, publications);

let publication = fava.to([relay.clone()]).publish(signed_event)?;
let subscription = fava.subscribe(Query::only_from([filter], [relay])?)?;
```

Implicit routing uses a heterogeneous ordered configuration without app-side erasure:

```rust,ignore
let routers = Routers::new()
    .with(Outbox::new([indexer]))
    .with(Fallback::new([fallback]));
let fava = Fava::with_routing(accounts, events, publications, routers);
let subscription = fava.subscribe(Query::events([filter]))?;
let route = subscription.snapshot().sources()[0].route().unwrap();
let state = route.snapshot();
```

The route state exposes contributor proposals, ordered support facts and revisions, accepted-record associations, and final selected destinations with merged attribution. It does not expose arbitrary custom router values or a publication-completion verdict. Explicit destinations bypass routers; `fava.to([]).publish(...)` remains an app-boundary error.

No application relay driver is required. Subscriptions retain concrete `RelayRead` and `RelayDocumentRead` handles for their own selected work. The delivery attachment creates `RelaySend` only after Publications has committed the destination and signed event, then retains the terminal send result until `record_delivery` commits it. Dropping an app Publication view does not remove durable intent.

For protocol-level use, `relay_read`, `relay_send`, and `relay_document` return the same public retained operations. `with_transport_and_authentication` is the assembly seam for platform transports and deterministic fixtures. `shutdown` stops relay work; it does not invent a relay refusal for an uncommitted in-memory delivery receipt.

Fava does not drain effects, advance a relay clock, inject transport completions, inspect internal relay state, or decide publication retirement/session policy.
