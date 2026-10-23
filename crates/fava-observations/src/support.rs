//! Test fixtures: a real `FavaEvents` over an in-memory SQLite cache, observed by a real
//! `FavaObservations`.

use super::*;
use fava_event_model::{
    CoordinateState, DeletionTarget, EventRank, EventRecord, deletion_targets, expired,
    matches_filter, merge_record,
};
use fava_event_store::{CacheWrite, EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{Coordinate, Timestamp};
use std::sync::atomic::AtomicUsize;

/// Whether a deletion target removes `event`, for the measurement harnesses' oracle only.
/// A coordinate deletion removes only the coordinate's current version in `latest`, and only
/// when that version is not newer than the deletion; older versions stay.
pub(super) fn applies(
    target: &DeletionTarget,
    event: &Event,
    latest: &BTreeMap<Coordinate, EventRank>,
) -> bool {
    match target {
        DeletionTarget::Id { id, author } => *id == event.id && *author == event.pubkey,
        DeletionTarget::Coordinate { coordinate, before } => {
            event.created_at <= *before
                && latest
                    .get(coordinate)
                    .is_some_and(|current| current.id == event.id)
        }
    }
}

/// A plain workload oracle for the measurement harnesses: matching current events, newest
/// first, with each filter's limit applied after relay admission. `replaced` versions are kept
/// only for filters naming their ID; `removed` ones never.
pub(super) fn select_records(
    input: Vec<EventRecord>,
    filters: &[Filter],
    admitted_relays: Option<&BTreeSet<RelayUrl>>,
    replaced: &BTreeSet<EventId>,
    removed: &BTreeSet<EventId>,
) -> Vec<EventRecord> {
    let mut records = BTreeMap::<EventId, EventRecord>::new();
    for record in input {
        records
            .entry(record.id())
            .and_modify(|held| merge_record(held, &record))
            .or_insert(record);
    }
    let mut latest = BTreeMap::<Coordinate, EventRank>::new();
    for record in records.values() {
        if let Some(coordinate) = record.event().coordinate() {
            latest
                .entry(coordinate)
                .and_modify(|latest| {
                    if EventRank::of(record.event()).newer_than(*latest) {
                        *latest = EventRank::of(record.event());
                    }
                })
                .or_insert_with(|| EventRank::of(record.event()));
        }
    }
    let mut records: Vec<_> = records
        .into_values()
        .filter(|record| {
            !expired(record.event(), Timestamp::now())
                && !removed.contains(&record.id())
                && admitted_relays
                    .is_none_or(|relays| record.relays().keys().any(|relay| relays.contains(relay)))
        })
        .collect();
    records.sort_by(|left, right| {
        right
            .event()
            .created_at
            .cmp(&left.event().created_at)
            .then_with(|| left.id().cmp(&right.id()))
    });
    let mut included = BTreeSet::new();
    for filter in filters {
        included.extend(
            records
                .iter()
                .filter(|record| {
                    matches_filter(record.event(), filter)
                        && (filter
                            .ids
                            .as_ref()
                            .is_some_and(|ids| ids.contains(&record.id()))
                            || (!replaced.contains(&record.id())
                                && !record.event().coordinate().is_some_and(|coordinate| {
                                    latest.get(&coordinate).is_some_and(|newer| {
                                        newer.newer_than(EventRank::of(record.event()))
                                    })
                                })))
                })
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(EventRecord::id),
        );
    }
    records
        .into_iter()
        .filter(|record| included.contains(&record.id()))
        .collect()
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
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventRecord>> {
        self.store.versions(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &nostr::prelude::PublicKey) -> Option<bool> {
        self.store.is_deleted(id, author)
    }
    fn write(&self, update: CacheWrite) {
        self.store.write(update);
    }
}

/// Opens `FavaObservations` over a `FavaEvents` reading `cache`.
pub(super) fn observations(cache: Arc<dyn EventCache>) -> TestObservations {
    TestObservations(FavaObservations::new(FavaEvents::new(cache)))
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
    /// Events the app received and still holds; the only thing keeping them interned.
    app: std::sync::Mutex<Vec<Arc<Event>>>,
}
impl Source {
    pub(super) fn new() -> Self {
        let cache = TestCache::new();
        let views = observations(cache.clone());
        Self {
            cache,
            views,
            app: Default::default(),
        }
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
            latest.insert(coordinate, Some(winner));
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
            ..Default::default()
        });
        // `FavaEvents` interns every event it delivers, and the app that received it keeps it.
        // Reading it back does the same here, without counting as a source read.
        let delivered = self.views.events.query(&[Filter::new().id(record.id())]);
        self.cache.reads.fetch_sub(1, Ordering::Relaxed);
        self.app
            .lock()
            .unwrap()
            .extend(delivered.into_iter().map(|record| record.event));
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
