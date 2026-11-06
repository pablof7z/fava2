use std::collections::BTreeSet;
use std::time::Duration;

use fava::Filter;
use fava_primitives::{KIND_TEXT_NOTE, RelayUrl};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_test_support::TestAccount;

use super::*;
use crate::FollowList;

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

/// The query `follows` returns goes in a filter's `authors` as `PublicKeyValues::Query`, and the
/// logged-in key as `PublicKeyValues::Live` is what it reads the lists of.
#[tokio::test]
async fn a_follows_query_filters_by_the_keys_the_logged_in_contact_list_names() {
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
    let query = uniffi_follows(
        &fava,
        PublicKeyValues::Live(fava::LiveCurrentPubkey::new(fava.current_pubkey())),
    );

    let (sender, mut received) = tokio::sync::mpsc::unbounded_channel();
    let sender = std::sync::Mutex::new(sender);
    let filter = Filter::new()
        .kinds(KIND_TEXT_NOTE)
        .authors(PublicKeyValues::Query(query));
    let _subscription = fava
        .subscribe(filter)
        .use_relays(false)
        .on_change(move |change| {
            let _ = sender.lock().unwrap().send(change);
        })
        .start();

    fava.publish(FollowList::new().follow(bob.public_key()))
        .start()
        .unwrap();
    let note = bob.note("followed", 1).await;
    let id = note.id;
    fava.publish(fava::Publishable::Event(Arc::new(note)))
        .start()
        .ok();
    let stranger = TestAccount::new("carol").note("stranger", 2).await;
    fava.publish(fava::Publishable::Event(Arc::new(stranger)))
        .start()
        .ok();

    let selected = tokio::time::timeout(Duration::from_secs(3), async {
        let mut ids = BTreeSet::new();
        while !ids.contains(&id) {
            let change = received.recv().await.unwrap();
            ids.extend(change.added_or_updated.iter().map(|event| event.id));
        }
        ids
    })
    .await
    .expect("the followed author's note is selected");
    assert_eq!(selected, BTreeSet::from([id]));
}
