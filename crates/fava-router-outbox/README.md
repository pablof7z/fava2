# fava-router-outbox

`Outbox` routes reads through authors' write relays and publications through
the author's write relays, recipients' read relays, and the configured
indexers for kinds 0, 3, and 10000–19999.

```rust,no_run
# use fava::{Fava, Scope, Sources, Update};
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::Transport;
# use nostr::prelude::RelayUrl;
# use std::sync::Arc;
# let transport: Arc<dyn Transport> = todo!();
# let indexer: RelayUrl = "wss://indexer.example".parse()?;
# let fava = Fava::new(JsonPublicationStore::new("publications"), transport)?;
# let routing = fava.routing();
routing.install(
    fava_routing::Routers::new().with(
        fava_router_outbox::Outbox::new(
            &fava,
            [indexer],
            fava_router_outbox::OutboxConfig {
                author_max_write_relays: Some(3),
            },
        ),
    ),
);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`OutboxConfig::default()` uses every write relay in an author's selected relay
list for a publication. `OutboxConfig { author_max_write_relays: Some(n) }`
takes the first `n` publication candidates in that list's order. It does not
change author-read routing.
Outbox keeps one 1,000-entry LRU of selected relay-list knowledge. It uses
ordinary scoped subscriptions: cache-only for the held lists and fixed,
exclusive indexer subscriptions for misses.
