use std::sync::Mutex;
use std::time::Duration;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::KIND_TEXT_NOTE;
use fava_test_support::TestAccount;
use tokio::sync::mpsc;

use super::*;
use crate::tests::quiet_fava;

async fn next<T>(received: &mut mpsc::UnboundedReceiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(3), received.recv())
        .await
        .expect("pushed in time")
        .expect("the sender lives")
}

#[tokio::test]
async fn a_projected_filter_holding_the_live_key_selects_what_the_key_publishes_after_a_log_in() {
    let fava = Arc::new(quiet_fava());
    let alice = TestAccount::new("alice");
    let (sender, mut changes) = mpsc::unbounded_channel();

    // The authors are the logged-in key, as it changes: the filter holds the live value.
    let filter = Filter::uniffi_new()
        .uniffi_kinds(vec![KIND_TEXT_NOTE])
        .uniffi_authors(PublicKeyValues::Live(fava.uniffi_current_pubkey()));
    let sender = Mutex::new(sender);
    let _subscription = fava
        .uniffi_subscribe(vec![filter])
        .uniffi_use_relays(false)
        .as_ref()
        .clone()
        .on_change(move |change| {
            let _ = sender.lock().unwrap().send(change);
        })
        .start();
    fava.uniffi_log_in(&Arc::new(Session::from(alice.signer())));

    let note = alice.note("pushed", 1).await;
    let id = note.id;
    fava.uniffi_publish(Publishable::Event(Arc::new(note)))
        .uniffi_start()
        .unwrap();

    let change = next(&mut changes).await;
    assert!(
        change
            .added_or_updated
            .iter()
            .map(|event| event.id)
            .eq([id])
    );
    assert!(change.removed.is_empty());
}

#[tokio::test]
async fn a_builder_step_returns_a_changed_copy_and_leaves_the_builder_as_it_was() {
    let fava = quiet_fava();
    fava.log_in(TestAccount::new("alice").signer());
    let base = fava.uniffi_publish(Publishable::Builder(EventBuilder::new().kind(1)));
    let off = base.uniffi_use_relays(false);

    // The copy does no relay work, so it has nowhere to deliver; the original is as it was.
    assert!(matches!(
        off.uniffi_start(),
        Err(PublishError::NoDeliveryPath)
    ));
    assert!(base.uniffi_start().is_ok());
}

#[tokio::test]
async fn fava_builder_steps_return_changed_copies_and_leave_the_base_untouched() {
    use std::num::NonZeroUsize;

    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_publications::PublicationRecord;
    use fava_relay_pools::FavaRelayPools;
    use fava_routing::{RouteRequest, Router, RouterWork};
    use fava_transport_mock::MockTransport;

    struct EmptyStore;
    impl PublicationStore for EmptyStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }
        fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
            Ok(())
        }
    }
    impl AnyPublicationStore for EmptyStore {}

    #[derive(Clone, Default)]
    struct TagRouter;
    impl Router for TagRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            unreachable!("not opened in this test")
        }
    }

    let transport = MockTransport::new();
    let pool = Arc::new(FavaRelayPools::builder(Arc::new(transport.clone())));
    let cache: Arc<dyn AnyEventCache> = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(100).unwrap(),
    )));
    let store: Arc<dyn AnyPublicationStore> = Arc::new(EmptyStore);

    let base = FavaBuilder::uniffi_new(store, cache, &pool);
    let with_router = base.uniffi_routers(vec![Arc::new(PreparedRouter::new(|_| TagRouter))]);
    let with_cap = base.uniffi_recent_check_capacity(1);

    let plain_fava = base.uniffi_build().unwrap();
    let routed_fava = with_router.uniffi_build().unwrap();
    let capped_fava = with_cap.uniffi_build().unwrap();

    assert!(plain_fava.router::<TagRouter>().is_none());
    assert!(routed_fava.router::<TagRouter>().is_some());
    assert!(capped_fava.router::<TagRouter>().is_none());

    // Verify `with_cap` applied capacity 1 while `plain_fava` kept default capacity (> 1).
    let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let check = |fava: &Fava, author: PublicKey| {
        let fava = fava.clone();
        let relay = relay.clone();
        async move {
            let sub = fava
                .subscribe(Filter::new().kinds(0).authors(author))
                .only_on_relays([relay])
                .start();
            let mut progress = sub.requests().snapshot()[0].progress.clone();
            tokio::time::timeout(Duration::from_secs(3), async {
                while !progress.snapshot().eose {
                    progress.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            sub.stop();
        }
    };

    check(&capped_fava, alice.public_key()).await;
    check(&capped_fava, bob.public_key()).await;
    let capped_reask = capped_fava
        .subscribe(Filter::new().kinds(0).authors(alice.public_key()))
        .only_on_relays([relay.clone()])
        .accepted_staleness(Duration::from_secs(3600))
        .start();
    assert_eq!(capped_reask.requests().snapshot().len(), 1);

    check(&plain_fava, alice.public_key()).await;
    check(&plain_fava, bob.public_key()).await;
    let plain_skip = plain_fava
        .subscribe(Filter::new().kinds(0).authors(alice.public_key()))
        .only_on_relays([relay])
        .accepted_staleness(Duration::from_secs(3600))
        .start();
    assert!(plain_skip.requests().snapshot().is_empty());
}
