//! Test fixtures: a real `FavaEvents` over an in-memory SQLite cache, observed by a real
//! `FavaObservations`.

use super::*;
use fava_event_model::{CoordinateState, EventRank, EventRecord, deletion_targets};
use fava_event_store::{CacheWrite, EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_publications::{FavaPublications, PublicationRecord, PublicationStore, StoreFailure};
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
pub(super) fn observations(cache: Arc<dyn EventCache>) -> FavaObservations {
    let publications = FavaPublications::open(MemoryPublications::default()).unwrap();
    FavaObservations::new(FavaEvents::new(publications, cache))
}

/// Stored events behind a real `FavaEvents`. `put` and `remove` write the cache the way
/// `FavaEvents` resolves an arrival, then deliver the change to the observations directly.
pub(super) struct Source {
    pub(super) cache: Arc<TestCache>,
    pub(super) views: FavaObservations,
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
        let mut replaced = BTreeSet::new();
        if let Some(coordinate) = event.coordinate() {
            let incoming = EventRank::of(event);
            let winner = match self
                .cache
                .latest(&coordinate)
                .and_then(|state| state.latest)
            {
                Some(known) if known.newer_than(incoming) => {
                    replaced.insert(record.id());
                    known
                }
                Some(known) if incoming.newer_than(known) => {
                    replaced.insert(known.id);
                    incoming
                }
                _ => incoming,
            };
            latest.insert(coordinate, winner);
        }
        let deletions = deletion_targets(event);
        let removed: BTreeSet<_> = self
            .cache
            .store
            .query(&[Filter::new()])
            .iter()
            .filter(|held| deletions.iter().any(|target| target.applies(held.event())))
            .map(EventRecord::id)
            .collect();
        self.cache.write(CacheWrite {
            records: vec![record.clone()],
            latest,
            deletions: deletions.clone(),
            removed: removed.clone(),
        });
        self.views.update(EventChange {
            event: Some(record),
            replaced,
            deletions,
            removed,
        });
    }

    pub(super) fn remove(&self, id: EventId) {
        let removed = BTreeSet::from([id]);
        self.cache.write(CacheWrite {
            removed: removed.clone(),
            ..Default::default()
        });
        self.views.update(EventChange {
            removed,
            ..Default::default()
        });
    }
}
