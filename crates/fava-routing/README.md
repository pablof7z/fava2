# fava-routing

`fava-routing` owns the shared routing engine for routed reads and implicit publications. The app lists its routers in order; for each request the engine runs them in that order, gives each the whole request and the destinations earlier routers picked, and adds every pick to the `Route`. It has no fallback role, relay cap or request splitting, and imports no router crate, Subscriptions or Publications.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications::MemoryUnpublishedQueue;
# use nostr::prelude::RelayUrl;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let unpublished_queue = MemoryUnpublishedQueue::new();
# let primary: RelayUrl = "wss://app.example".parse()?;
# let fallback: RelayUrl = "wss://fallback.example".parse()?;
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_routing::Routers;

let fava = Fava::builder(Stores { event_cache, unpublished_queue })
    .build()?
    .routers(|_| {
        Routers::new()
            .with(AppRelays::new([primary]))
            .with(Fallback::new([fallback]))
    });
# Ok(())
# }
```

A read request is `RouteRequest::read(filters, event_references)`; the references are the read's NIP-19 event references. A router implements `Router::open(&RouteRequest) -> Box<dyn RouterWork>`. `RouterWork::routes(earlier)` answers from memory with `Destination { relay, filters, covers }`; `covers` names the pubkeys served, and an empty set covers no one but is still included. `RouterWork::changes()` returns `Some(Changes)` to ask for another pass, or `None` if the answer never changes. `RouterWork::finished()` (default true) says the last answer is everything the work will add; `RouteState::finished()` is true once every router's work has said so.

`RouteRequest::publication(event)` carries the retained `Event` in a shared, fixed snapshot when the route opens, including before signing. `as_publication()` returns that event; `recipients(&Event)` extracts its `p`-tagged public keys. Signing later does not update the request or reopen routing.

A route only grows while held. `RouteState` exposes selected relays and, for reads, their filters; router identity, coverage and order are not consumer state. Dropping the last `Route` handle drops every router's work for it. `Routing::shutdown` closes routes and drops the routers. See [routing](../../docs/specs/routing.md).
