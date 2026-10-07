# fava-router-fallback

`Fallback` is an ordinary router meant to be listed last. In each pass it covers, on its fixed relays, every pubkey that no earlier destination covers: read authors (the filter narrowed to them, unless it has a limit) or a publication's author and `p`-tagged recipients. It also takes an authorless read filter that no earlier destination carries.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::RelayUrl;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let publication_store = JsonPublicationStore::new("publications");
# let indexer: RelayUrl = "wss://indexer.example".parse()?;
# let fallback: RelayUrl = "wss://fallback.example".parse()?;
let fava = Fava::builder(Stores { event_cache, publication_store })
    .build()?
    .routers(|fava| {
        fava_routing::Routers::new()
            .with(fava_router_outbox::Outbox::new(fava, [indexer]).expect("outbox opens"))
            .with(fava_router_fallback::Fallback::new([fallback]))
    });
# Ok(())
# }
```

It covers uncovered pubkeys immediately, for reads and publications alike; it does not wait for discovery. A fallback relay stays in the route after a pubkey's own relays turn up, because a route only grows while held.
