use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use fava::Fava;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_publications_store_json::JsonPublicationStore;
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_relay_pools::FavaRelayPools;

use super::*;

struct NoTransport;

impl Transport for NoTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test connection")) })
    }

    fn document(
        &self,
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test document")) })
    }
}

/// Swift cannot reach `Fava::router` to `add`, so the router it lists starts with its relays.
#[tokio::test]
async fn the_installed_fallback_router_holds_the_relays_swift_listed() {
    let relays = [
        RelayUrl::parse("wss://a.example").unwrap(),
        RelayUrl::parse("wss://b.example").unwrap(),
    ];
    let directory =
        std::env::temp_dir().join(format!("fallback-projection-{}", std::process::id()));
    let fava = Fava::new(
        JsonPublicationStore::new(directory),
        std::sync::Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(100).unwrap(),
        ))),
        FavaRelayPools::builder(std::sync::Arc::new(NoTransport)),
        [uniffi_fallback_router(relays.to_vec()).as_ref().clone()],
    )
    .unwrap();

    let installed = fava
        .router::<FallbackRouter>()
        .expect("the router is listed");
    assert_eq!(
        installed.relays().snapshot().as_ref(),
        &BTreeSet::from(relays)
    );
}
