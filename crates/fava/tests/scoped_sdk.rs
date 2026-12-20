use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Filter, SignError, Signer, SignerError, Subscription};
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE,
    PublicKey, RelayUrl, matches_filter,
};
use fava_publications::{PublicationRecord, PublicationStore, RelayAnswer, StoreFailure};
use fava_relay_pools::FavaRelayPools;
use fava_test_support::TestAccount;
use fava_transport_mock::{MockTransport, Sent};
use tokio::sync::mpsc;

struct CollectedEvents {
    _subscription: Subscription,
    events: fava_live::Live<Arc<[Arc<Event>]>>,
}

type Selected = Arc<Mutex<BTreeMap<EventId, Arc<Event>>>>;

fn collect_events(builder: fava::SubscribeBuilder) -> CollectedEvents {
    collect_events_with(builder, |builder, _| builder)
}

/// Collects the events `builder` reads; `configure` adds hooks to it, given what was collected so
/// far.
fn collect_events_with(
    builder: fava::SubscribeBuilder,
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
    let builder = builder.on_change(move |change| {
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

    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
        let mut held = self.0.lock().unwrap();
        let mut deleted = self.1.lock().unwrap();
        for change in changes {
            if let Some(record) = &change.event {
                held.insert(record.id(), record.clone());
            }
            for target in &change.mark_deleted {
                if let DeletionTarget::Id { id, author } = target {
                    deleted.insert((*id, *author));
                }
            }
            for id in &change.deletes {
                held.remove(id);
            }
        }
        Ok(())
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        self.0.lock().unwrap().remove(&stopped.id);
        for target in unmark {
            if let DeletionTarget::Id { id, author } = target {
                self.1.lock().unwrap().remove(&(*id, *author));
            }
        }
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
    fn count(&self) -> Result<u64, Self::Error> {
        Ok(self.0.lock().unwrap().len() as u64)
    }
}

#[tokio::test]
async fn sdk_path_signs_publishes_observes_and_reopens() {
    let store = MemoryStore::default();
    let cache_backend = MemoryCache::default();
    let cache = EventStore::new(cache_backend.clone());
    let transport = MockTransport::new();
    let fava = Fava::builder(
        store.clone(),
        Arc::new(cache.clone()),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap();
    let signer = TestAccount::new("alice");
    let account = signer.public_key();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();

    fava.log_in(signer.signer());

    let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(account);
    let cache_filter = Filter::new().kinds(KIND_METADATA);
    let bob = TestAccount::new("bob");
    let cached = Arc::new(
        bob.sign(
            EventBuilder::new()
                .kind(KIND_METADATA)
                .set_content("cached")
                .finalize(bob.public_key())
                .unwrap(),
        )
        .await,
    );
    cache_backend
        .write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::clone(&cached),
                relays: Default::default(),
            }),
            ..Default::default()
        }])
        .unwrap();
    let subscription = collect_events(
        fava.subscribe(filter.clone())
            .only_on_relays([relay.clone()]),
    );
    let records = subscription.events.clone();
    let mut changes = records.changes();
    let signed = fava
        .sign(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("assembled"),
        )
        .await
        .unwrap();
    let id = fava
        .publish(signed.clone())
        .only_on_relays([relay.clone()])
        .start()
        .unwrap();

    // The mock relay answers the REQ with EOSE and the EVENT with OK.
    written_event(&transport, signed.id).await;
    wait_for(|| (!transport.reqs().is_empty()).then_some(())).await;
    assert_eq!(transport.events(), [(relay.clone(), signed.clone())]);
    assert!(
        transport
            .sent()
            .iter()
            .all(|sent| matches!(sent, Sent::Req { .. } | Sent::Event { .. })),
        "scoped relay wrote {:?}",
        transport.sent()
    );

    let accepted = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let publication = fava.publication(id).unwrap().snapshot().record.clone();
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
            let records = fava
                .query(&filter)
                .only_on_relays([relay.clone()])
                .get()
                .unwrap();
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
    let reopened = Fava::builder(
        store.clone(),
        Arc::new(cache),
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
    .build()
    .unwrap();
    let reopened_publication = reopened.publication(id).unwrap().snapshot().record.clone();
    assert_eq!(reopened_publication, accepted);
    let reopened_records = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let records = reopened.query(&filter).get().unwrap();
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
        reopened.query(&cache_filter).get().unwrap(),
        vec![Arc::clone(&cached)]
    );
}

/// Picks one fixed relay for every request.
struct FixedRelay(RelayUrl);

impl fava_routing::Router for FixedRelay {
    fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
        Box::new(FixedRelayWork(self.0.clone()))
    }
}

struct FixedRelayWork(RelayUrl);

impl fava_routing::RouterWork for FixedRelayWork {
    fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
        fava_routing::RouterObservation {
            destinations: vec![fava_routing::Destination {
                relay: self.0.clone(),
                filters: Vec::new(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

#[derive(Clone)]
struct StreamingRelays(fava_live::Value<Vec<RelayUrl>>);
impl fava_routing::Router for StreamingRelays {
    fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
        Box::new(self.clone())
    }
}
impl fava_routing::RouterWork for StreamingRelays {
    fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
        fava_routing::RouterObservation {
            destinations: self
                .0
                .snapshot()
                .iter()
                .map(|relay| fava_routing::Destination {
                    relay: relay.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                })
                .collect(),
            finished: false,
        }
    }
    fn changes(&self) -> Option<fava_live::Changes> {
        Some(self.0.live().changes())
    }
}

#[tokio::test]
async fn relay_scoped_optimism_follows_streamed_routes_for_existing_and_new_subscriptions() {
    let a = RelayUrl::parse("wss://offline-a.example").unwrap();
    let b = RelayUrl::parse("wss://offline-b.example").unwrap();
    let transport = MockTransport::new();
    transport.offline(&a, true);
    transport.offline(&b, true);
    let destinations = fava_live::Value::new(vec![a.clone()]);
    let router = StreamingRelays(destinations.clone());
    let cache = Arc::new(EventStore::new(MemoryCache::default()));
    let fava = Fava::builder(
        MemoryStore::default(),
        cache.clone(),
        FavaRelayPools::builder(Arc::new(transport)),
    )
    .routers([fava::PreparedRouter::new(move |_| router.clone())])
    .build()
    .unwrap();
    let event = Arc::new(
        TestAccount::new("streamed-intention")
            .note("offline", 1)
            .await,
    );
    let filter = Filter::new().ids(event.id);
    let first = collect_events(
        fava.subscribe(&filter)
            .only_on_relays([a.clone()])
            .use_relays(false),
    );
    let second = collect_events(
        fava.subscribe(&filter)
            .only_on_relays([b.clone()])
            .use_relays(false),
    );
    let publication = fava.publish(event.clone()).start().unwrap();
    wait_for(|| (first.events.snapshot().len() == 1).then_some(())).await;
    assert!(second.events.snapshot().is_empty());
    assert_eq!(
        fava.query(&filter)
            .only_on_relays([a.clone()])
            .get()
            .unwrap(),
        vec![event.clone()]
    );
    let later = collect_events(
        fava.subscribe(&filter)
            .only_on_relays([a.clone()])
            .use_relays(false),
    );
    assert_eq!(&later.events.snapshot()[..], std::slice::from_ref(&event));
    assert!(
        cache
            .query(&[FilterSnapshot::new().id(event.id)], None)
            .unwrap()[0]
            .relays
            .is_empty()
    );
    destinations.set(vec![a.clone(), b.clone()]).unwrap();
    wait_for(|| (second.events.snapshot().len() == 1).then_some(())).await;
    assert_eq!(
        fava.query(&filter).only_on_relays([b]).get().unwrap(),
        vec![event]
    );
    fava.stop_publication(publication);
    wait_for(|| {
        (first.events.snapshot().is_empty()
            && second.events.snapshot().is_empty()
            && later.events.snapshot().is_empty())
        .then_some(())
    })
    .await;
}

#[tokio::test]
async fn recovered_intentions_are_readable_before_new_returns_with_either_cache_backend() {
    use fava_publications::FavaPublications;
    use fava_scope::Scope;
    let a = RelayUrl::parse("wss://recovered-a.example").unwrap();
    let b = RelayUrl::parse("wss://recovered-b.example").unwrap();
    let event = Arc::new(
        TestAccount::new("recovered-intention")
            .note("offline", 1)
            .await,
    );
    let store = MemoryStore::default();
    let publications = FavaPublications::open(store.clone()).unwrap();
    publications
        .publish(
            event.clone(),
            Scope::default().with_exclusive_relays([a.clone()]),
        )
        .unwrap();
    let refused = publications
        .publish(
            event.clone(),
            Scope::default().with_exclusive_relays([b.clone()]),
        )
        .unwrap();
    publications.answer(
        refused,
        b.clone(),
        RelayAnswer::Refused {
            message: "no".into(),
        },
    );
    let caches: Vec<Arc<dyn EventCache>> = vec![
        Arc::new(EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(100).unwrap(),
            ),
        )),
        Arc::new(EventStore::new(
            fava_event_store_sqlite::SqliteStoreBackend::open(":memory:").unwrap(),
        )),
    ];
    for cache in caches {
        let transport = MockTransport::new();
        transport.offline(&a, true);
        let fava = Fava::builder(
            store.clone(),
            cache.clone(),
            FavaRelayPools::builder(Arc::new(transport)),
        )
        .build()
        .unwrap();
        let filter = Filter::new().ids(event.id);
        assert_eq!(
            fava.query(&filter)
                .only_on_relays([a.clone()])
                .get()
                .unwrap(),
            vec![event.clone()]
        );
        assert!(
            fava.query(&filter)
                .only_on_relays([b.clone()])
                .get()
                .unwrap()
                .is_empty()
        );
        assert!(
            cache
                .query(&[FilterSnapshot::new().id(event.id)], None)
                .unwrap()[0]
                .relays
                .is_empty()
        );
        let view = collect_events(
            fava.subscribe(&filter)
                .only_on_relays([a.clone()])
                .use_relays(false),
        );
        assert_eq!(&view.events.snapshot()[..], std::slice::from_ref(&event));
    }
}

/// `FavaBuilder::build` starts delivery of a restored publication itself: with nothing called after `build`,
/// the restored publication attempts a connection to its saved target. The saved target is
/// routing's finished answer from the first life; the second life consults no router and does not
/// show that the relay accepted anything.
#[tokio::test]
async fn a_restored_publication_starts_delivery_inside_new() {
    let store = MemoryStore::default();
    let alice = TestAccount::new("alice");
    let routed = RelayUrl::parse("wss://routed.example").unwrap();
    let event = Arc::new(alice.note("restored", 1).await);

    // First life: the publication is routed to `routed`, saved with that target, never answered.
    let first_transport = MockTransport::new();
    first_transport.relay(&routed).silent(true);
    let routed_for_router = routed.clone();
    let first = Fava::builder(
        store.clone(),
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(first_transport.clone())),
    )
    .routers([fava::PreparedRouter::new(move |_| {
        FixedRelay(routed_for_router.clone())
    })])
    .build()
    .unwrap();
    first.log_in(alice.signer());
    first.publish(event.clone()).start().unwrap();
    wait_for(|| (first_transport.relay(&routed).connects() > 0).then_some(())).await;
    drop(first);

    // Second life: no routers, nothing called after `build`.
    let second_transport = MockTransport::new();
    let _second = Fava::builder(
        store,
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(second_transport.clone())),
    )
    .build()
    .unwrap();
    wait_for(|| (second_transport.relay(&routed).connects() > 0).then_some(())).await;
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

/// One process life over `root` on `transport`: `signer` is the default signer and the one
/// restored publications sign with.
fn persisted_app(
    root: &std::path::Path,
    signer: Arc<dyn Signer>,
    transport: &MockTransport,
) -> (Fava, fava_event_store_sqlite::SqliteStoreBackend) {
    let backend =
        fava_event_store_sqlite::SqliteStoreBackend::open(root.join("events.db")).unwrap();
    let fava = Fava::builder(
        fava_publications_store_json::JsonPublicationStore::new(root.join("publications")),
        Arc::new(EventStore::new(backend.clone())),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap();
    fava.log_in(signer);
    (fava, backend)
}

/// Waits until the transport was written an `EVENT` with `id`.
async fn written_event(transport: &MockTransport, id: EventId) {
    wait_for(|| {
        transport
            .events()
            .iter()
            .any(|(_, event)| event.id == id)
            .then_some(())
    })
    .await;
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
        .kind(KIND_METADATA)
        .author(alice.public_key());
    let profile = |at, name| {
        alice.sign(
            EventBuilder::new()
                .kind(KIND_METADATA)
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
        let transport = MockTransport::new();
        let (fava, disk) = persisted_app(&root, alice.signer(), &transport);
        let publication = fava
            .publish(a.clone())
            .only_on_relays([relay.clone()])
            .start()
            .unwrap();
        written_event(&transport, a.id).await;
        wait_for(|| {
            fava.publication(publication).filter(|p| {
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
        // This life is offline: its relay refuses every connection.
        let offline = MockTransport::new();
        offline.offline(&relay, true);
        let (fava, disk) = persisted_app(&root, gated, &offline);
        assert_eq!(
            fava.query(
                Filter::new()
                    .kinds(KIND_METADATA)
                    .authors(alice.public_key())
            )
            .only_on_relays([relay.clone()])
            .get()
            .unwrap()[0]
                .id,
            a.id
        );
        // The signer stays offline until the worker has reported the unsigned arrival.
        let mut unsigned = c.clone();
        unsigned.sig = None;
        let publication = fava
            .publish(unsigned)
            .only_on_relays([relay.clone()])
            .start()
            .unwrap();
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
            fava.publication(publication)
                .unwrap()
                .snapshot()
                .record
                .answers
                .is_empty()
        );
        publication
    });

    runtime().block_on(async {
        let transport = MockTransport::new();
        let (fava, disk) = persisted_app(&root, alice.signer(), &transport);
        // The publication survives the restart and its delivery resumes over the transport.
        assert!(
            fava.publication(c_publication)
                .unwrap()
                .snapshot()
                .record
                .answers
                .is_empty()
        );
        written_event(&transport, c.id).await;
        wait_for(|| {
            fava.publication(c_publication).filter(|p| {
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
    Fava::builder(
        MemoryStore::default(),
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
    .build()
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
        .kind(KIND_TEXT_NOTE)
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
async fn signing_uses_the_logged_in_signer_and_no_other() {
    use std::sync::atomic::Ordering;
    let fava = app();
    let key = |seed: u8| PublicKey::from_byte_array([seed; 32]);
    let (earlier, current, author) = (key(1), key(2), key(3));
    let signer = |key| {
        Arc::new(CountingSigner {
            key,
            calls: Default::default(),
        })
    };
    let (earlier_signer, current_signer, author_signer) =
        (signer(earlier), signer(current), signer(author));
    fava.log_in(earlier_signer.clone());
    fava.log_in(current_signer.clone());

    let signed = fava.sign(unsigned_note(author)).await.unwrap();

    // An event is a fresh draft: the logged-in signer becomes the author.
    assert_eq!(signed.pubkey, current);
    assert_eq!(signed.content, "to sign");
    assert!(signed.sig.is_some());
    assert_eq!(current_signer.calls.load(Ordering::SeqCst), 1);
    assert_eq!(earlier_signer.calls.load(Ordering::SeqCst), 0);
    assert_eq!(author_signer.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_read_only_session_reads_as_its_key_and_cannot_sign_or_publish() {
    let fava = app();
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    fava.log_in(alice.signer());

    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    // One publish can run as a read-only session while a signer is logged in.
    assert!(matches!(
        fava.publish(unsigned_note(bob.public_key()))
            .with_session(bob.public_key())
            .only_on_relays([relay.clone()])
            .start(),
        Err(fava_publications::PublishError::NoSigner)
    ));

    fava.log_in(bob.public_key());
    assert_eq!(*fava.current_pubkey().snapshot(), Some(bob.public_key()));
    assert_eq!(
        fava.sign(unsigned_note(bob.public_key())).await,
        Err(SignError::NoSigner)
    );
    assert!(matches!(
        fava.publish(unsigned_note(bob.public_key()))
            .only_on_relays([relay])
            .start(),
        Err(fava_publications::PublishError::NoSigner)
    ));
}

#[tokio::test]
async fn nobody_logged_in_cannot_sign() {
    let fava = app();
    let alice = TestAccount::new("alice");
    fava.log_in(alice.signer());
    fava.log_out();

    let result = fava.sign(unsigned_note(alice.public_key())).await;

    assert_eq!(result, Err(SignError::NoSigner));
}

#[tokio::test]
async fn a_publish_signs_with_its_own_session_not_the_logged_in_one() {
    let fava = app();
    let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
    fava.log_in(alice.signer());

    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    // Alice is logged in, so Bob's unsigned event does not match the session...
    let mismatched = fava
        .publish(unsigned_note(bob.public_key()))
        .only_on_relays([relay.clone()])
        .start();
    assert!(matches!(
        mismatched,
        Err(fava_publications::PublishError::SignerMismatch { .. })
    ));
    // ...but a publish run as Bob signs it with Bob's signer.
    let id = fava
        .publish(unsigned_note(bob.public_key()))
        .with_session(bob.signer())
        .only_on_relays([relay])
        .start()
        .unwrap();
    let signed = wait_for(|| {
        let record = fava.publication(id)?.snapshot().record.clone();
        record.event.sig.is_some().then_some(record.event)
    })
    .await;
    assert_eq!(signed.pubkey, bob.public_key());
}

#[tokio::test]
async fn a_restart_binds_unsigned_publications_to_the_signer_logged_in() {
    use fava_publications::FavaPublications;
    let alice = TestAccount::new("alice");
    let store = MemoryStore::default();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let saved = FavaPublications::open(store.clone()).unwrap();
    let id = saved
        .publish(
            Arc::new(unsigned_note(alice.public_key())),
            fava_scope::Scope::default()
                .with_session(alice.signer())
                .with_exclusive_relays([relay]),
        )
        .unwrap();
    drop(saved);
    let start = || {
        Fava::builder(
            store.clone(),
            Arc::new(EventStore::new(MemoryCache::default())),
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .build()
        .unwrap()
    };

    let without = start();
    let state = wait_for(|| {
        let state = without.publication(id)?.snapshot();
        state.signing_error.is_some().then_some(state)
    })
    .await;
    assert_eq!(
        state.signing_error,
        Some(SignError::SignerUnavailable(alice.public_key()))
    );
    assert!(state.record.event.sig.is_none());
    drop(without);

    let with = start();
    with.log_in(alice.signer());
    wait_for(|| {
        let state = with.publication(id)?.snapshot();
        state.record.event.sig.is_some().then_some(())
    })
    .await;
}

/// Release-only diagnostic: what `on_event_seen` adds per frame through the real event worker,
/// signature check and cache included. The relay holds every frame, so the clock runs from the
/// start of the subscription to the last event delivered.
/// `tools/bazelw test -c opt //crates/fava:scoped-sdk --test_arg=event_seen_cost --test_arg=--ignored --test_arg=--nocapture`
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
                        .kind(KIND_TEXT_NOTE)
                        .set_content(format!("note {number}"))
                        .finalize(author.public_key())
                        .unwrap(),
                )
                .await,
        );
    }
    for round in 0..3 {
        for hooked in [false, true] {
            let transport = MockTransport::new();
            let fava = Fava::builder(
                MemoryStore::default(),
                Arc::new(EventStore::new(MemoryCache::default())),
                FavaRelayPools::builder(Arc::new(transport.clone())),
            )
            .build()
            .unwrap();
            let relay = RelayUrl::parse("wss://relay.example").unwrap();
            transport.relay(&relay).store(notes.clone());
            let delivered = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (counting, hearing) = (Arc::clone(&delivered), Arc::clone(&seen));
            let mut builder = fava
                .subscribe(
                    Filter::new()
                        .kinds(KIND_TEXT_NOTE)
                        .authors(author.public_key()),
                )
                .only_on_relays([relay])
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
            let started = std::time::Instant::now();
            let _subscription = builder.start();
            let wait = if hooked { &seen } else { &delivered };
            while wait.load(std::sync::atomic::Ordering::Relaxed) < FRAMES {
                tokio::time::sleep(Duration::from_micros(200)).await;
            }
            let elapsed = started.elapsed();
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
    let transport = MockTransport::new();
    let fava = Fava::builder(
        MemoryStore::default(),
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let author = TestAccount::new("author");
    let filter = Filter::new()
        .kinds(KIND_TEXT_NOTE)
        .authors(author.public_key());
    // The relay answers the REQ with these, then EOSE.
    const SENT: usize = 40;
    let mut history = Vec::new();
    for number in 0..SENT {
        history.push(
            author
                .sign(
                    EventBuilder::new()
                        .kind(KIND_TEXT_NOTE)
                        .set_content(format!("note {number}"))
                        .finalize(author.public_key())
                        .unwrap(),
                )
                .await,
        );
    }
    transport.relay(&relay).store(history);
    let (heard, mut hear) = mpsc::unbounded_channel();
    let (seen, mut seeing) = mpsc::unbounded_channel();
    let builder = fava.subscribe(filter).only_on_relays([relay.clone()]);
    let collected = collect_events_with(builder, |builder, selected| {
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
    let transport = MockTransport::new();
    let fava = Fava::builder(
        MemoryStore::default(),
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let author = TestAccount::new("author");
    let sign = |builder: EventBuilder| {
        let author = &author;
        async move {
            author
                .sign(builder.finalize(author.public_key()).unwrap())
                .await
        }
    };
    let kept = sign(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("kept")).await;
    let doomed = sign(
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("doomed"),
    )
    .await;
    let deletion = sign(
        EventBuilder::new()
            .kind(KIND_EVENT_DELETION)
            .add_tags(vec![fava_primitives::Tag::event(doomed.id)]),
    )
    .await;
    let mut forged = sign(
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("forged"),
    )
    .await;
    forged.content = "tampered".into();

    // The relay holds nothing; it sends these strays after its answer to the REQ, in this order:
    // kept, a forgery, kept again, `doomed`, its deletion, then `doomed` once more.
    for event in [&kept, &forged, &kept, &doomed, &deletion, &doomed] {
        transport.relay(&relay).stray(event.clone());
    }
    let heard: Arc<Mutex<Vec<Arc<Event>>>> = Arc::default();
    let (caught_up, mut eose) = mpsc::unbounded_channel();
    let at_seen = Arc::clone(&heard);
    let _subscription = fava
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([relay])
        .on_event_seen(move |event, _| at_seen.lock().unwrap().push(Arc::clone(event)))
        .on_eose(move |_, _| {
            let _ = caught_up.send(());
        })
        .start();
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
    let cache = Arc::new(EventStore::new(cache_backend.clone()));
    let fava = Fava::builder(
        MemoryStore::default(),
        cache.clone(),
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
    .build()
    .unwrap();
    let alice = TestAccount::new("alice");
    fava.log_in(alice.signer());
    let sign = |content: &'static str| {
        let alice = &alice;
        async move {
            alice
                .sign(
                    EventBuilder::new()
                        .kind(KIND_TEXT_NOTE)
                        .set_content(content)
                        .finalize(alice.public_key())
                        .unwrap(),
                )
                .await
        }
    };
    let stored = sign("stored").await;
    cache_backend
        .write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(stored.clone()),
                relays: Default::default(),
            }),
            ..Default::default()
        }])
        .unwrap();
    let filter = Filter::new().kinds(KIND_TEXT_NOTE);
    let skipping = {
        let selected = Selected::default();
        let collecting = Arc::clone(&selected);
        let subscription = fava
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
    let reading = collect_events(fava.subscribe(filter));
    assert!(skipping.1.lock().unwrap().is_empty());
    assert_eq!(reading.events.snapshot().len(), 1);

    let later = sign("later").await;
    fava.publish(later.clone())
        .only_on_relays([RelayUrl::parse("wss://relay.example").unwrap()])
        .start()
        .unwrap();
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
    // The cache holds what was delivered; its backend's physical write may still be pending.
    assert_eq!(
        cache
            .query(&[FilterSnapshot::new().id(later.id)], None)
            .unwrap()
            .into_iter()
            .map(|record| record.id())
            .collect::<Vec<_>>(),
        vec![later.id]
    );
}

#[tokio::test]
async fn fava_publications_enumerates_restored_and_in_session_intents() {
    use fava_publications_store_json::JsonPublicationStore;

    let dir = std::env::temp_dir().join(format!(
        "fava-scoped-publications-enum-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let relay = RelayUrl::parse("wss://enum-reopen.example").unwrap();
    let silent_transport = MockTransport::new();
    silent_transport.relay(&relay).silent(true);

    let first_fava = Fava::builder(
        JsonPublicationStore::new(&dir),
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(silent_transport)),
    )
    .build()
    .unwrap();
    assert!(first_fava.publications().is_empty());

    let alice = TestAccount::new("enum-reopen");
    let first_id = first_fava
        .publish(Arc::new(alice.note("first", 1).await))
        .only_on_relays([relay.clone()])
        .start()
        .unwrap();
    let second_id = first_fava
        .publish(Arc::new(alice.note("second", 2).await))
        .only_on_relays([relay.clone()])
        .start()
        .unwrap();
    let mut expected = vec![first_id, second_id];
    expected.sort();
    let initial_ids: Vec<_> = first_fava
        .publications()
        .into_iter()
        .map(|live| live.snapshot().record.id)
        .collect();
    assert_eq!(initial_ids, expected);
    drop(first_fava);

    let reopened = Fava::builder(
        JsonPublicationStore::new(&dir),
        Arc::new(EventStore::new(MemoryCache::default())),
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
    .build()
    .unwrap();
    let restored = reopened.publications();
    let restored_ids: Vec<_> = restored
        .iter()
        .map(|live| live.snapshot().record.id)
        .collect();
    assert_eq!(restored_ids, expected);
    for live in restored {
        wait_for(|| live.snapshot().record.is_terminal().then_some(())).await;
        let _ = live.capture();
    }

    std::fs::remove_dir_all(dir).unwrap();
}
