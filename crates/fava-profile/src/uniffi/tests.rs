use std::time::Duration;

use fava_primitives::RelayUrl;
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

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

#[tokio::test]
async fn a_key_with_a_known_kind_0_reads_as_a_profile_object_and_another_key_as_nothing() {
    let fava = Arc::new(
        Fava::builder(
            NoStore,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            fava_relay_pools::FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .build()
        .unwrap(),
    );
    let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
    fava.log_in(alice.signer());
    let profile = Profile::uniffi_new()
        .uniffi_set_name("Alice".into())
        .uniffi_set_picture("https://example.test/alice.png".into());
    fava.publish(profile.uniffi_draft().as_ref().clone())
        .only_on_relays([RelayUrl::parse("wss://relay.example").unwrap()])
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
    assert_eq!(profile.uniffi_name_to_show().as_deref(), Some("Alice"));
    assert_eq!(
        profile.uniffi_picture().as_deref(),
        Some("https://example.test/alice.png")
    );
    assert_eq!(profile.uniffi_about(), None);
    assert!(other.snapshot().is_none());
}
