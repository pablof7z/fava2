//! Test fixtures: a real `FavaEvents` over an in-memory SQLite cache, observed by a real
//! `FavaObservations`.

use super::*;
use fava_event_model::{CoordinateState, DeletionTarget, EventRank, EventRecord, deletion_targets};
use fava_event_store::{CacheWrite, EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_publications::{FavaPublications, PublicationRecord, PublicationStore, StoreFailure};
use nostr::prelude::Coordinate;
use std::sync::atomic::AtomicUsize;

#[derive(Default)]
struct MemoryPublications(Mutex<Vec<PublicationRecord>>);
impl PublicationStore for MemoryPublications {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        self.0.lock().unwrap().push(publication.clone());
        Ok(())
    }
}

/// The SQLite cache, counting reads and able to hide records as if the cache had evicted them.
pub(super) struct TestCache {
    store: EventStore<SqliteStoreBackend>,
    pub(super) reads: AtomicUsize,
    hidden: Mutex<BTreeSet<EventId>>,
}
impl TestCache {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            store: EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()),
            reads: AtomicUsize::new(0),
            hidden: Mutex::default(),
        })
    }
}
impl EventCache for TestCache {
    fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let hidden = self.hidden.lock().unwrap();
        let mut records = self.store.query(filters);
        records.retain(|record| !hidden.contains(&record.id()));
        records
    }
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState> {
        self.store.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &nostr::prelude::PublicKey) -> Option<bool> {
        self.store.is_deleted(id, author)
    }
    fn write(&self, update: CacheWrite) {
        self.store.write(update);
    }
}

/// Opens `FavaObservations` over a `FavaEvents` reading `cache` and no publications.
pub(super) fn observations(cache: Arc<dyn EventCache>) -> TestObservations {
    let publications = FavaPublications::open(MemoryPublications::default()).unwrap();
    TestObservations(FavaObservations::new(FavaEvents::new(publications, cache)))
}

/// A test consumer that reduces incremental output into a sorted, revisioned collection.
/// Production observations expose only the change callback.
#[derive(Clone)]
pub(super) struct TestObservations(pub(super) FavaObservations);
impl std::ops::Deref for TestObservations {
    type Target = FavaObservations;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl TestObservations {
    pub(super) fn observe(
        &self,
        filters: impl Into<FilterInput>,
        admitted: Option<BTreeSet<RelayUrl>>,
    ) -> CollectedObservation {
        let events = Arc::new(Value::new(Arc::<[Arc<Event>]>::from([])));
        let output = Arc::clone(&events);
        let observation = self.0.observe(
            filters,
            admitted,
            Arc::new(move |change| {
                let mut selected: Vec<_> = output.live().snapshot().iter().cloned().collect();
                match change {
                    ObservationChange::AddedOrUpdated(event) => {
                        selected.retain(|known| known.id != event.id);
                        selected.push(event);
                    }
                    ObservationChange::Removed(id) => selected.retain(|event| event.id != id),
                }
                selected.sort_by_key(|event| (std::cmp::Reverse(event.created_at), event.id));
                output.set(Arc::from(selected)).unwrap();
            }),
        );
        CollectedObservation {
            observation,
            events,
        }
    }
}
pub(super) struct CollectedObservation {
    observation: Observation,
    events: Arc<Value<Arc<[Arc<Event>]>>>,
}
impl std::ops::Deref for CollectedObservation {
    type Target = Observation;
    fn deref(&self) -> &Self::Target {
        &self.observation
    }
}
impl CollectedObservation {
    pub(super) fn events(&self) -> Live<Arc<[Arc<Event>]>> {
        self.events.live()
    }
    pub(super) fn close(&self) {
        self.observation.close();
        self.events.close();
    }
}

/// Stored events behind a real `FavaEvents`. `put` and `remove` write the cache the way
/// `FavaEvents` resolves an arrival, then deliver the change to the observations directly.
pub(super) struct Source {
    pub(super) cache: Arc<TestCache>,
    pub(super) views: TestObservations,
}
impl Source {
    pub(super) fn new() -> Self {
        let cache = TestCache::new();
        let views = observations(cache.clone());
        Self { cache, views }
    }

    pub(super) fn reads(&self) -> usize {
        self.cache.reads.load(Ordering::Relaxed)
    }

    /// Stores `record` without any change reaching the observations.
    pub(super) fn store(&self, record: EventRecord) {
        self.cache.write(CacheWrite {
            records: vec![record],
            ..Default::default()
        });
    }

    /// Hides every stored record from later reads, as if the cache had evicted them.
    pub(super) fn evict(&self) {
        let all = self.cache.store.query(&[Filter::new()]);
        self.cache
            .hidden
            .lock()
            .unwrap()
            .extend(all.iter().map(EventRecord::id));
    }

    pub(super) fn put(&self, record: EventRecord) {
        let event = record.event();
        let mut latest = BTreeMap::new();
        let mut superseded = false;
        let mut replaces = Vec::new();
        if let Some(coordinate) = event.coordinate() {
            let incoming = EventRank::of(event);
            let winner = match self
                .cache
                .latest(&coordinate)
                .and_then(|state| state.latest)
            {
                Some(known) if known.newer_than(incoming) => {
                    superseded = true;
                    known
                }
                Some(known) if incoming.newer_than(known) => {
                    replaces.push(known.id);
                    incoming
                }
                _ => incoming,
            };
            latest.insert(coordinate, winner);
        }
        let deletions = deletion_targets(event);
        let deletes: BTreeSet<_> = deletions
            .iter()
            .flat_map(|target| match target {
                DeletionTarget::Id { id, author } => self
                    .cache
                    .store
                    .query(&[Filter::new().id(*id)])
                    .into_iter()
                    .filter(|held| held.event().pubkey == *author)
                    .map(|held| held.id())
                    .collect::<Vec<_>>(),
                DeletionTarget::Coordinate { coordinate, before } => self
                    .cache
                    .latest(coordinate)
                    .and_then(|state| state.latest)
                    .filter(|current| current.created_at <= *before)
                    .map(|current| current.id)
                    .into_iter()
                    .collect(),
            })
            .collect();
        self.cache.write(CacheWrite {
            records: vec![record.clone()],
            latest,
            deletions,
            removed: deletes.clone(),
        });
        self.views.update(EventChange {
            event: Some(record.into()),
            superseded,
            replaces,
            deletes: deletes.into_iter().collect(),
        });
    }

    pub(super) fn remove(&self, id: EventId) {
        self.cache.write(CacheWrite {
            removed: BTreeSet::from([id]),
            ..Default::default()
        });
        self.views.update(EventChange {
            deletes: vec![id],
            ..Default::default()
        });
    }
}
