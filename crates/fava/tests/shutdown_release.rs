use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use fava::Fava;
use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use fava_event_store_memory::MemoryEventStore;
use fava_event_store_redb::RedbEventStore;
use fava_events::{
    AcceptanceError, EventStore, EventStoreDecision, EventStoreTransactionError, Events,
    EventsSnapshot, ManualClock, RelayUrl,
};
use fava_publications::{
    DeliveryState, MemoryPublicationStore, PublicationInput, Publications, PublicationsCondition,
    PublishError, StoreCommit, StoreFailure, WriteRelays,
};
use fava_publications_redb::RedbPublicationStore;
use fava_queries::Query;
use fava_relays::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, InboundFrame, RelayReadEnd, RelayReadPhase,
    channel_transport::ChannelTransport,
};
use fava_router_app::AppRelays;
use fava_routing::Routers;
use nostr::prelude::{
    Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey, SignEvent, Tag, Timestamp,
    UnsignedEvent,
};
use tokio::sync::{mpsc, oneshot};

struct Allow(PublicKey);
impl AuthenticationPolicy for Allow {
    fn decide(&self, _: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let account = self.0;
        Box::pin(async move { AuthenticationDecision::Authenticate { account } })
    }
}

#[tokio::test]
async fn publications_shutdown_tracks_started_signing_and_preserves_failed_facts() {
    tokio::time::timeout(Duration::from_secs(3), async {
        for failed in [false, true] {
            let keys = Keys::generate();
            let (entered, mut signing) = mpsc::unbounded_channel();
            let (release, signer_release) = std::sync::mpsc::channel();
            let (signer_lifetime, mut signer_dropped) = oneshot::channel();
            let accounts = Accounts::new();
            accounts
                .add_signer(Arc::new(HeldSigner {
                    keys: keys.clone(),
                    entered,
                    release: Mutex::new(signer_release),
                    _drop_witness: signer_lifetime,
                }))
                .unwrap();
            let store = MemoryPublicationStore::new();
            let publications = Publications::new(
                store.clone(),
                accounts,
                Events::new(MemoryEventStore::new()).unwrap(),
            )
            .unwrap();
            let publication = publications
                .publish_as(
                    PublicationInput::builder(
                        EventBuilder::new(Kind::TextNote, "held publication signer"),
                        WriteRelays::to([]),
                    ),
                    Some(keys.public_key()),
                )
                .unwrap();
            signing.recv().await.unwrap();
            let before = publication.current().unwrap();
            let failure = StoreFailure::new("preserved shutdown failure");
            if failed {
                store.push_outcome(StoreCommit::Indeterminate(failure.clone()));
                assert!(matches!(
                    publications.publish(PublicationInput::signed(
                        EventBuilder::new(Kind::TextNote, "indeterminate attempt")
                            .finalize(&keys)
                            .unwrap(),
                        WriteRelays::to([])
                    )),
                    Err(PublishError::Indeterminate { .. })
                ));
            }
            let done = publications.shutdown();
            assert_eq!(
                publication.condition(),
                if failed {
                    PublicationsCondition::Failed(failure)
                } else {
                    PublicationsCondition::Closed
                }
            );
            tokio::pin!(done);
            assert!(matches!(
                done.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            ));
            release.send(()).unwrap();
            done.await;
            assert_eq!(
                publication.current().unwrap(),
                before,
                "closed owner installed a late signing result"
            );
            drop(publication);
            drop(publications);
            assert!(matches!(
                signer_dropped.try_recv(),
                Err(oneshot::error::TryRecvError::Closed)
            ));
        }
    })
    .await
    .expect("publication signing did not tear down");
}

struct ReadPause {
    entered: oneshot::Sender<()>,
    release: std::sync::mpsc::Receiver<()>,
}

#[derive(Clone)]
struct HeldReadStore {
    inner: RedbEventStore,
    next_read: Arc<Mutex<Option<ReadPause>>>,
}
impl EventStore for HeldReadStore {
    type Error = <RedbEventStore as EventStore>::Error;
    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        let pause = self.next_read.lock().unwrap().take();
        if let Some(pause) = pause {
            let _ = pause.entered.send(());
            let _ = pause.release.recv();
        }
        self.inner.read()
    }
    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        self.inner.transact(decide)
    }
}

#[tokio::test]
async fn cancelled_acceptance_wrapper_does_not_hide_a_running_redb_job() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let directory = std::env::temp_dir().join(format!(
            "fava-acceptance-shutdown-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.redb");
        let publication_path = directory.join("publications.redb");
        let pause = Arc::new(Mutex::new(None));
        let events = Events::new(HeldReadStore {
            inner: RedbEventStore::create(&event_path).unwrap(),
            next_read: pause.clone(),
        })
        .unwrap();
        let accounts = Accounts::new();
        let publications = Publications::new(
            RedbPublicationStore::create(&publication_path).unwrap(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(fava_relays::Decline),
        );
        let read = fava.relay_read("wss://accept.example".parse().unwrap(), [Filter::new()]);
        let read_live = read.live();
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let req = connection.writes.recv().await.unwrap();
        let id = match &req.frame {
            fava_relays::OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id.clone(),
            frame => panic!("expected REQ, got {frame:?}"),
        };
        req.complete();
        let (entered, accepting) = oneshot::channel();
        let (release, unblocked) = std::sync::mpsc::channel();
        *pause.lock().unwrap() = Some(ReadPause {
            entered,
            release: unblocked,
        });
        let event = EventBuilder::new(Kind::TextNote, "real acceptance still in progress")
            .finalize(&keys)
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: id,
                event: event.clone(),
            }))
            .await
            .unwrap();
        accepting.await.unwrap();
        let (shutdown_started, mut shutdown_returned) = oneshot::channel();
        let shutdown_thread = std::thread::spawn(move || {
            let done = fava.shutdown();
            drop(fava);
            let _ = shutdown_started.send(done);
        });
        // Relay closure cancels the acceptance wrapper, but cannot stop the
        // already-entered store call. Events' transition gate waits for it.
        connection.closed.await.unwrap();
        assert!(matches!(
            shutdown_returned.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        assert!(RedbEventStore::open(&event_path).is_err());
        release.send(()).unwrap();
        shutdown_returned.await.unwrap().await;
        let store = RedbEventStore::open(&event_path).unwrap();
        let publications = RedbPublicationStore::open(&publication_path).unwrap();
        shutdown_thread.join().unwrap();
        assert!(read_live.is_closed());
        assert!(store.read().unwrap().record(&event.id).is_some());
        drop(store);
        drop(publications);
        std::fs::remove_file(event_path).unwrap();
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("running Redb acceptance was not included in shutdown");
}

struct HeldSigner {
    keys: Keys,
    entered: mpsc::UnboundedSender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    _drop_witness: oneshot::Sender<()>,
}
impl Signer for HeldSigner {
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }
    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.entered.send(()).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv()
            .map_err(|_| SignerError::new("test signer released"))?;
        self.keys
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

#[tokio::test]
async fn shutdown_waits_for_real_auth_job_and_reopens_redb_with_closed_views_retained() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let directory = std::env::temp_dir().join(format!(
            "fava-shutdown-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.redb");
        let publication_path = directory.join("publications.redb");
        let relay: RelayUrl = "wss://auth.example".parse().unwrap();
        let offline: RelayUrl = "wss://offline.example".parse().unwrap();
        let cached = EventBuilder::new(Kind::Metadata, "cached Alice")
            .custom_created_at(Timestamp::from_secs(100))
            .tag(Tag::parse(["expiration", "200"]).unwrap())
            .finalize(&keys)
            .unwrap();
        let (entered, mut signing) = mpsc::unbounded_channel();
        let (release, signer_release) = std::sync::mpsc::channel();
        let (signer_lifetime, mut signer_dropped) = oneshot::channel();
        let accounts = Accounts::new();
        accounts
            .add_signer(Arc::new(HeldSigner {
                keys: keys.clone(),
                entered,
                release: Mutex::new(signer_release),
                _drop_witness: signer_lifetime,
            }))
            .unwrap();
        let events = Events::with_clock(
            RedbEventStore::create(&event_path).unwrap(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        events.accept(cached.clone(), Some(relay.clone())).unwrap();
        let publications = Publications::with_clock(
            RedbPublicationStore::create(&publication_path).unwrap(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Allow(keys.public_key())),
        );
        fava.subscriptions()
            .install_routing(Routers::new().with(AppRelays::new([])));
        let subscription = fava
            .subscribe(Query::events([Filter::new()
                .kind(Kind::Metadata)
                .author(keys.public_key())]))
            .unwrap();
        let subscription_live = subscription.live();
        let result = subscription.snapshot();
        let payload = result.accepted().values()[0].value_arc();
        let read = fava.relay_read(relay, [Filter::new().kind(Kind::TextNote)]);
        let read_live = read.live();
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "held real AUTH job".into(),
            }))
            .await
            .unwrap();
        signing
            .recv()
            .await
            .expect("AUTH signing never reached the actual blocking closure");

        let publication = fava.to([offline]).publish(cached.clone()).unwrap();
        fava.publications().advance_event_acceptance();
        let held_connect = fixture.connects.recv().await.unwrap();
        let publication_state = publication.current().unwrap();
        let event_snapshot = fava.events().current().unwrap();
        // A Publication is deliberately an owner handle, not an immutable value.
        let retained_owner = publication.clone();
        let done = fava.shutdown();
        assert!(matches!(
            fava.accept(cached.clone(), None),
            Err(AcceptanceError::Closed)
        ));
        assert!(matches!(
            fava.publish(cached.clone()),
            Err(PublishError::Closed { .. })
        ));
        assert_eq!(publication.condition(), PublicationsCondition::Closed);
        drop(publication);
        drop(fava);
        tokio::pin!(done);
        assert!(
            matches!(
                done.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            ),
            "shutdown ignored a started blocking signing job"
        );
        release.send(()).unwrap();
        done.await;
        // Completion cannot release independent owner handles held by callers.
        assert!(RedbEventStore::open(&event_path).is_err());
        assert!(RedbPublicationStore::open(&publication_path).is_err());
        drop(retained_owner);

        // No scheduling gap: reopen directly after the explicit completion and
        // final independently retained owner release. Closed views remain held.
        let reopened_events = Events::with_clock(
            RedbEventStore::open(&event_path).unwrap(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let reopened = Publications::with_clock(
            RedbPublicationStore::open(&publication_path).unwrap(),
            Accounts::new(),
            reopened_events.clone(),
        )
        .unwrap();
        assert!(matches!(
            signer_dropped.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        assert!(connection.closed.try_recv().is_ok());
        drop(held_connect);
        assert!(subscription_live.is_closed());
        assert!(read_live.is_closed());
        let relay_snapshot = read.snapshot();
        assert_eq!(
            relay_snapshot.phase,
            RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
        );
        let recovered = reopened.current();
        let recovered_publication = recovered.publication(publication_state.id()).unwrap();
        assert_eq!(
            recovered_publication.deliveries().next().unwrap().state(),
            DeliveryState::Waiting
        );
        assert_eq!(
            recovered_publication.materialization().event_id(),
            publication_state.materialization().event_id()
        );
        assert!(
            reopened_events
                .current()
                .unwrap()
                .record(&cached.id)
                .is_some()
        );
        assert_eq!(payload.id, cached.id);
        assert!(event_snapshot.record(&cached.id).is_some());
        assert_eq!(
            subscription.snapshot().accepted().values()[0].value().id,
            cached.id
        );
        assert_eq!(result.accepted().values()[0].value().id, cached.id);
        let publications_done = reopened.shutdown();
        let events_done = reopened_events.shutdown();
        drop(reopened);
        drop(reopened_events);
        tokio::join!(publications_done, events_done);
        std::fs::remove_file(event_path).unwrap();
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("held-job shutdown and real Redb reopen did not finish");
}
