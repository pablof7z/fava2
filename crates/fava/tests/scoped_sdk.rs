use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Scope, Scoped, SignError, Signer, SignerError, Subscription};
use fava_event_builder::{Draft, EventBuilder};
use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventWithRelays, deletion_targets,
};
use fava_event_store::{EventStore, StoreBackend};
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, Kind, PublicKey, RelayUrl, matches_filter,
};
use fava_publications::{PublicationRecord, PublicationStore, RelayAnswer, StoreFailure};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_test_support::TestAccount;
use tokio::sync::{mpsc, oneshot};

struct CollectedEvents {
    _subscription: Subscription,
    events: fava_live::Live<Arc<[Arc<Event>]>>,
}

type Selected = Arc<Mutex<BTreeMap<EventId, Arc<Event>>>>;

fn collect_events(scope: &Scoped, filter: FilterSnapshot) -> CollectedEvents {
    collect_events_with(scope, filter, |builder, _| builder)
}

/// Collects the events of `filter`; `configure` adds hooks to the builder, given what was
/// collected so far.
fn collect_events_with(
    scope: &Scoped,
    filter: FilterSnapshot,
    configure: impl FnOnce(fava::SubscribeBuilder, Selected) -> fava::SubscribeBuilder,
) -> CollectedEvents {
    let selected = Selected::default();
    let revision = fava_live::Value::new(0_u64);
    let current = Arc::clone(&selected);
    let events = revision.live().map(move |_| {
        let mut events: Vec<_> = current.lock().unwrap().values().cloned().collect();
        events.sort_by_key(|event| (std::cmp::Reverse(event.created_at), event.id));
        Arc::from(events)
    });
    let collecting = Arc::clone(&selected);
    let builder = scope.subscribe(filter).on_change(move |change| {
        {
            let mut events = collecting.lock().unwrap();
            for id in change.removed {
                events.remove(&id);
            }
            for event in change.added_or_updated {
                events.insert(event.id, event);
            }
        }
        revision.set(revision.snapshot().wrapping_add(1)).unwrap();
    });
    let subscription = configure(builder, selected).start();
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
struct MemoryCache(
    Arc<Mutex<BTreeMap<EventId, EventWithRelays>>>,
    Arc<Mutex<BTreeSet<(EventId, PublicKey)>>>,
);

impl StoreBackend for MemoryCache {
    type Error = std::convert::Infallible;

    fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
        let mut held = self.0.lock().unwrap();
        if let Some(record) = &change.event {
            held.insert(record.id(), record.clone());
            // A deletion's markers outlive the events it names.
            for target in deletion_targets(&record.event) {
                if let DeletionTarget::Id { id, author } = target {
                    self.1.lock().unwrap().insert((id, author));
                }
            }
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

    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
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
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        Ok(self.1.lock().unwrap().contains(&(*id, *author)))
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

struct TestWriter(mpsc::UnboundedSender<ClientMessage>);

impl TransportWriter for TestWriter {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(message);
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
        [],
    )
    .unwrap();
    let signer = TestAccount::new("alice");
    let account = signer.public_key();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();

    fava.apply(
        Scope::new()
            .with_signer(signer.signer())
            .with_exclusive_relays([relay.clone()]),
    );

    let filter = FilterSnapshot::new().kind(Kind::TEXT_NOTE).author(account);
    let cache_filter = FilterSnapshot::new().kind(Kind::METADATA);
    let bob = TestAccount::new("bob");
    let cached = Arc::new(
        bob.sign(
            EventBuilder::new()
                .kind(Kind::METADATA)
                .set_content("cached")
                .finalize(bob.public_key())
                .unwrap(),
        )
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
        .sign(
            EventBuilder::new()
                .kind(Kind::TEXT_NOTE)
                .set_content("assembled")
                .finalize(account)
                .unwrap(),
        )
        .await
        .unwrap();
    let event = signed.clone();
    let id = fava.scoped(Scope::new()).publish(Arc::new(event)).unwrap();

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
            ClientMessage::Req { .. } => requested = true,
            ClientMessage::Event(event) => sent = Some(event),
            message => panic!("scoped relay wrote {message:?}"),
        }
    }
    let sent = sent.unwrap();
    assert_eq!(sent, signed);
    incoming
        .send(Ok(RelayMessage::Ok {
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
    tokio::time::timeout(Duration::from_secs(1), async {
        while cache_backend
            .read(&[FilterSnapshot::new().id(signed.id)])
            .unwrap()
            .is_empty()
        {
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
        [],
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

/// One process life over `root`: `signer` is the default signer and the one restored
/// publications sign with.
fn persisted_app(
    root: &std::path::Path,
    signer: Arc<dyn Signer>,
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
        [Arc::clone(&signer)],
    )
    .unwrap();
    fava.apply(
        Scope::new()
            .with_signer(signer)
            .with_exclusive_relays([relay.clone()]),
    );
    (fava, backend, sessions)
}

async fn connect(
    sessions: &mut AwaitingSession,
) -> (
    mpsc::Sender<Result<RelayMessage, TransportError>>,
    mpsc::UnboundedReceiver<ClientMessage>,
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
fn a_publication_survives_two_offline_restarts_then_delivers_over_the_transport() {
    use fava_primitives::Timestamp;
    use fava_publications_store_json::JsonPublicationStore;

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
    let filter = FilterSnapshot::new()
        .kind(Kind::METADATA)
        .author(alice.public_key());
    let profile = |at, name| {
        alice.sign(
            EventBuilder::new()
                .kind(Kind::METADATA)
                .set_content(name)
                .created_at(Timestamp::from_secs(at))
                .finalize(alice.public_key())
                .unwrap(),
        )
    };
    // Signing needs a runtime; the app's own runtimes below are separate, one per process life.
    let (a, c) = runtime().block_on(async {
        let a = profile(100, "A").await;
        let c = profile(300, "C").await;
        (a, c)
    });

    // Separate runtimes model process shutdown: transient sends/tasks do not survive each restart.
    runtime().block_on(async {
        let (fava, disk, mut sessions) = persisted_app(&root, alice.signer(), &relay);
        let publication = fava.default().publish(Arc::new(a.clone())).unwrap();
        let (incoming, mut outbound) = connect(&mut sessions).await;
        loop {
            if let ClientMessage::Event(event) = outbound.recv().await.unwrap() {
                assert_eq!(event.id, a.id);
                break;
            }
        }
        incoming
            .send(Ok(RelayMessage::Ok {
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
    });

    let c_publication = runtime().block_on(async {
        let (gate_open, gate) = tokio::sync::watch::channel(false);
        let gated = Arc::new(GatedSigner {
            inner: alice.signer(),
            gate,
        });
        let (fava, disk, _offline_sessions) = persisted_app(&root, gated, &relay);
        assert_eq!(
            fava.default().query(std::slice::from_ref(&filter))[0].id,
            a.id
        );
        // The signer stays offline until the worker has reported the unsigned arrival.
        let mut unsigned = c.clone();
        unsigned.sig = None;
        let publication = fava.default().publish(Arc::new(unsigned)).unwrap();
        wait_for(|| {
            disk.read(&[FilterSnapshot::new().id(c.id)])
                .unwrap()
                .into_iter()
                .next()
        })
        .await;
        gate_open.send(true).unwrap();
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
        let (fava, disk, mut sessions) = persisted_app(&root, alice.signer(), &relay);
        // The publication survives the restart and its delivery resumes over the transport.
        assert!(
            fava.default()
                .publication(c_publication)
                .unwrap()
                .snapshot()
                .record
                .answers
                .is_empty()
        );
        let (incoming, mut outbound) = connect(&mut sessions).await;
        loop {
            if let ClientMessage::Event(event) =
                tokio::time::timeout(Duration::from_secs(3), outbound.recv())
                    .await
                    .unwrap()
                    .unwrap()
            {
                assert_eq!(event.id, c.id);
                break;
            }
        }
        incoming
            .send(Ok(RelayMessage::Ok {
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
    });
    std::fs::remove_dir_all(root).unwrap();
}

fn app() -> Fava {
    let (connects, _) = mpsc::unbounded_channel();
    Fava::new(
        MemoryStore::default(),
        Arc::new(EventStore::new(MemoryCache::default())),
        Arc::new(TestTransport { connects }),
        [],
    )
    .unwrap()
}

/// A remote signer: signs only once its gate opens, like one that is offline until then.
struct GatedSigner {
    inner: Arc<fava_signer_local::LocalSigner>,
    gate: tokio::sync::watch::Receiver<bool>,
}

impl Signer for GatedSigner {
    fn public_key(&self) -> PublicKey {
        self.inner.public_key()
    }
    fn signature(&self, event: &Event) -> fava_signer::SignerFuture<fava_primitives::Signature> {
        let (inner, mut gate) = (Arc::clone(&self.inner), self.gate.clone());
        let signing = inner.signature(event);
        Box::pin(async move {
            gate.wait_for(|open| *open)
                .await
                .map_err(|_| SignerError::new("gate dropped"))?;
            signing.await
        })
    }
}

fn unsigned_note(author: PublicKey) -> Event {
    EventBuilder::new()
        .kind(Kind::TEXT_NOTE)
        .set_content("to sign")
        .finalize(author)
        .unwrap()
}

/// Signs with a fixed signature and counts its calls, so a test sees which account was asked.
struct CountingSigner {
    key: PublicKey,
    calls: std::sync::atomic::AtomicUsize,
}

impl Signer for CountingSigner {
    fn public_key(&self) -> PublicKey {
        self.key
    }
    fn signature(&self, _: &Event) -> fava_signer::SignerFuture<fava_primitives::Signature> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(std::future::ready(Ok(
            fava_primitives::Signature::from_byte_array([1; 64]),
        )))
    }
}

#[tokio::test]
async fn scoped_signing_uses_the_scope_signer_and_no_other() {
    use std::sync::atomic::Ordering;
    let fava = app();
    let key = |seed: u8| PublicKey::from_byte_array([seed; 32]);
    let (scope_account, default, author) = (key(1), key(2), key(3));
    let signer = |key| {
        Arc::new(CountingSigner {
            key,
            calls: Default::default(),
        })
    };
    let (scope_signer, default_signer, author_signer) =
        (signer(scope_account), signer(default), signer(author));
    fava.apply(Scope::new().with_signer(default_signer.clone()));

    let signed = fava
        .scoped(Scope::new().with_signer(scope_signer.clone()))
        .sign(unsigned_note(author))
        .await
        .unwrap();

    // An event is a fresh draft: the scope's signer becomes the author.
    assert_eq!(signed.pubkey, scope_account);
    assert_eq!(signed.content, "to sign");
    assert!(signed.sig.is_some());
    assert_eq!(scope_signer.calls.load(Ordering::SeqCst), 1);
    assert_eq!(default_signer.calls.load(Ordering::SeqCst), 0);
    assert_eq!(author_signer.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_read_only_account_scope_reads_as_the_account_and_cannot_sign_or_publish() {
    let fava = app();
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    fava.apply(Scope::new().with_signer(alice.signer()));

    let as_bob = fava.scoped(Scope::new().with_account(bob.public_key()));
    assert_eq!(as_bob.account(), Some(bob.public_key()));
    assert_eq!(
        as_bob.sign(unsigned_note(bob.public_key())).await,
        Err(SignError::NoSigner)
    );
    assert!(matches!(
        as_bob.publish(Arc::new(unsigned_note(bob.public_key()))),
        Err(fava_publications::PublishError::NoSigner)
    ));

    fava.apply(Scope::new().with_account(bob.public_key()));
    assert_eq!(fava.default().account(), Some(bob.public_key()));
}

#[tokio::test]
async fn a_scope_without_a_signer_cannot_sign_even_with_a_default_signer() {
    let fava = app();
    let alice = TestAccount::new("alice");
    fava.apply(Scope::new().with_signer(alice.signer()));

    let result = fava
        .scoped(Scope::new().clear_account())
        .sign(unsigned_note(alice.public_key()))
        .await;

    assert_eq!(result, Err(SignError::NoSigner));
}

#[tokio::test]
async fn a_restart_binds_unsigned_publications_to_the_signers_given_to_fava_new() {
    use fava_publications::FavaPublications;
    let alice = TestAccount::new("alice");
    let store = MemoryStore::default();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let saved = FavaPublications::open(store.clone()).unwrap();
    let id = saved
        .publish(
            Arc::new(unsigned_note(alice.public_key())),
            fava::ResolvedScope::from(
                Scope::new()
                    .with_signer(alice.signer())
                    .with_exclusive_relays([relay]),
            ),
        )
        .unwrap();
    drop(saved);
    let start = |signers: Vec<Arc<dyn Signer>>| {
        let (connects, _) = mpsc::unbounded_channel();
        Fava::new(
            store.clone(),
            Arc::new(EventStore::new(MemoryCache::default())),
            Arc::new(TestTransport { connects }),
            signers,
        )
        .unwrap()
    };

    let without = start(Vec::new());
    let state = wait_for(|| {
        let state = without.default().publication(id)?.snapshot();
        state.signing_error.is_some().then_some(state)
    })
    .await;
    assert_eq!(
        state.signing_error,
        Some(SignError::SignerUnavailable(alice.public_key()))
    );
    assert!(state.record.event.sig.is_none());
    drop(without);

    let with = start(vec![alice.signer()]);
    wait_for(|| {
        let state = with.default().publication(id)?.snapshot();
        state.record.event.sig.is_some().then_some(())
    })
    .await;
}

/// Release-only diagnostic: what `on_event_seen` adds per frame through the real event worker,
/// signature check and cache included. Every frame is queued before the connection is handed
/// over, so the clock runs from the first read to the last event delivered.
/// `tools/cargow test -p fava --release --test scoped_sdk event_seen_cost -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "release-only diagnostic; run alone"]
async fn event_seen_cost_through_the_worker() {
    const FRAMES: usize = 20_000;
    let author = TestAccount::new("author");
    let mut notes = Vec::with_capacity(FRAMES);
    for number in 0..FRAMES {
        notes.push(
            author
                .sign(
                    EventBuilder::new()
                        .kind(Kind::TEXT_NOTE)
                        .set_content(format!("note {number}"))
                        .finalize(author.public_key())
                        .unwrap(),
                )
                .await,
        );
    }
    for round in 0..3 {
        for hooked in [false, true] {
            let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
            let fava = Fava::new(
                MemoryStore::default(),
                Arc::new(EventStore::new(MemoryCache::default())),
                Arc::new(TestTransport { connects }),
                [],
            )
            .unwrap();
            let relay = RelayUrl::parse("wss://relay.example").unwrap();
            fava.apply(Scope::new().with_exclusive_relays([relay]));
            let delivered = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (counting, hearing) = (Arc::clone(&delivered), Arc::clone(&seen));
            let mut builder = fava
                .default()
                .subscribe(
                    FilterSnapshot::new()
                        .kind(Kind::TEXT_NOTE)
                        .author(author.public_key()),
                )
                .on_change(move |change| {
                    counting.fetch_add(
                        change.added_or_updated.len(),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                });
            if hooked {
                builder = builder.on_event_seen(move |_, _| {
                    hearing.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                });
            }
            let _subscription = builder.start();
            let session = awaiting_connection.recv().await.unwrap();
            let (written, mut outbound) = mpsc::unbounded_channel();
            let (incoming, received) = mpsc::channel(FRAMES + 1);
            let started = std::sync::OnceLock::new();
            assert!(
                session
                    .send(TransportSession {
                        writer: Arc::new(TestWriter(written)),
                        incoming: received,
                    })
                    .is_ok()
            );
            let ClientMessage::Req {
                subscription_id, ..
            } = outbound.recv().await.unwrap()
            else {
                panic!("expected REQ");
            };
            for event in &notes {
                incoming
                    .send(Ok(RelayMessage::Event {
                        subscription_id: subscription_id.clone(),
                        event: event.clone(),
                    }))
                    .await
                    .unwrap();
                started.get_or_init(std::time::Instant::now);
            }
            let wait = if hooked { &seen } else { &delivered };
            while wait.load(std::sync::atomic::Ordering::Relaxed) < FRAMES {
                tokio::time::sleep(Duration::from_micros(200)).await;
            }
            let elapsed = started.get().unwrap().elapsed();
            println!(
                "round {round} on_event_seen {}: {:.0} ns/frame ({FRAMES} frames, {elapsed:?})",
                if hooked { "on " } else { "off" },
                elapsed.as_nanos() as f64 / FRAMES as f64
            );
        }
    }
}

#[tokio::test]
async fn eose_is_seen_only_after_every_event_sent_before_it_reached_the_app() {
    let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
    let fava = Fava::new(
        MemoryStore::default(),
        Arc::new(EventStore::new(MemoryCache::default())),
        Arc::new(TestTransport { connects }),
        [],
    )
    .unwrap();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    fava.apply(Scope::new().with_exclusive_relays([relay]));
    let author = TestAccount::new("author");
    let filter = FilterSnapshot::new()
        .kind(Kind::TEXT_NOTE)
        .author(author.public_key());
    let (heard, mut hear) = mpsc::unbounded_channel();
    let (seen, mut seeing) = mpsc::unbounded_channel();
    let collected = collect_events_with(&fava.default(), filter, |builder, selected| {
        let at_seen = Arc::clone(&selected);
        builder
            .on_event_seen(move |event, _| {
                // The event was handled before the frame is reported.
                let _ = seen.send(at_seen.lock().unwrap().contains_key(&event.id));
            })
            .on_eose(move |_, relay| {
                // The events the relay sent before its EOSE have all been handled.
                let _ = heard.send((relay.clone(), selected.lock().unwrap().len()));
            })
    });

    let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
        .await
        .unwrap()
        .unwrap();
    let (written, mut outbound) = mpsc::unbounded_channel();
    let (incoming, received) = mpsc::channel(64);
    assert!(
        session
            .send(TransportSession {
                writer: Arc::new(TestWriter(written)),
                incoming: received,
            })
            .is_ok()
    );
    let ClientMessage::Req {
        subscription_id, ..
    } = outbound.recv().await.unwrap()
    else {
        panic!("expected REQ");
    };
    const SENT: usize = 40;
    for number in 0..SENT {
        let event = author
            .sign(
                EventBuilder::new()
                    .kind(Kind::TEXT_NOTE)
                    .set_content(format!("note {number}"))
                    .finalize(author.public_key())
                    .unwrap(),
            )
            .await;
        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event,
            }))
            .await
            .unwrap();
    }
    incoming
        .send(Ok(RelayMessage::Eose { subscription_id }))
        .await
        .unwrap();

    let (_, held_at_eose) = tokio::time::timeout(Duration::from_secs(5), hear.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(held_at_eose, SENT);
    let mut frames = 0;
    while let Ok(handled) = seeing.try_recv() {
        assert!(handled);
        frames += 1;
    }
    assert_eq!(frames, SENT, "every frame was reported before the EOSE");
    assert_eq!(collected.events.snapshot().len(), SENT);
}

#[tokio::test]
async fn on_event_seen_hears_only_events_fava_events_verified_and_kept() {
    let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
    let fava = Fava::new(
        MemoryStore::default(),
        Arc::new(EventStore::new(MemoryCache::default())),
        Arc::new(TestTransport { connects }),
        [],
    )
    .unwrap();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    fava.apply(Scope::new().with_exclusive_relays([relay]));
    let author = TestAccount::new("author");
    let sign = |builder: EventBuilder| {
        let author = &author;
        async move {
            author
                .sign(builder.finalize(author.public_key()).unwrap())
                .await
        }
    };
    let kept = sign(
        EventBuilder::new()
            .kind(Kind::TEXT_NOTE)
            .set_content("kept"),
    )
    .await;
    let doomed = sign(
        EventBuilder::new()
            .kind(Kind::TEXT_NOTE)
            .set_content("doomed"),
    )
    .await;
    let deletion = sign(
        EventBuilder::new()
            .kind(Kind::EVENT_DELETION)
            .add_tags(vec![fava_primitives::Tag::event(doomed.id)]),
    )
    .await;
    let mut forged = sign(
        EventBuilder::new()
            .kind(Kind::TEXT_NOTE)
            .set_content("forged"),
    )
    .await;
    forged.content = "tampered".into();

    let heard: Arc<Mutex<Vec<Arc<Event>>>> = Arc::default();
    let (caught_up, mut eose) = mpsc::unbounded_channel();
    let at_seen = Arc::clone(&heard);
    let _subscription = fava
        .default()
        .subscribe(FilterSnapshot::new().kind(Kind::TEXT_NOTE))
        .on_event_seen(move |event, _| at_seen.lock().unwrap().push(Arc::clone(event)))
        .on_eose(move |_, _| {
            let _ = caught_up.send(());
        })
        .start();
    let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
        .await
        .unwrap()
        .unwrap();
    let (written, mut outbound) = mpsc::unbounded_channel();
    let (incoming, received) = mpsc::channel(64);
    assert!(
        session
            .send(TransportSession {
                writer: Arc::new(TestWriter(written)),
                incoming: received,
            })
            .is_ok()
    );
    let ClientMessage::Req {
        subscription_id, ..
    } = outbound.recv().await.unwrap()
    else {
        panic!("expected REQ");
    };
    // In order: kept, a forgery, kept again, `doomed`, its deletion, then `doomed` once more.
    for event in [&kept, &forged, &kept, &doomed, &deletion, &doomed] {
        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: event.clone(),
            }))
            .await
            .unwrap();
    }
    incoming
        .send(Ok(RelayMessage::Eose { subscription_id }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), eose.recv())
        .await
        .unwrap()
        .unwrap();

    let heard = heard.lock().unwrap();
    let ids: Vec<EventId> = heard.iter().map(|event| event.id).collect();
    assert_eq!(
        ids,
        [kept.id, kept.id, doomed.id, deletion.id],
        "no forgery, and not `doomed` once its deletion is held"
    );
    assert!(
        Arc::ptr_eq(&heard[0], &heard[1]),
        "a repeat delivers the held copy"
    );
}

#[tokio::test]
async fn skip_cache_reads_nothing_stored_but_receives_later_events_which_are_still_cached() {
    let cache_backend = MemoryCache::default();
    let (connects, _) = mpsc::unbounded_channel();
    let fava = Fava::new(
        MemoryStore::default(),
        Arc::new(EventStore::new(cache_backend.clone())),
        Arc::new(TestTransport { connects }),
        [],
    )
    .unwrap();
    let alice = TestAccount::new("alice");
    fava.apply(Scope::new().with_signer(alice.signer()));
    let sign = |content: &'static str| {
        let alice = &alice;
        async move {
            alice
                .sign(
                    EventBuilder::new()
                        .kind(Kind::TEXT_NOTE)
                        .set_content(content)
                        .finalize(alice.public_key())
                        .unwrap(),
                )
                .await
        }
    };
    let stored = sign("stored").await;
    cache_backend
        .write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(stored.clone()),
                relays: Default::default(),
            }),
            ..Default::default()
        })
        .unwrap();
    let filter = FilterSnapshot::new().kind(Kind::TEXT_NOTE);
    let skipping = {
        let selected = Selected::default();
        let collecting = Arc::clone(&selected);
        let subscription = fava
            .default()
            .subscribe(filter.clone())
            .skip_cache()
            .on_change(move |change| {
                let mut events = collecting.lock().unwrap();
                for event in change.added_or_updated {
                    events.insert(event.id, event);
                }
            })
            .start();
        (subscription, selected)
    };
    let reading = collect_events(&fava.default(), filter);
    assert!(skipping.1.lock().unwrap().is_empty());
    assert_eq!(reading.events.snapshot().len(), 1);

    let later = sign("later").await;
    fava.default().publish(Arc::new(later.clone())).unwrap();
    wait_for(|| {
        skipping
            .1
            .lock()
            .unwrap()
            .contains_key(&later.id)
            .then_some(())
    })
    .await;
    assert!(!skipping.1.lock().unwrap().contains_key(&stored.id));
    assert!(cache_backend.0.lock().unwrap().contains_key(&later.id));
}
