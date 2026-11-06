# fava-router-app

`AppRouter` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract)
that puts an app's configured relays in every route. The app lists it wherever it wants those
relays included, usually first.

- A **read** gets each relay with all the read's filters, unnarrowed.
- A **publication** gets each relay, with no filters.
- It **covers no one**, so a later router such as `fava-router-fallback` still covers the authors
  and recipients nothing else covers.
- `AppRouter::build(relays)` gives the starting list and returns the `PreparedRouter` that goes in
  `Fava::new`'s router list. `AppRouter` is a cheap handle: clones share one list, and
  `fava.router::<AppRouter>()` returns the installed handle.
  `relays()` reads the list (`Live<BTreeSet<RelayUrl>>`); `add(relay)`, `remove(&relay)` and
  `set(relays)` change it.
- `add` and the relays new in `set` reach routes already open: every route re-reads the list when
  it changes. A route only grows, so `remove` and the relays `set` drops affect only routes opened
  afterwards; open routes keep them.
- It starts no lookups, makes no connections, wakes routes only when its list changes, and always
  reports `finished: true`.

```rust
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
use std::sync::Arc;

use fava::{Fava, Filter};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_relay_pools::FavaRelayPools;
use fava_primitives::{KIND_TEXT_NOTE, RelayUrl};
use fava_router_app::AppRouter;
use fava_test_support::TestAccount;

struct OfflineTransport;
impl Transport for OfflineTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("offline doctest")) })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("offline doctest")) })
    }
}

let app: RelayUrl = "wss://app.example".parse().unwrap();
let fava = Fava::new(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-app-doctest")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(
        std::num::NonZeroUsize::new(1000).unwrap(),
    ))),
    FavaRelayPools::builder(Arc::new(OfflineTransport)),
    [AppRouter::build([app.clone()])],
)
.unwrap();

let alice = TestAccount::new("alice").public_key();
let subscription = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors([alice])).start();
let mut requests = subscription.requests();
while requests.snapshot().is_empty() {
    requests.changed().await.unwrap();
}
let first = requests.snapshot();
assert_eq!(first.len(), 1);
assert_eq!(first[0].relay.url(), &app);

// Handles share the list: adding through the installed handle reaches the open route.
let other: RelayUrl = "wss://other.example".parse().unwrap();
let handle = fava.router::<AppRouter>().unwrap();
handle.add(other.clone());
assert!(handle.relays().snapshot().contains(&other));
while requests.snapshot().len() < 2 {
    requests.changed().await.unwrap();
}
# }
```

An exclusive relay set bypasses routing; `on_relays` adds its relays to routed picks.

## API

```text
#[derive(Debug, Clone)] // clones share one relay list
struct AppRouter;
impl AppRouter {
    fn build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter // the starting list
    fn relays(&self) -> Live<BTreeSet<RelayUrl>>
    fn add(&self, relay: RelayUrl)                 // open routes gain it
    fn remove(&self, relay: &RelayUrl)             // only later routes lack it
    fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) // open routes gain the new ones
}
impl Router for AppRouter { .. }
```

See [fava-routing](../../docs/specs/routing.md) (A11) for the built-in router table this belongs to.

## Swift

With the `uniffi` feature `appRouter(relays:)` returns the router for `Fava`'s router list. See
[Swift bindings](../../../docs/specs/swift-bindings.md).
