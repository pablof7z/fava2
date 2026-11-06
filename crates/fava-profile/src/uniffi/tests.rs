use std::time::Duration;

use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_test_support::TestAccount;

use super::*;

struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

struct NoTransport;

impl Transport for NoTransport {
    fn connect(
        &self,
        _: fava_primitives::RelayUrl,
    ) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test connection")) })
    }

    fn document(
        &self,
        _: fava_primitives::RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test document")) })
    }
}

#[tokio::test]
async fn a_key_with_a_known_kind_0_reads_as_a_profile_object_and_another_key_as_nothing() {
    let fava = Arc::new(
        Fava::new(
            NoStore,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            fava_relay_pools::FavaRelayPools::builder(Arc::new(NoTransport)),
            [],
        )
        .unwrap(),
    );
    let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
    fava.log_in(alice.signer());
    fava.publish(
        Profile::new()
            .set_name("Alice")
            .set_display_name("Alice A.")
            .set_nip05("f7z.io"),
    )
    .start()
    .unwrap();

    let known = uniffi_profile(&fava, alice.public_key());
    let other = uniffi_profile(&fava, bob.public_key());
    let profile = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(profile) = known.snapshot() {
                return profile;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the known kind 0 shows");

    assert_eq!(profile.uniffi_name().as_deref(), Some("Alice"));
    assert_eq!(profile.uniffi_display_name().as_deref(), Some("Alice A."));
    assert_eq!(profile.uniffi_name_to_show().as_deref(), Some("Alice A."));
    assert_eq!(profile.uniffi_nip05().as_deref(), Some("_@f7z.io"));
    assert_eq!(profile.uniffi_about(), None);
    assert!(other.snapshot().is_none());
}
