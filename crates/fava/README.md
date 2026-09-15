# fava

`fava` builds Accounts, Events, Publications, Subscriptions, the relay pool,
Routing and the WebSocket transport, and gives the app one entry point. It
delegates each call to its owner and joins their shutdown. It holds no domain
state.

## Build it

```rust,ignore
let accounts = Accounts::new();
let event_store: SqliteEventStore =
    SqliteEventStore::create("events.sqlite", Default::default())?;
let events = Events::new(event_store);
let publications = Publications::new(
    MemoryPublicationStore::new(),
    accounts.clone(),
    events.clone(),
)?;
let fava = Fava::new(accounts, events, publications).routers(|fava| {
    Routers::new()
        .with(RelayHints::new(fava, []))
        .with(Outbox::new(fava, [indexer]))
        .with(Fallback::new([fallback]))
});
```

The `routers` closure receives the otherwise complete `Fava`, so routers use it
like app code. Call `routers` once. Without it, `Fava` routes nothing;
explicit relays and destinations still work.

## Use it

```rust,ignore
// Bob's notes: the cached ones at once, then what relays send.
let mut notes = fava.subscribe(Filter::new().kind(Kind::TextNote).author(bob))?;
while let Some(item) = notes.next().await {
    /* Item::Event, Removed, RelayAdded, RelayRemoved, Eose, Closed */
}

// Publish: routed, or to exact relays.
let publication = fava.publish(EventBuilder::text_note("gm"))?;
fava.to([relay.clone()]).publish(signed_event)?;

// One relay, for what only that relay says.
let relay = fava.relays().relay(relay);
let mut req = relay.req([Filter::new().kind(Kind::TextNote)]);
let count = relay.count([Filter::new().kind(Kind::Reaction)]).await;
let document = relay.nip11();
```

`fava` re-exports the subscription types (`Subscription`, `Request`,
`LiveFilter`, `Match`, `Item`, `Results`, `RelayReply`, `RelayStatus`,
`SubscribeError`), the relay types (`Relay`, `Req`, `ReqItem`, `Count`, `Sent`,
`RelayDocument`) and `RelayPool`.

`Fava::new` declines every AUTH challenge.
`with_transport_and_authentication` takes another transport and an AUTH
policy; AUTH events are signed through Accounts. `fava.to([]).publish(..)` is
refused with `PublishError::EmptyDestinations`. Dropping a `Publication`
handle does not cancel the publication.

`Fava` is cloneable. Awaiting `fava.shutdown()` stops all owners and proves
their tasks have finished; a `Fava` that is never shut down keeps its store and
connections alive. See [the architecture](../../docs/architecture/README.md)
and [the API](../../docs/architecture/API.md).
