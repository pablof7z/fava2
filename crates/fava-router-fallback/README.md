# fava-router-fallback

`Fallback` is an ordinary router to list last. It sends read authors and a
publication's author and recipients to its fixed relays only when earlier
routers have not covered them. It also sends an authorless read filter only
when no earlier router carries that whole filter. It never waits for discovery:
when an earlier router later adds coverage, the existing route still retains
the fallback relay because routes only grow.

```rust
# use std::sync::Arc;
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use fava_routing::Routers;
# use nostr::prelude::RelayUrl;
# struct OfflineTransport;
# impl Transport for OfflineTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("offline doctest")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("offline doctest")) })
#     }
# }
# let fava = Fava::new(
#     JsonPublicationStore::new(std::env::temp_dir().join("fava-router-fallback-doctest")),
#     None,
#     Arc::new(OfflineTransport),
# )?;
let fallback: RelayUrl = "wss://fallback.example".parse()?;
fava.routing().install(
    Routers::new().with(fava_router_fallback::Fallback::new([fallback])),
);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Fallback` uses only the public `Router` boundary. It has no special engine
role and works for reads and publications alike.
