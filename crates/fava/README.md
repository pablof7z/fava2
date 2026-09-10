# fava

`fava` constructs Accounts, Events, Publications, Subscriptions, Relays, the shared Routing engine, and the production WebSocket adapter. It delegates API calls and composes shutdown; domain owners execute their own work.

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
let fava = Fava::new(accounts, events, publications);
let routers = Routers::new()
    .with(Outbox::new(fava.subscriptions(), [indexer]))
    .fallback(Fallback::new([fallback]));
fava.install_routers(routers)?;
let subscription = fava.subscribe(Query::events([filter]))?;
let route = subscription.snapshot().sources()[0].route().unwrap();
let state = route.snapshot();
```

The Route exposes selected relay/filter assignments. Router identity, order and reason remain private policy. Explicit destinations bypass routers; `fava.to([]).publish(...)` remains an app-boundary error.

No application relay driver is required. Subscriptions retains read/document resources; Publications retains sends; Relays owns connection, AUTH and wire execution. Dropping an app Publication view does not remove durable intent.

For protocol-level use, `relay_read`, `relay_send`, and `relay_document` return the same public retained operations. `with_transport_and_authentication` is the assembly seam for platform transports and deterministic fixtures. `shutdown` stops relay work; it does not invent a relay refusal for an uncommitted in-memory delivery receipt.

Fava does not translate owner messages, scan demand, advance work, inspect internal relay state, or decide publication/connection policy.
