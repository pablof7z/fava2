use std::sync::Mutex;
use std::time::Duration;

use fava_event_builder::EventBuilder;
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

#[test]
fn a_projected_session_snapshot_keeps_its_account_after_a_switch() {
    let fava = quiet_fava();
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    assert!(fava.uniffi_active_session().is_none());

    fava.log_in(alice.signer());
    let alice_session = fava.uniffi_active_session().unwrap();
    fava.log_in(bob.signer());

    assert_eq!(alice_session.public_key(), alice.public_key());
    assert_eq!(
        fava.uniffi_active_session().unwrap().public_key(),
        bob.public_key()
    );
}

#[tokio::test]
async fn the_projected_signing_operation_uses_the_captured_session_without_publishing() {
    let fava = quiet_fava();
    let alice = TestAccount::new("alice");
    let draft = Arc::new(EventBuilder::new().kind(1).set_content("local copy"));
    let signed_out = fava.uniffi_start_signing(&draft);
    fava.uniffi_log_in(&Arc::new(Session::from(alice.signer())));
    let signed_in = fava.uniffi_start_signing(&draft);
    fava.uniffi_log_out();

    async fn result(signing: &Signing) -> SigningStatus {
        let mut status = signing.status();
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let current = (*status.snapshot()).clone();
                if !matches!(current, SigningStatus::Pending) {
                    return current;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .unwrap()
    }
    assert!(matches!(result(&signed_out).await,
        SigningStatus::Failed { error } if *error == crate::SignError::NoSigner));
    let SigningStatus::Signed { event } = result(&signed_in).await else {
        panic!("expected a signed draft");
    };
    assert_eq!(event.pubkey, alice.public_key());
    assert_eq!(event.content, "local copy");
    assert!(fava.uniffi_publications().is_empty());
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
        .uniffi_only_on_relays(vec![RelayUrl::parse("wss://relay.example").unwrap()])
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
    let base = fava
        .uniffi_publish(Publishable::Builder(EventBuilder::new().kind(1)))
        .uniffi_only_on_relays(vec![RelayUrl::parse("wss://relay.example").unwrap()]);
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

#[tokio::test]
async fn uniffi_auth_policies_install_shipped_policies_without_mutating_base_builder() {
    use std::num::NonZeroUsize;

    use fava_event_model::{EventChange, EventWithRelays};
    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_primitives::{KIND_RELAY_LIST, Tag, Timestamp};
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{ClientMessage, RelayAuthState, RelayMessage};
    use fava_relay_pools::FavaRelayPools;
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

    let alice = TestAccount::new("alice");
    let relay_url = RelayUrl::parse("wss://uniffi-auth.example").unwrap();
    let relay_list = alice
        .sign(
            EventBuilder::new()
                .kind(KIND_RELAY_LIST)
                .created_at(Timestamp::from_secs(1))
                .tag(Tag::parse(["r", relay_url.as_str()]).unwrap())
                .finalize(alice.public_key())
                .unwrap(),
        )
        .await;

    let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(100).unwrap(),
    )));
    cache.write(&[EventChange {
        event: Some(EventWithRelays {
            event: Arc::new(relay_list),
            relays: std::collections::BTreeSet::new(),
        }),
        intended_relays: std::collections::BTreeSet::new(),
        intended_relays_changed: false,
        superseded: false,
        replaces: Vec::new(),
        deletes: Vec::new(),
        mark_deleted: Vec::new(),
    }]);

    let transport = MockTransport::new();
    let mock = transport.relay(&relay_url);
    mock.stepped(true);

    let pool = Arc::new(FavaRelayPools::builder(Arc::new(transport.clone())));
    let store: Arc<dyn AnyPublicationStore> = Arc::new(EmptyStore);
    let any_cache: Arc<dyn AnyEventCache> = cache;

    let base = FavaBuilder::uniffi_new(store, any_cache, &pool);
    let with_policies = base.uniffi_auth_policies(vec![
        PreparedAuthPolicy::uniffi_accept_user_relays(),
        PreparedAuthPolicy::uniffi_decline(),
    ]);

    // Build with policies: AcceptUserRelays authenticates Alice.
    let authed_fava = with_policies.uniffi_build().unwrap();
    authed_fava.log_in(alice.signer());
    let sub = authed_fava
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([relay_url.clone()])
        .start();

    let session = mock.next_connect().await.accept();
    let ClientMessage::Req {
        subscription_id, ..
    } = mock.next_write().await.finish()
    else {
        panic!("expected REQ");
    };
    session
        .reply(RelayMessage::Auth {
            challenge: "uniffi-ch".into(),
        })
        .await;
    session
        .reply(RelayMessage::Closed {
            subscription_id,
            message: "auth-required: login".into(),
        })
        .await;
    let ClientMessage::Auth(auth_event) = mock.next_write().await.finish() else {
        panic!("expected AUTH from AcceptUserRelays");
    };
    assert_eq!(auth_event.pubkey, alice.public_key());
    session
        .reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;
    let ClientMessage::Req {
        subscription_id: retry_id,
        ..
    } = mock.next_write().await.finish()
    else {
        panic!("expected rewritten REQ");
    };
    session
        .reply(RelayMessage::Eose {
            subscription_id: retry_id,
        })
        .await;

    let relay_handle = authed_fava.pool().relays().snapshot()[0].clone();
    assert_eq!(
        *relay_handle.authentication().snapshot(),
        RelayAuthState::Authenticated(alice.public_key())
    );
    sub.stop();
    session.disconnect();

    // Base builder was untouched (no auth policies -> declines by default).
    let plain_fava = base.uniffi_build().unwrap();
    plain_fava.log_in(alice.signer());
    let note_id = plain_fava
        .publish(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hi"))
        .only_on_relays([relay_url.clone()])
        .start()
        .unwrap();
    let session2 = mock.next_connect().await.accept();
    let ClientMessage::Event(note) = mock.next_write().await.finish() else {
        panic!("expected EVENT");
    };
    session2
        .reply(RelayMessage::Auth {
            challenge: "plain-ch".into(),
        })
        .await;
    session2
        .reply(RelayMessage::Ok {
            event_id: note.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;
    let mut pub_state = plain_fava.publication(note_id).unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !pub_state.snapshot().record.answers.contains_key(&relay_url) {
            pub_state.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        pub_state.snapshot().record.answers.get(&relay_url),
        Some(fava_publications::RelayAnswer::Refused { .. })
    ));
    session2.disconnect();
}

#[tokio::test]
async fn uniffi_check_connections_probes_connected_relays_in_pool() {
    use std::num::NonZeroUsize;

    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_publications::PublicationRecord;
    use fava_relay::Connection;
    use fava_relay_pools::FavaRelayPools;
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

    let transport = MockTransport::new();
    let pool = Arc::new(FavaRelayPools::builder(Arc::new(transport.clone())));
    let cache: Arc<dyn AnyEventCache> = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(100).unwrap(),
    )));
    let store: Arc<dyn AnyPublicationStore> = Arc::new(EmptyStore);
    let fava = FavaBuilder::uniffi_new(store, cache, &pool)
        .uniffi_build()
        .unwrap();

    let url = RelayUrl::parse("wss://uniffi-wake.example").unwrap();
    let sub = fava
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([url.clone()])
        .start();
    let relay = fava.pool().relay(url.clone(), None);
    let mut conn = relay.connection();
    tokio::time::timeout(Duration::from_secs(2), async {
        while *conn.snapshot() != Connection::Connected {
            conn.changed().await.unwrap();
        }
    })
    .await
    .unwrap();

    assert_eq!(transport.relay(&url).liveness_checks(), 0);
    fava.uniffi_check_connections();
    assert_eq!(transport.relay(&url).liveness_checks(), 1);
    sub.stop();
}
