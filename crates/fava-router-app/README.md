# fava-router-app

`AppRelays` includes a fixed relay set in every routed read (with all its filters) and every implicit publication. Its destinations cover no one, so a later `Fallback` still covers pubkeys nothing else covers.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::RelayUrl;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let publication_store = JsonPublicationStore::new("publications");
# let primary: RelayUrl = "wss://app.example".parse()?;
# let fallback: RelayUrl = "wss://fallback.example".parse()?;
let fava = Fava::builder(Stores { event_cache, publication_store })
    .build()?
    .routers(|_| {
        fava_routing::Routers::new()
            .with(fava_router_app::AppRelays::new([primary]))
            .with(fava_router_fallback::Fallback::new([fallback]))
    });
# Ok(())
# }
```

An exclusive relay set bypasses routing; `on_relays` adds its relays to routed picks.
