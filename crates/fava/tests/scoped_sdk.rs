use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, ObservationChange, Scope, Scoped, Sources, Subscription, Update};
use fava_event_model::{CoordinateState, EventChange, EventWithRelays};
use fava_event_store::{EventStore, StoreBackend};
use fava_primitives::{Event, EventBuilder, matches_filter};
use fava_publications::{PublicationRecord, PublicationStore, RelayAnswer, StoreFailure};
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_test_support::TestAccount;
use nostr::prelude::{Coordinate, EventId, Filter, Kind, PublicKey, RelayUrl};
use tokio::sync::{mpsc, oneshot};

struct CollectedEvents {
    _subscription: Subscription,
    events: fava_live::Live<Arc<[Arc<Event>]>>,
}

fn collect_events(scope: &Scoped, filter: Filter) -> CollectedEvents {
    let selected = Arc::new(Mutex::new(BTreeMap::<EventId, Arc<Event>>::new()));
    let revision = fava_live::Value::new(0_u64);
    let current = Arc::clone(&selected);
    let events = revision.live().map(move |_| {
        let mut events: Vec<_> = current.lock().unwrap().values().cloned().collect();
        events.sort_by_key(|event| (std::cmp::Reverse(event.created_at), event.id));
        Arc::from(events)
    });
    let subscription = scope.subscribe(
        filter,
        Arc::new(move |change| {
            {
                let mut events = selected.lock().unwrap();
                match change {
                    ObservationChange::AddedOrUpdated(event) => {
                        events.insert(event.id, event);
                    }
                    ObservationChange::Removed(id) => {
                        events.remove(&id);
                    }
                }
            }
            revision.set(revision.snapshot().wrapping_add(1)).unwrap();
        }),
    );
    CollectedEvents {
        _subscription: subscription,
        events,
    }
}

#[derive(Clone, Default)]
struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

impl PublicationStore for MemoryStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        let mut records = self.0.lock().unwrap();
        records.retain(|record| record.id != publication.id);
        records.push(publication.clone());
        Ok(())
    }
}

#[derive(Clone, Default)]
struct MemoryCache(Arc<Mutex<BTreeMap<EventId, EventWithRelays>>>);

impl StoreBackend for MemoryCache {
    type Error = std::convert::Infallible;

    fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
        let mut held = self.0.lock().unwrap();
        if let Some(record) = &change.event {
            held.insert(record.id(), record.clone());
        }
        for id in &change.deletes {
            held.remove(id);
        }
        Ok(())
    }

    fn stop(&self, stopped: &Event, _: Option<&EventWithRelays>) -> Result<(), Self::Error> {
        self.0.lock().unwrap().remove(&stopped.id);
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventWithRelays>, Self::Error> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .values()
            .filter(|record| {
                filters
                    .iter()
                    .any(|filter| matches_filter(&record.event, filter))
            })
            .cloned()
            .collect())
    }

    fn latest(&self, _: &Coordinate) -> Result<CoordinateState, Self::Error> {
        Ok(CoordinateState::default())
    }
    fn is_deleted(&self, _: &EventId, _: &PublicKey) -> Result<bool, Self::Error> {
        Ok(false)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        Ok(self.0.lock().unwrap().contains_key(id))
    }
}

#[derive(Clone)]
struct TestTransport {
    connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
}

impl Transport for TestTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let connects = self.connects.clone();
        Box::pin(async move {
            let (session, received) = oneshot::channel();
            connects
                .send(session)
                .map_err(|_| TransportError::new("test transport stopped"))?;
            received
                .await
                .map_err(|_| TransportError::new("test connection refused"))
        })
    }

    fn document(
        &self,
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("test transport has no document")) })
    }
}

struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

impl TransportWriter for TestWriter {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(frame);
        Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
    }
}

#[tokio::test]
async fn scoped_and_default_sdk_path_signs_publishes_observes_and_reopens() {
    let store = MemoryStore::default();
    let cache_backend = MemoryCache::default();
    let cache = EventStore::new(cache_backend.clone());
    let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
    let fava = Fava::new(
        store.clone(),
        Arc::new(cache.clone()),
        Arc::new(TestTransport { connects }),
    )
    .unwrap();
    let signer = TestAccount::new("alice");
    let account = signer.public_key();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();

    fava.accounts().add_signer(signer.signer());
    fava.apply(Scope {
        account: Update::set(Some(account)),
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
            ..Default::default()
        },
    });

    let filter = Filter::new().kind(Kind::TextNote).author(account);
    let cache_filter = Filter::new().kind(Kind::Metadata);
    let bob = TestAccount::new("bob");
    let cached = Arc::new(
        bob.sign(EventBuilder::new(Kind::Metadata, "cached").finalize(bob.public_key()))
            .await,
    );
    cache_backend
        .write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::clone(&cached),
                relays: Default::default(),
            }),
            ..Default::default()
        })
        .unwrap();
    let subscription = collect_events(&fava.default(), filter.clone());
    let records = subscription.events.clone();
    let mut changes = records.changes();
    let signed = fava
        .default()
        .sign(EventBuilder::new(Kind::TextNote, "assembled").finalize(account))
        .await
        .unwrap();
    let event = signed.clone();
    let id = fava
        .scoped(Scope {
            sources: Sources {
                ..Default::default()
            },
            ..Default::default()
        })
        .publish(Arc::new(event))
        .unwrap();

    let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
        .await
        .unwrap()
        .unwrap();
    let (written, mut outbound) = mpsc::unbounded_channel();
    let (incoming, received) = mpsc::channel(1);
    assert!(
        session
            .send(TransportSession {
                writer: Arc::new(TestWriter(written)),
                incoming: received,
            })
            .is_ok()
    );
    let mut requested = false;
    let mut sent = None;
    while !requested || sent.is_none() {
        match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req { .. } => requested = true,
            OutboundFrame::Event(event) => sent = Some(event),
            frame => panic!("scoped relay wrote {frame:?}"),
        }
    }
    let sent = sent.unwrap();
    assert_eq!(sent, signed);
    incoming
        .send(Ok(InboundFrame::Ok {
            event_id: signed.id,
            accepted: true,
            message: Some("accepted".into()),
        }))
        .await
        .unwrap();

    let accepted = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let publication = fava
                .default()
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .clone();
            if matches!(
                publication.answers.get(&relay),
                Some(RelayAnswer::Accepted { .. })
            ) {
                return publication;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(accepted.accepted_relays().contains(&relay));
    tokio::time::timeout(Duration::from_secs(1), async {
        while !cache_backend.contains(&signed.id).unwrap() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let visible = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let records = fava.default().query(std::slice::from_ref(&filter));
            if matches!(
                records.as_slice(),
                [event] if event.id == signed.id && event.sig.is_some()
            ) {
                return records;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    changes.changed().await.unwrap();
    assert_eq!(records.snapshot().as_ref().to_vec(), visible);

    drop(subscription);
    drop(fava);
    let reopened = Fava::new(
        store.clone(),
        Arc::new(cache),
        Arc::new(TestTransport {
            connects: mpsc::unbounded_channel().0,
        }),
    )
    .unwrap();
    let reopened_publication = reopened
        .default()
        .publication(id)
        .unwrap()
        .snapshot()
        .record
        .clone();
    assert_eq!(reopened_publication, accepted);
    let reopened_records = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let records = reopened.default().query(std::slice::from_ref(&filter));
            if !records.is_empty() {
                return records;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(reopened_records, visible);
    assert_eq!(
        reopened
            .default()
            .query(std::slice::from_ref(&cache_filter)),
        vec![Arc::clone(&cached)]
    );
    assert!(
        reopened
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                    ..Default::default()
                },
                ..Default::default()
            })
            .query(&[cache_filter])
            .is_empty()
    );
}

async fn wait_for<T>(mut read: impl FnMut() -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(value) = read() {
                return value;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("owner made progress")
}

type AwaitingSession = mpsc::UnboundedReceiver<oneshot::Sender<TransportSession>>;

fn persisted_app(
    root: &std::path::Path,
    account: &TestAccount,
    relay: &RelayUrl,
) -> (
    Fava,
    fava_event_store_sqlite::SqliteStoreBackend,
    AwaitingSession,
) {
    let backend =
        fava_event_store_sqlite::SqliteStoreBackend::open(root.join("events.db")).unwrap();
    let (connects, sessions) = mpsc::unbounded_channel();
    let fava = Fava::new(
        fava_publications_store_json::JsonPublicationStore::new(root.join("publications")),
        Arc::new(EventStore::new(backend.clone())),
        Arc::new(TestTransport { connects }),
    )
    .unwrap();
    fava.accounts().add_signer(account.signer());
    fava.accounts()
        .select_account(account.public_key())
        .unwrap();
    fava.apply(Scope {
        account: Update::set(Some(account.public_key())),
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
            ..Default::default()
        },
    });
    (fava, backend, sessions)
}

async fn connect(
    sessions: &mut AwaitingSession,
) -> (
    mpsc::Sender<Result<InboundFrame, TransportError>>,
    mpsc::UnboundedReceiver<OutboundFrame>,
) {
    let session = tokio::time::timeout(Duration::from_secs(3), sessions.recv())
        .await
        .unwrap()
        .unwrap();
    let (written, outbound) = mpsc::unbounded_channel();
    let (incoming, received) = mpsc::channel(16);
    assert!(
        session
            .send(TransportSession {
                writer: Arc::new(TestWriter(written)),
                incoming: received
            })
            .is_ok()
    );
    (incoming, outbound)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn alice_profile_survives_two_offline_restarts_then_delivers_without_regression() {
    use fava_publications_store_json::JsonPublicationStore;
    use nostr::prelude::Timestamp;

    let root = std::env::temp_dir().join(format!(
        "fava-profile-lifecycle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let alice = TestAccount::new("alice");
    let relay = RelayUrl::parse("wss://relay1.example").unwrap();
    let filter = Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key());
    let profile = |at, name| {
        alice.sign(
            EventBuilder::new(Kind::Metadata, name)
                .created_at(Timestamp::from_secs(at))
                .finalize(alice.public_key()),
        )
    };
    // Signing needs a runtime; the app's own runtimes below are separate, one per process life.
    let (a, b, c) = runtime().block_on(async {
        let a = profile(100, "A").await;
        // The other device produces B while this app is shut down; this app only sees it on reconnect.
        let b = profile(200, "B").await;
        let c = profile(300, "C").await;
        (a, b, c)
    });

    // Separate runtimes model process shutdown: transient sends/tasks do not survive each restart.
    runtime().block_on(async {
        let (fava, disk, mut sessions) = persisted_app(&root, &alice, &relay);
        let narrow = collect_events(&fava.default(), filter.clone());
        let broad = collect_events(&fava.default(), Filter::new().kind(Kind::Metadata));
        let mut narrow_records = narrow.events.clone();
        let mut broad_records = broad.events.clone();
        let publication = fava.default().publish(Arc::new(a.clone())).unwrap();
        let (incoming, mut outbound) = connect(&mut sessions).await;
        loop {
            if let OutboundFrame::Event(event) = outbound.recv().await.unwrap() {
                assert_eq!(event.id, a.id);
                break;
            }
        }
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: a.id,
                accepted: true,
                message: Some("accepted A".into()),
            }))
            .await
            .unwrap();
        wait_for(|| {
            fava.default().publication(publication).filter(|p| {
                matches!(
                    p.snapshot().record.answers.get(&relay),
                    Some(RelayAnswer::Accepted { .. })
                )
            })
        })
        .await;
        wait_for(|| {
            disk.read(std::slice::from_ref(&filter))
                .unwrap()
                .into_iter()
                .find(|r| r.id() == a.id && r.relays.contains(&relay))
        })
        .await;
        // The exclusive-scoped observations show A once the relay has accepted it.
        tokio::time::timeout(Duration::from_secs(3), narrow_records.changed())
            .await
            .unwrap()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), broad_records.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(narrow_records.snapshot()[0].id, a.id);
        assert_eq!(broad_records.snapshot()[0].id, a.id);
    });

    let c_publication = runtime().block_on(async {
        let (fava, disk, _offline_sessions) = persisted_app(&root, &alice, &relay);
        assert_eq!(
            fava.default().query(std::slice::from_ref(&filter))[0].id,
            a.id
        );
        let view = collect_events(&fava.default(), filter.clone());
        let broad = collect_events(&fava.default(), Filter::new().kind(Kind::Metadata));
        let view_records = view.events.clone();
        let broad_records = broad.events.clone();
        // Keep signing unavailable until the worker has reported the unsigned arrival.
        fava.accounts().remove_account(alice.public_key()).unwrap();
        let mut unsigned = c.clone();
        unsigned.sig = None;
        let publication = fava.default().publish(Arc::new(unsigned)).unwrap();
        // No relay has accepted or shown C, so the exclusive-scoped observations do not show it.
        // The cache holds it: an unscoped read sees it.
        wait_for(|| {
            disk.read(&[Filter::new().id(c.id)])
                .unwrap()
                .into_iter()
                .next()
        })
        .await;
        assert!(view_records.snapshot().iter().all(|event| event.id != c.id));
        assert!(
            broad_records
                .snapshot()
                .iter()
                .all(|event| event.id != c.id)
        );
        assert_eq!(
            fava.default()
                .publication(publication)
                .unwrap()
                .snapshot()
                .record
                .targets,
            BTreeSet::from([relay.clone()])
        );
        let saved = JsonPublicationStore::new(root.join("publications"))
            .load()
            .unwrap();
        assert!(
            saved
                .iter()
                .any(|p| { p.id == publication && p.event.id == c.id && p.answers.is_empty() })
        );
        fava.accounts().add_signer(alice.signer());
        fava.accounts().select_account(alice.public_key()).unwrap();
        // Signing succeeds offline; wait for its actual durable updates before the second restart.
        wait_for(|| {
            JsonPublicationStore::new(root.join("publications"))
                .load()
                .unwrap()
                .into_iter()
                .find(|p| p.id == publication && p.event.sig.is_some())
        })
        .await;
        wait_for(|| {
            disk.read(std::slice::from_ref(&filter))
                .unwrap()
                .into_iter()
                .find(|r| r.id() == c.id && r.event.sig.is_some())
        })
        .await;
        assert!(
            fava.default()
                .publication(publication)
                .unwrap()
                .snapshot()
                .record
                .answers
                .is_empty()
        );
        publication
    });

    runtime().block_on(async {
        let (fava, disk, mut sessions) = persisted_app(&root, &alice, &relay);
        let view = collect_events(&fava.default(), filter.clone());
        let broad = collect_events(&fava.default(), Filter::new().kind(Kind::Metadata));
        let mut broad_records = broad.events.clone();
        let exact_a = collect_events(&fava.default(), Filter::new().id(a.id));
        let exact_b = collect_events(&fava.default(), Filter::new().id(b.id));
        // C is the cache's current version but no relay has accepted or shown it.
        assert!(view.events.snapshot().is_empty());
        assert!(
            fava.default()
                .publication(c_publication)
                .unwrap()
                .snapshot()
                .record
                .answers
                .is_empty()
        );
        assert_eq!(exact_a.events.snapshot()[0].id, a.id);
        assert_eq!(broad.events.snapshot(), view.events.snapshot());
        let pinned_revision = exact_a.events.capture().revision();
        let (incoming, mut outbound) = connect(&mut sessions).await;
        let mut request = None;
        let mut sent_c = false;
        while request.is_none() || !sent_c {
            match tokio::time::timeout(Duration::from_secs(3), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Event(event) => {
                    assert_eq!(event.id, c.id, "completed A must not be resent");
                    sent_c = true;
                }
                OutboundFrame::Req {
                    subscription_id,
                    filters,
                } if filters.iter().any(|f| matches_filter(&b, f)) => {
                    request = Some(subscription_id)
                }
                _ => {}
            }
        }
        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: request.unwrap(),
                event: b.clone(),
            }))
            .await
            .unwrap();
        wait_for(|| {
            exact_b
                .events
                .snapshot()
                .iter()
                .find(|r| r.id == b.id)
                .cloned()
        })
        .await;
        assert!(
            view.events.snapshot().is_empty(),
            "remote B is older than offline C, which no relay has accepted yet"
        );
        assert!(
            fava.default()
                .publication(c_publication)
                .unwrap()
                .snapshot()
                .record
                .answers
                .is_empty()
        );
        assert_eq!(exact_a.events.capture().revision(), pinned_revision);
        assert_eq!(broad.events.snapshot(), view.events.snapshot());
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: c.id,
                accepted: true,
                message: Some("accepted C".into()),
            }))
            .await
            .unwrap();
        wait_for(|| {
            fava.default().publication(c_publication).filter(|p| {
                matches!(
                    p.snapshot().record.answers.get(&relay),
                    Some(RelayAnswer::Accepted { .. })
                )
            })
        })
        .await;
        wait_for(|| {
            disk.read(std::slice::from_ref(&filter))
                .unwrap()
                .into_iter()
                .find(|r| r.id() == c.id && r.relays.contains(&relay))
        })
        .await;
        // The relay accepting C admits it to the exclusive-scoped observations.
        wait_for(|| Some(view.events.snapshot()).filter(|events| events.len() == 1)).await;
        assert_eq!(view.events.snapshot()[0].id, c.id);
        let expected = view.events.snapshot();
        tokio::time::timeout(Duration::from_secs(3), async {
            while broad_records.snapshot() != expected {
                broad_records.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(broad_records.snapshot()[0], expected[0]);
        assert_eq!(exact_a.events.snapshot()[0].id, a.id);
    });
    std::fs::remove_dir_all(root).unwrap();
}
