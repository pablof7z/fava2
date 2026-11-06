# fava-router-fallback

`FallbackRouter` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract) that
covers whoever earlier routers in the same pass left uncovered. List it **last** in `Fava::new`'s
router list.

## What it picks

- A **read filter naming `authors`**: `FallbackRouter` picks its relays only for the authors not already
  in `covered` (every pubkey any earlier destination's `covers` named), sending each of its relays
  that narrowed filter — unless the filter has a `limit`, in which case it sends the filter
  unnarrowed, same reasoning as `fava-router-outbox`'s own `limit` handling.
- A **read filter with no `authors`** (an authorless filter, e.g. a tag-only or kind-only search):
  `FallbackRouter` includes it, exactly as given, only if no earlier destination's own `filters` already
  carries that *exact* filter. Its `covers` stays empty.
- A **publication**: `FallbackRouter` picks its relays for the author and every `p`-tagged recipient not
  already in `covered`, with no filters.

A composed example makes the first rule concrete — `Stub` below stands in for whatever earlier
router produced the `earlier` destinations `FallbackRouter` reacts to:

```rust
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
use std::collections::BTreeSet;
use std::sync::Arc;

use fava::{Fava, Filter, PreparedRouter};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_relay_pools::FavaRelayPools;
use fava_router_fallback::FallbackRouter;
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use fava_test_support::TestAccount;
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};

struct OfflineTransport;
impl Transport for OfflineTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("offline doctest")) })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("offline doctest")) })
    }
}

struct Stub(RouterObservation);
impl Router for Stub {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(StubWork(self.0.clone()))
    }
}
struct StubWork(RouterObservation);
impl RouterWork for StubWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        self.0.clone()
    }
}

let alice = TestAccount::new("alice").public_key();
let bob = TestAccount::new("bob").public_key();
let already: RelayUrl = "wss://already.example".parse().unwrap();
let fallback_relay: RelayUrl = "wss://fallback.example".parse().unwrap();

// Covers subtraction: an earlier destination already covers alice. FallbackRouter narrows the filter
// it sends to bob alone -- not the whole {alice, bob} author set the request named.
let earlier = RouterObservation {
    destinations: vec![Destination {
        relay: already.clone(),
        filters: vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors([alice, bob])],
        covers: BTreeSet::from([alice]),
    }],
    finished: true,
};
let fava = Fava::new(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-fallback-doctest")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(
        std::num::NonZeroUsize::new(1000).unwrap(),
    ))),
    FavaRelayPools::builder(Arc::new(OfflineTransport)),
    [PreparedRouter::new(move |_| Stub(earlier.clone())), FallbackRouter::build()],
)
.unwrap();
fava.router::<FallbackRouter>().unwrap().add(fallback_relay.clone());

let subscription = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors([alice, bob]))
    .start();
let mut requests = subscription.requests();
let picked = loop {
    let found = requests
        .snapshot()
        .iter()
        .find(|request| request.relay.url() == &fallback_relay)
        .cloned();
    if let Some(found) = found {
        break found;
    }
    requests.changed().await.unwrap();
};
assert_eq!(picked.filters[0].authors, Some(BTreeSet::from([bob])));
# }
```

`FallbackRouter::build()` returns the `PreparedRouter` for the list; it starts with no relays and
picks nothing until the app gives it some:

```text
let fava = Fava::new(store, cache, pool, [OutboxRouter::build([indexer]), FallbackRouter::build()])?;
let fallback = fava.router::<FallbackRouter>().unwrap();
fallback.add(relay);        // open routes gain it on their next pass
fallback.relays()           // Live<BTreeSet<RelayUrl>>
fallback.remove(&relay);    // later routes lack it; open routes keep it
fallback.set([a, b]);       // replaces the list
```

`FallbackRouter` is cloneable and clones share one relay set; `fava.router::<FallbackRouter>()`
returns the installed handle. `add` and `set` wake every open route
(`RouterWork::changes`), which then includes the new relays for what is still uncovered. A route
only grows, so `remove` (and the relays `set` drops) affects only routes opened afterwards.
`FallbackRouter` always reports `finished: true`:
it answers from the `earlier` it is handed and the relays it holds, starts no lookups and makes no
connections.

## Scope

`FallbackRouter` has no built-in understanding of NIP-65, indexers, or
any other discovery mechanism — pair it with a discovery router like `fava-router-outbox`, listed
before it, if the app wants destinations found before `FallbackRouter` has to cover the gap.

## API

```text
impl FallbackRouter {
    fn build() -> PreparedRouter              // no relays; for Fava::new's router list
    fn add(&self, relay: RelayUrl)            // open routes gain it
    fn remove(&self, relay: &RelayUrl)        // only later routes lack it
    fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) // open routes gain the new ones
    fn relays(&self) -> Live<BTreeSet<RelayUrl>>
}
impl Clone for FallbackRouter { .. }                // clones share the relay set
impl Router for FallbackRouter { .. } // see fava-routing's README for the trait itself
```

See [fava-routing](../../docs/specs/routing.md) for the built-in router table `FallbackRouter`'s row belongs to,
including the worked example of it running alongside `OutboxRouter`.

## Swift

With the `uniffi` feature `fallbackRouter(relays:)` returns the router for `Fava`'s router list
with those relays as its list (Swift cannot ask `Fava` for the installed router to `add` to). See
[Swift bindings](../../../docs/specs/swift-bindings.md).
