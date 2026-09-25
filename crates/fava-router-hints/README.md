# fava-router-hints

`RelayHints` offers:

- its configured relays;
- the relay hints in a read's NIP-19 event references
  (`Request::event_references`);
- the relay hints in a publication's `e` and `a` tags;
- the relay sources on records in the one event level for events named by a
  read's `ids` or a publication's `e` tags.

For the last, it keeps one relay-free Fava watch with one live ids input shared
by all open routes. Opening and closing routes updates that live set while the
same watch remains open. The watch reads the one event level, including
accepted Events and retained Publications, but asks no relay and fetches
nothing missing. When a referenced record enters or changes, the router wakes
a new pass and adds its relay sources. Its destinations cover no one.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications::MemoryPublicationStore;
# use nostr::prelude::RelayUrl;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let unpublished_queue = MemoryPublicationStore::new();
# let hint: RelayUrl = "wss://hint.example".parse()?;
let fava = Fava::builder(Stores { event_cache, unpublished_queue })
    .build()?
    .routers(|fava| {
        fava_routing::Routers::new().with(fava_router_hints::RelayHints::new(fava, [hint]))
    });
# Ok(())
# }
```
