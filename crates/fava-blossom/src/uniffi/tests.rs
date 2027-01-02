use std::time::Duration;

use fava_event_builder::Publishable;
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
async fn server_list_projection_edits_and_live_servers_track_published_kind_10063() {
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

    let primary = ServerUrl::uniffi_parse("https://blossom.example.com".to_owned()).unwrap();
    let backup = ServerUrl::uniffi_parse("https://cdn.example.net/".to_owned()).unwrap();
    let list = ServerList::uniffi_new()
        .uniffi_add_server(primary.clone())
        .uniffi_add_server(backup.clone())
        .uniffi_remove_server(primary.clone());
    assert_eq!(list.uniffi_servers(), vec![backup.clone()]);

    let builder = list.uniffi_to_event_builder();
    fava.publish(Publishable::Builder((*builder).clone()))
        .only_on_relays([RelayUrl::parse("wss://relay.example").unwrap()])
        .start()
        .unwrap();

    let known = uniffi_blossom_servers(&fava, alice.public_key());
    let other = uniffi_blossom_servers(&fava, bob.public_key());
    let observed = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(servers) = known.snapshot() {
                return servers;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the published kind 10063 shows");

    assert_eq!(observed.uniffi_servers(), vec![backup]);
    assert!(other.snapshot().is_none());
}

#[tokio::test]
async fn transfer_cancel_stops_blossom_calls_immediately() {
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
    let server = ServerUrl::uniffi_parse("http://127.0.0.1:9".to_owned()).unwrap();
    let hash = BlobHash::uniffi_sha256(b"hello".to_vec());
    let cancel = TransferCancel::uniffi_new();
    cancel.uniffi_cancel();

    let result = uniffi_blossom_download_bytes(
        fava,
        DownloadTarget::Hash(hash),
        vec![server],
        None,
        None,
        None,
        None,
        cancel,
    )
    .await;
    assert_eq!(result, Err(BlossomError::Cancelled));
}
