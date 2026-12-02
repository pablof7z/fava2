use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use fava::Fava;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_publications_store_json::JsonPublicationStore;
use fava_relay_pools::FavaRelayPools;
use fava_transport_mock::MockTransport;

use super::*;

/// Swift cannot reach `Fava::router` to `add`, so the router it lists starts with its relays.
#[tokio::test]
async fn the_installed_fallback_router_holds_the_relays_swift_listed() {
    let relays = [
        RelayUrl::parse("wss://a.example").unwrap(),
        RelayUrl::parse("wss://b.example").unwrap(),
    ];
    let directory =
        std::env::temp_dir().join(format!("fallback-projection-{}", std::process::id()));
    let fava = Fava::builder(
        JsonPublicationStore::new(directory),
        std::sync::Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(100).unwrap(),
        ))),
        FavaRelayPools::builder(std::sync::Arc::new(MockTransport::new())),
    )
    .routers([uniffi_fallback_router(relays.to_vec()).as_ref().clone()])
    .build()
    .unwrap();

    let installed = fava
        .router::<FallbackRouter>()
        .expect("the router is listed");
    assert_eq!(
        installed.relays().snapshot().as_ref(),
        &BTreeSet::from(relays)
    );
}
