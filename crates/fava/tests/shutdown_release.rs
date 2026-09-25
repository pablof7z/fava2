use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use fava::{Fava, Item, Subscription};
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
    SignEvent, Signature, Timestamp, UnsignedEvent,
};
use tokio::sync::{mpsc, oneshot};

static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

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

struct Unavailable(Keys);
impl Signer for Unavailable {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }
    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Unavailable
    }
    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        panic!("an unavailable signer must not be called")
    }
}

struct Available(Keys);
impl Signer for Available {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }
    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.0
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

async fn next_record(
    subscription: &mut Subscription,
    id: EventId,
    retained: EventId,
    predicate: impl Fn(&EventRecord) -> bool,
) -> EventRecord {
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            match subscription.next().await {
                Some(Item::Event(record)) if record.event().id == id && predicate(&record) => {
                    return record;
                }
                Some(Item::Removed(removed)) if removed == retained => {
                    panic!("event {retained} was removed during its publication lifecycle")
                }
                Some(_) => {}
                None => panic!("event observation closed"),
            }
        }
    })
    .await
    .expect("event observation did not report the expected lifecycle state")
}

async fn initial_level_ids(
    subscription: &mut Subscription,
    expected: &BTreeSet<EventId>,
) -> BTreeSet<EventId> {
    tokio::time::timeout(Duration::from_secs(1), async {
        let mut seen = BTreeSet::new();
        while seen.len() < expected.len() {
            match subscription.next().await {
                Some(Item::Event(record)) => {
                    assert!(
                        expected.contains(&record.event().id),
                        "unexpected event {} in restarted level",
                        record.event().id
                    );
                    seen.insert(record.event().id);
                }
                Some(Item::Removed(id)) => panic!("restarted event {id} was removed"),
                Some(_) => {}
                None => panic!("restarted event observation closed"),
            }
        }
        seen
    })
    .await
    .expect("restarted event observation did not yield its complete current level")
}

async fn next_barrier_preserving(
    subscription: &mut Subscription,
    barrier: EventId,
    retained: &BTreeSet<EventId>,
) {
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            match subscription.next().await {
                Some(Item::Event(record)) if record.event().id == barrier => return,
                Some(Item::Removed(id)) if retained.contains(&id) => {
                    panic!("restarted event {id} was removed before the later barrier")
                }
                Some(_) => {}
                None => panic!("restarted event observation closed"),
            }
        }
    })
    .await
    .expect("restarted event observation did not reach its later barrier")
}

#[tokio::test]
async fn zero_signature_publication_restarts_and_completes_on_one_event_level() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let directory = std::env::temp_dir().join(format!(
            "fava-one-event-restart-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.db");
        let publication_path = directory.join("publications.redb");
        let relay: RelayUrl = "wss://accepted.example".parse().unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());

        let accounts = Accounts::new();
        accounts
            .add_signer(Arc::new(Unavailable(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(
            SqliteEventStore::create(&event_path, ManualClock::new(Timestamp::from_secs(10)))
                .unwrap(),
        );
        let publications = Publications::new(
            RedbPublicationStore::create(&publication_path).unwrap(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, _fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts.clone(),
            events.clone(),
            publications,
            transport,
            Arc::new(fava_relay::Decline),
        );
        let publication = fava
            .publish(
                EventBuilder::new(Kind::TextNote, "retained through restart")
                    .custom_created_at(Timestamp::from_secs(10)),
            )
            .unwrap();
        let publication_id = publication.id();
        let zero = publication.current().unwrap().event().clone();
        assert_eq!(zero.sig, Signature::from_byte_array([0; 64]));
        assert!(
            events
                .watch(vec![filter.clone()])
                .unwrap()
                .1
                .is_empty()
        );
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 1);
        assert_eq!(
            fava.query(std::slice::from_ref(&filter)).unwrap()[0]
                .event()
                .id,
            zero.id
        );
        let watch = fava.watch(filter.clone()).unwrap();
        let subscription = fava.subscribe(filter.clone()).unwrap();
        assert!(watch.live().snapshot().events.contains_key(&zero.id));
        assert!(subscription.live().snapshot().events.contains_key(&zero.id));

        let done = fava.shutdown();
        drop(watch);
        drop(subscription);
        drop(publication);
        drop(fava);
        done.await;
        drop(events);
        drop(accounts);

        let reopened_accounts = Accounts::new();
        reopened_accounts
            .add_signer(Arc::new(Unavailable(keys.clone())))
            .unwrap();
        reopened_accounts.select_account(keys.public_key()).unwrap();
        let reopened_events = Events::new(
            SqliteEventStore::create(&event_path, ManualClock::new(Timestamp::from_secs(10)))
                .unwrap(),
        );
        let reopened_publications = Publications::new(
            RedbPublicationStore::open(&publication_path).unwrap(),
            reopened_accounts.clone(),
            reopened_events.clone(),
        )
        .unwrap();
        let (transport, _fixture) = ChannelTransport::new();
        let reopened = Fava::with_transport_and_authentication(
            reopened_accounts.clone(),
            reopened_events.clone(),
            reopened_publications,
            transport,
            Arc::new(fava_relay::Decline),
        );
        let publication = reopened.publication(publication_id).unwrap();
        assert_eq!(publication.current().unwrap().event(), &zero);
        assert!(
            reopened_events
                .watch(vec![filter.clone()])
                .unwrap()
                .1
                .is_empty(),
            "the restarted zero-signature record is retained only by Publications"
        );
        assert_eq!(reopened.count(std::slice::from_ref(&filter)).unwrap(), 1);
        assert_eq!(
            reopened.query(std::slice::from_ref(&filter)).unwrap()[0].event(),
            &zero
        );
        let mut watch = reopened.watch(filter.clone()).unwrap();
        let mut subscription = reopened.subscribe(filter.clone()).unwrap();
        for record in [
            next_record(&mut watch, zero.id, zero.id, |_| true).await,
            next_record(&mut subscription, zero.id, zero.id, |_| true).await,
        ] {
            assert_eq!(record.event().sig, Signature::from_byte_array([0; 64]));
        }

        reopened_accounts
            .replace_signer(Arc::new(Available(keys.clone())))
            .unwrap();
        let signed = tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let state = publication.current().unwrap();
                if state.event().verify_signature() {
                    break state.event().clone();
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("the restarted publication was not signed");
        assert_eq!(signed.id, zero.id);
        for record in [
            next_record(&mut watch, zero.id, zero.id, |record| {
                record.event().verify_signature()
            })
            .await,
            next_record(&mut subscription, zero.id, zero.id, |record| {
                record.event().verify_signature()
            })
            .await,
        ] {
            assert_eq!(record.event().id, zero.id);
        }

        reopened_events
            .accept([signed.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let accepted_now = reopened.query(std::slice::from_ref(&filter)).unwrap();
        assert_eq!(accepted_now.len(), 1);
        assert!(accepted_now[0].sources().contains(&Source::Local));
        assert!(
            accepted_now[0]
                .sources()
                .contains(&Source::Relay(relay.clone()))
        );
        let accepted = |record: &EventRecord| {
            record.sources().contains(&Source::Local)
                && record.sources().contains(&Source::Relay(relay.clone()))
        };
        for record in [
            next_record(&mut watch, zero.id, zero.id, accepted).await,
            next_record(&mut subscription, zero.id, zero.id, accepted).await,
        ] {
            assert!(record.sources().contains(&Source::Local));
            assert!(record.sources().contains(&Source::Relay(relay.clone())));
        }

        publication.stop().unwrap();
        assert!(
            publication.changed().await,
            "stop commits a retained owner edge"
        );
        assert!(publication.current().unwrap().is_terminal());
        let barrier = EventBuilder::new(Kind::TextNote, "post-stop level barrier")
            .custom_created_at(Timestamp::from_secs(11))
            .finalize(&keys)
            .unwrap();
        reopened_events
            .accept([barrier.clone()], Source::Local)
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        for record in [
            next_record(&mut watch, barrier.id, zero.id, |_| true).await,
            next_record(&mut subscription, barrier.id, zero.id, |_| true).await,
        ] {
            assert_eq!(record.event().id, barrier.id);
        }
        let retained = reopened.query(&[Filter::new().id(zero.id)]).unwrap();
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].event().id, zero.id);
        assert!(retained[0].sources().contains(&Source::Local));
        assert!(retained[0].sources().contains(&Source::Relay(relay)));
        assert!(watch.live().snapshot().events.contains_key(&zero.id));
        assert!(subscription.live().snapshot().events.contains_key(&zero.id));

        let done = reopened.shutdown();
        drop(watch);
        drop(subscription);
        drop(publication);
        drop(reopened);
        drop(reopened_accounts);
        drop(reopened_events);
        done.await;
        remove_sqlite(&event_path);
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("one event lifecycle did not survive restart");
}

#[tokio::test]
async fn restart_preserves_failed_accepted_and_stopped_publications_on_one_level() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let directory = std::env::temp_dir().join(format!(
            "fava-one-event-restart-matrix-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.db");
        let publication_path = directory.join("publications.redb");

        let accepted = EventBuilder::new(Kind::TextNote, "accepted before restart")
            .custom_created_at(Timestamp::from_secs(20))
            .finalize(&keys)
            .unwrap();
        let stopped = EventBuilder::new(Kind::TextNote, "stopped before restart")
            .custom_created_at(Timestamp::from_secs(21))
            .finalize(&keys)
            .unwrap();
        let valid_failed = EventBuilder::new(Kind::TextNote, "failed before restart")
            .custom_created_at(Timestamp::from_secs(22))
            .finalize(&keys)
            .unwrap();
        let failed = Event::new(
            valid_failed.id,
            valid_failed.pubkey,
            valid_failed.created_at,
            valid_failed.kind,
            valid_failed.tags.clone(),
            valid_failed.content.clone(),
            Signature::from_byte_array([1; 64]),
        );
        assert!(!failed.verify_signature());
        let retained_ids = BTreeSet::from([failed.id, accepted.id, stopped.id]);
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());

        let accounts = Accounts::new();
        let events = Events::new(
            SqliteEventStore::create(&event_path, ManualClock::new(Timestamp::from_secs(30)))
                .unwrap(),
        );
        let (accepted_watch, _) = events
            .watch(vec![Filter::new().ids([accepted.id, stopped.id])])
            .unwrap();
        let mut accepted_changes = accepted_watch.live().changes();
        let publications = Publications::new(
            RedbPublicationStore::create(&publication_path).unwrap(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, _fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts.clone(),
            events.clone(),
            publications,
            transport,
            Arc::new(fava_relay::Decline),
        );

        let failed_publication = fava.publish(failed.clone()).unwrap();
        let accepted_publication = fava.publish(accepted.clone()).unwrap();
        let stopped_publication = fava.publish(stopped.clone()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let state = failed_publication.current().unwrap();
                if state.error().is_some() {
                    break;
                }
                assert!(failed_publication.changed().await);
            }
        })
        .await
        .expect("invalid publication did not reach its failed level");
        tokio::time::timeout(Duration::from_secs(1), async {
            while ![accepted.id, stopped.id]
                .iter()
                .all(|id| accepted_watch.current().contains_key(id))
            {
                assert!(accepted_changes.changed().await.is_ok());
            }
        })
        .await
        .expect("valid publications did not enter accepted storage");
        stopped_publication.stop().unwrap();
        assert!(stopped_publication.current().unwrap().is_terminal());
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 3);

        let failed_id = failed_publication.id();
        let accepted_id = accepted_publication.id();
        let stopped_id = stopped_publication.id();
        let done = fava.shutdown();
        drop(accepted_watch);
        drop(failed_publication);
        drop(accepted_publication);
        drop(stopped_publication);
        drop(fava);
        done.await;
        drop(events);
        drop(accounts);

        let reopened_accounts = Accounts::new();
        let reopened_events = Events::new(
            SqliteEventStore::create(&event_path, ManualClock::new(Timestamp::from_secs(30)))
                .unwrap(),
        );
        let reopened_publications = Publications::new(
            RedbPublicationStore::open(&publication_path).unwrap(),
            reopened_accounts.clone(),
            reopened_events.clone(),
        )
        .unwrap();
        let (transport, _fixture) = ChannelTransport::new();
        let reopened = Fava::with_transport_and_authentication(
            reopened_accounts.clone(),
            reopened_events.clone(),
            reopened_publications,
            transport,
            Arc::new(fava_relay::Decline),
        );

        let failed_publication = reopened.publication(failed_id).unwrap();
        let accepted_publication = reopened.publication(accepted_id).unwrap();
        let stopped_publication = reopened.publication(stopped_id).unwrap();
        assert_eq!(failed_publication.current().unwrap().event(), &failed);
        assert!(failed_publication.current().unwrap().error().is_some());
        assert_eq!(accepted_publication.current().unwrap().event(), &accepted);
        assert!(accepted_publication.current().unwrap().error().is_none());
        assert!(!accepted_publication.current().unwrap().is_terminal());
        assert_eq!(stopped_publication.current().unwrap().event(), &stopped);
        assert!(stopped_publication.current().unwrap().is_terminal());
        let (_accepted_watch, accepted_records) = reopened_events
            .watch(vec![filter.clone()])
            .unwrap();
        assert_eq!(accepted_records.len(), 2);
        assert!(
            accepted_records
                .iter()
                .all(|record| record.event().id != failed.id)
        );
        assert_eq!(reopened.count(std::slice::from_ref(&filter)).unwrap(), 3);
        assert_eq!(
            reopened
                .query(std::slice::from_ref(&filter))
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<BTreeSet<_>>(),
            retained_ids
        );
        let mut watch = reopened.watch(filter.clone()).unwrap();
        let mut subscription = reopened.subscribe(filter.clone()).unwrap();
        assert_eq!(
            initial_level_ids(&mut watch, &retained_ids).await,
            retained_ids
        );
        assert_eq!(
            initial_level_ids(&mut subscription, &retained_ids).await,
            retained_ids
        );

        let barrier = EventBuilder::new(Kind::TextNote, "after restart matrix")
            .custom_created_at(Timestamp::from_secs(31))
            .finalize(&keys)
            .unwrap();
        reopened.accept(barrier.clone()).unwrap();
        next_barrier_preserving(&mut watch, barrier.id, &retained_ids).await;
        next_barrier_preserving(&mut subscription, barrier.id, &retained_ids).await;

        let done = reopened.shutdown();
        drop(watch);
        drop(subscription);
        drop(failed_publication);
        drop(accepted_publication);
        drop(stopped_publication);
        drop(reopened);
        drop(reopened_accounts);
        drop(reopened_events);
        done.await;
        remove_sqlite(&event_path);
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("failed, accepted, and stopped restart matrix did not complete");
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
                        ..PublishOptions::default()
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
                        PublishOptions::default()
                    ),
                    Err(PublishError::Indeterminate { .. })
                ));
            }
            let done = publications.shutdown();
            let after = publications.publish(
                EventBuilder::new(Kind::TextNote, "after shutdown")
                    .finalize(&keys)
                    .unwrap(),
                PublishOptions::default(),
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
        let read = fava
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
            SqliteEventStore::create(&event_path, Default::default()).unwrap();
        let publications = RedbPublicationStore::open(&publication_path).unwrap();
        shutdown_thread.join().unwrap();
        assert!(read.state().is_closed());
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
        drop(subscription);
        let read = fava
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
            SqliteEventStore::create(&event_path, ManualClock::new(Timestamp::from_secs(100)))
                .unwrap(),
        );
        let reopened_accounts = Accounts::new();
        let reopened = Publications::new(
            RedbPublicationStore::open(&publication_path).unwrap(),
            reopened_accounts.clone(),
            reopened_events.clone(),
        )
        .unwrap();
        let (reopened_transport, _reopened_fixture) = ChannelTransport::new();
        let reopened_fava = Fava::with_transport_and_authentication(
            reopened_accounts,
            reopened_events.clone(),
            reopened.clone(),
            reopened_transport,
            Arc::new(Allow(keys.public_key())),
        );
        assert!(matches!(
            signer_dropped.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        assert!(connection.closed.try_recv().is_ok());
        drop(held_connect);
        assert!(read.state().is_closed(), "shutdown ended the REQ");
        let recovered = reopened.current();
        let recovered_publication = recovered.publication(publication_state.id()).unwrap();
        assert_eq!(recovered_publication.answer(&relay), None);
        assert_eq!(recovered_publication.event(), publication_state.event());
        let recovered_records = reopened_fava
            .query(&[Filter::new().id(recovered_publication.event().id)])
            .unwrap();
        assert_eq!(recovered_records.len(), 1);
        assert!(recovered_records[0].sources().contains(&Source::Local));
        let recovered_watch = reopened_fava
            .watch(Filter::new().id(recovered_publication.event().id))
            .unwrap();
        assert!(
            recovered_watch
                .live()
                .snapshot()
                .events
                .contains_key(&recovered_publication.event().id)
        );
        assert!(
            reopened_events
                .watch(vec![Filter::new().id(cached.id)])
                .unwrap()
                .1
                .iter()
                .any(|record| record.event().id == cached.id)
        );
        assert_eq!(payload.event().id, cached.id);
        assert!(
            results.snapshot().events.contains_key(&cached.id),
            "retained results stay readable after shutdown"
        );
        assert!(result.events.contains_key(&cached.id));
        let reopened_done = reopened_fava.shutdown();
        drop(recovered_watch);
        drop(reopened_fava);
        drop(reopened);
        drop(reopened_events);
        reopened_done.await;
        remove_sqlite(&event_path);
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("held-job shutdown and real SQLite reopen did not finish");
}

#[tokio::test]
async fn shutdown_releases_a_real_outbox_routers_held_watch_and_live_lookup() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let keys = Keys::generate();
        let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
        let directory = std::env::temp_dir().join(format!(
            "fava-outbox-shutdown-{}-{}",
            std::process::id(),
            keys.public_key()
        ));
        std::fs::create_dir(&directory).unwrap();
        let event_path = directory.join("events.db");
        let publication_path = directory.join("publications.redb");

        let accounts = Accounts::new();
        let events = Events::new(
            SqliteEventStore::<fava_event_model::SystemClock>::create(
                &event_path,
                Default::default(),
            )
            .unwrap(),
        );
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
        )
        .routers(|fava| {
            Routers::new().with(fava_router_outbox::Outbox::new(fava, [indexer.clone()]).unwrap())
        });

        // A publication for an unknown author routes through Outbox: `held`
        // is already live (opens no REQ of its own), and this opens the one
        // live lookup subscription on the indexer.
        let publication = fava
            .publish(
                EventBuilder::new(Kind::TextNote, "routed")
                    .finalize(&keys)
                    .unwrap(),
            )
            .unwrap();
        let attempt = fixture.connects.recv().await.unwrap();
        assert_eq!(attempt.relay, indexer);
        let mut connection = attempt.succeed();
        let write = connection.writes.recv().await.unwrap();
        write.complete();

        let done = fava.shutdown();
        drop(publication);
        drop(fava);
        tokio::time::timeout(Duration::from_secs(2), done)
            .await
            .expect("shutdown did not release the router within a bounded wait");

        assert!(
            connection.closed.try_recv().is_ok(),
            "the lookup's indexer connection closed"
        );
        assert!(
            RedbPublicationStore::open(&publication_path).is_ok(),
            "shutdown released the publication store for reopening"
        );
        let reopened = SqliteEventStore::<fava_event_model::SystemClock>::create(
            &event_path,
            Default::default(),
        );
        assert!(
            reopened.is_ok(),
            "shutdown released the event store for reopening"
        );
        drop(reopened);
        remove_sqlite(&event_path);
        std::fs::remove_file(publication_path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    })
    .await
    .expect("outbox shutdown did not release held, its lookup and its handles");
}
