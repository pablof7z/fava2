use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use fava::Fava;
use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use fava_event_model::{EventRecord, ManualClock, Retention, Source, VerifiedEvent};
use fava_event_store::{EventStore, EventStoreError};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{AcceptError, Events};
use fava_publications::{
    MemoryPublicationStore, Publications, PublishError, PublishOptions, StoreCommit, StoreFailure,
};
use fava_publications_redb::RedbPublicationStore;
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, InboundFrame, OutboundFrame, channel_transport::ChannelTransport,
};
use fava_router_app::AppRelays;
use fava_routing::Routers;
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
    SignEvent, Tag, Timestamp, UnsignedEvent,
};
use tokio::sync::{mpsc, oneshot};

static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

fn fixed(relays: impl IntoIterator<Item = RelayUrl>) -> PublishOptions {
    PublishOptions {
        on_relays: relays.into_iter().collect(),
        routing: false,
        ..PublishOptions::default()
    }
}

fn event_owner() -> Events {
    let path = std::env::temp_dir().join(format!(
        "fava-shutdown-release-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    Events::new(
        SqliteEventStore::<fava_event_model::SystemClock>::create(path, Default::default())
            .unwrap(),
    )
}

fn remove_sqlite(path: &Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        let _ = std::fs::remove_file(sidecar);
    }
}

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
            let publications = Publications::new(store.clone(), accounts, event_owner()).unwrap();
            let publication = publications
                .publish(
                    EventBuilder::new(Kind::TextNote, "held publication signer"),
                    PublishOptions {
                        account: Some(keys.public_key()),
                        ..fixed([])
                    },
                )
                .unwrap();
            signing.recv().await.unwrap();
            let before = publication.current().unwrap();
            let failure = StoreFailure::new("preserved shutdown failure");
            if failed {
                store.push_outcome(StoreCommit::Indeterminate(failure.clone()));
                assert!(matches!(
                    publications.publish(
                        EventBuilder::new(Kind::TextNote, "indeterminate attempt")
                            .finalize(&keys)
                            .unwrap(),
                        fixed([])
                    ),
                    Err(PublishError::Indeterminate { .. })
                ));
            }
            let done = publications.shutdown();
            let after = publications.publish(
                EventBuilder::new(Kind::TextNote, "after shutdown")
                    .finalize(&keys)
                    .unwrap(),
                fixed([]),
            );
            if failed {
                assert!(
                    matches!(&after, Err(PublishError::Failed { error, .. }) if *error == failure),
                    "shutdown keeps the store failure"
                );
            } else {
                assert!(matches!(after, Err(PublishError::Closed { .. })));
            }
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
    inner: SqliteEventStore,
    next_read: Arc<Mutex<Option<ReadPause>>>,
}
impl EventStore for HeldReadStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        let pause = self.next_read.lock().unwrap().take();
        if let Some(pause) = pause {
            let _ = pause.entered.send(());
            let _ = pause.release.recv();
        }
        self.inner.has_event_id(id)
    }

    fn save(
        &self,
        events: &[VerifiedEvent],
        source: &Source,
    ) -> Result<Vec<Retention>, EventStoreError> {
        self.inner.save(events, source)
    }

    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        self.inner.query(filters, sources)
    }

    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError> {
        self.inner.count(filters, sources)
    }
}

#[tokio::test]
async fn cancelled_acceptance_wrapper_does_not_hide_a_running_sqlite_job() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let directory = std::env::temp_dir().join(format!(
            "fava-acceptance-shutdown-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.db");
        let publication_path = directory.join("publications.redb");
        let pause = Arc::new(Mutex::new(None));
        let events = Events::new(HeldReadStore {
            inner: SqliteEventStore::<fava_event_model::SystemClock>::create(
                &event_path,
                Default::default(),
            )
            .unwrap(),
            next_read: pause.clone(),
        });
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
            Arc::new(fava_relay::Decline),
        );
        let mut read = fava
            .relays()
            .relay("wss://accept.example".parse().unwrap())
            .req([Filter::new()]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let req = connection.writes.recv().await.unwrap();
        let id = match &req.frame {
            OutboundFrame::Req {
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
        release.send(()).unwrap();
        shutdown_returned.await.unwrap().await;
        let store: SqliteEventStore =
            SqliteEventStore::open(&event_path, Default::default()).unwrap();
        let publications = RedbPublicationStore::open(&publication_path).unwrap();
        shutdown_thread.join().unwrap();
        assert_eq!(read.next().await, None);
        assert!(
            store
                .query(&[Filter::new().id(event.id)], None)
                .unwrap()
                .iter()
                .any(|record| record.event().id == event.id)
        );
        drop(store);
        drop(publications);
        remove_sqlite(&event_path);
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("running SQLite acceptance was not included in shutdown");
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
async fn shutdown_waits_for_real_auth_job_and_reopens_sqlite_with_closed_views_retained() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let directory = std::env::temp_dir().join(format!(
            "fava-shutdown-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.db");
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
        let events = Events::new(
            SqliteEventStore::create(&event_path, ManualClock::new(Timestamp::from_secs(100)))
                .unwrap(),
        );
        events
            .accept([cached.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let events_for_closed_check = events.clone();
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
            Arc::new(Allow(keys.public_key())),
        )
        .routers(|_| Routers::new().with(AppRelays::new([])));
        let subscription = fava
            .subscribe(Filter::new().kind(Kind::Metadata).author(keys.public_key()))
            .unwrap();
        let results = subscription.live();
        let result = results.snapshot();
        let payload = result.events.values().next().unwrap().clone();
        let mut read = fava
            .relays()
            .relay(relay.clone())
            .req([Filter::new().kind(Kind::TextNote)]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let req = connection.writes.recv().await.unwrap();
        let OutboundFrame::Req {
            subscription_id, ..
        } = req.frame.clone()
        else {
            panic!("expected REQ");
        };
        req.complete();
        // The relay asks for AUTH; answering it starts the held signing job.
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "held real AUTH job".into(),
            }))
            .await
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Closed {
                subscription_id,
                message: "auth-required: members only".into(),
            }))
            .await
            .unwrap();
        signing
            .recv()
            .await
            .expect("AUTH signing never reached the actual blocking closure");

        let publication = fava
            .scoped(fava::Scope {
                sources: fava::Sources {
                    on_relays: Some(BTreeSet::from([offline])),
                    ..fava::Sources::default()
                },
                ..fava::Scope::default()
            })
            .unwrap()
            .publish(cached.clone())
            .unwrap();
        fava.publications().advance_event_acceptance();
        let held_connect = fixture.connects.recv().await.unwrap();
        let publication_state = publication.current().unwrap();
        // A Publication is deliberately an owner handle, not an immutable value.
        let retained_owner = publication.clone();
        let done = fava.shutdown();
        assert!(matches!(
            events_for_closed_check
                .accept([cached.clone()], Source::Local)
                .into_iter()
                .next()
                .unwrap(),
            Err(AcceptError::Closed)
        ));
        assert!(matches!(
            fava.publish(cached.clone()),
            Err(PublishError::Closed { .. })
        ));
        drop(publication);
        drop(events_for_closed_check);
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
        assert!(RedbPublicationStore::open(&publication_path).is_err());
        drop(retained_owner);

        // No scheduling gap: reopen directly after the explicit completion and
        // final independently retained owner release. Closed views remain held.
        let reopened_events = Events::new(
            SqliteEventStore::open(&event_path, ManualClock::new(Timestamp::from_secs(100)))
                .unwrap(),
        );
        let reopened = Publications::new(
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
        assert_eq!(read.next().await, None, "shutdown ended the REQ");
        let recovered = reopened.current();
        let recovered_publication = recovered.publication(publication_state.id()).unwrap();
        assert_eq!(recovered_publication.answer(&relay), None);
        assert_eq!(recovered_publication.event(), publication_state.event());
        assert!(
            reopened_events
                .watch(vec![Filter::new().id(cached.id)])
                .unwrap()
                .1
                .iter()
                .any(|record| record.event().id == cached.id)
        );
        assert_eq!(payload.id(), cached.id);
        assert!(
            results.snapshot().events.contains_key(&cached.id),
            "retained results stay readable after shutdown"
        );
        assert!(result.events.contains_key(&cached.id));
        let publications_done = reopened.shutdown();
        reopened_events.shutdown();
        drop(reopened);
        drop(reopened_events);
        publications_done.await;
        remove_sqlite(&event_path);
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("held-job shutdown and real SQLite reopen did not finish");
}
