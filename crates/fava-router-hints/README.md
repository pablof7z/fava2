# fava-router-hints

`RelayHints` offers:

- the relay hints in a read's NIP-19 event references
  (`Request::event_references`);
- the relay hints in a publication's `e` and `a` tags;
- the relay sources on cached records for events named by a read's `ids`,
  `#e` or `#q` values or a publication's `e` tags.

It queries the supplied `EventStore` once when a route opens. A missing event
adds no destination. Later arrivals or provenance changes do not change that
route's hints; a new route performs a new lookup. It asks no relay, covers no
one and does not observe retained Publications or the app's read scope.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::RelayUrl;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let publication_store = JsonPublicationStore::new("publications");
# let hint: RelayUrl = "wss://hint.example".parse()?;
let fava = Fava::builder(Stores { event_cache: event_cache.clone(), publication_store })
    .build()?
    .routers(|_| {
        fava_routing::Routers::new().with(fava_router_hints::RelayHints::new(event_cache))
    });
# Ok(())
# }
```
