//! Test fixtures: a real `FavaEvents` over an in-memory SQLite cache, observed by a real
//! `FavaObservations`.

use super::*;
use fava_event_model::{
    CoordinateState, DeletionTarget, EventRank, EventWithRelays, expired, matches_filter, merge,
};
use fava_event_store::{EventCache, EventStore};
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
    input: Vec<EventWithRelays>,
    filters: &[Filter],
    admitted_relays: Option<&BTreeSet<RelayUrl>>,
    replaced: &BTreeSet<EventId>,
    removed: &BTreeSet<EventId>,
) -> Vec<EventWithRelays> {
    let mut records = BTreeMap::<EventId, EventWithRelays>::new();
    for record in input {
        records
            .entry(record.id())
            .and_modify(|held| merge(held, &record))
            .or_insert(record);
    }
    let mut latest = BTreeMap::<Coordinate, EventRank>::new();
    for record in records.values() {
        if let Some(coordinate) = record.event.coordinate() {
            latest
                .entry(coordinate)
                .and_modify(|latest| {
                    if EventRank::of(&record.event).newer_than(*latest) {
                        *latest = EventRank::of(&record.event);
                    }
                })
                .or_insert_with(|| EventRank::of(&record.event));
        }
    }
    let mut records: Vec<_> = records
        .into_values()
        .filter(|record| {
            !expired(&record.event, Timestamp::now())
                && !removed.contains(&record.id())
                && admitted_relays.is_none_or(|relays| !record.relays.is_disjoint(relays))
        })
        .collect();
    records.sort_by(|left, right| {
        right
            .event
            .created_at
            .cmp(&left.event.created_at)
            .then_with(|| left.id().cmp(&right.id()))
    });
    let mut included = BTreeSet::new();
    for filter in filters {
        included.extend(
            records
                .iter()
                .filter(|record| {
                    matches_filter(&record.event, filter)
                        && (filter
                            .ids
                            .as_ref()
                            .is_some_and(|ids| ids.contains(&record.id()))
                            || (!replaced.contains(&record.id())
                                && !record.event.coordinate().is_some_and(|coordinate| {
                                    latest.get(&coordinate).is_some_and(|newer| {
                                        newer.newer_than(EventRank::of(&record.event))
                                    })
                                })))
                })
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(EventWithRelays::id),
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
    fn query(&self, filters: &[Filter]) -> Vec<EventWithRelays> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let hidden = self.hidden.lock().unwrap();
        let mut records = self.store.query(filters);
        records.retain(|record| !hidden.contains(&record.id()));
        records
    }
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState> {
        self.store.latest(coordinate)
    }
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventWithRelays>> {
        self.store.versions(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &nostr::prelude::PublicKey) -> Option<bool> {
        self.store.is_deleted(id, author)
    }
    fn write(&self, change: &EventChange) {
        self.store.write(change);
    }
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) {
        self.store.stop(stopped, restored);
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
    pub(super) fn store(&self, record: EventWithRelays) {
        self.cache.write(&EventChange {
            event: Some(record),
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
            .extend(all.iter().map(EventWithRelays::id));
    }

    pub(super) fn put(&self, record: EventWithRelays) {
        let event = &record.event;
        let mut superseded = false;
        let mut replaces = Vec::new();
        if event.coordinate().is_some()
            && let Some(known) = self
                .cache
                .latest(&event.coordinate().unwrap())
                .and_then(|state| state.latest)
        {
            let incoming = EventRank::of(event);
            if known.newer_than(incoming) {
                superseded = true;
            } else if incoming.newer_than(known) {
                replaces.push(known.id);
            }
        }
        let deletes: BTreeSet<_> = fava_event_model::deletion_targets(event)
            .iter()
            .flat_map(|target| match target {
                DeletionTarget::Id { id, author } => self
                    .cache
                    .store
                    .query(&[Filter::new().id(*id)])
                    .into_iter()
                    .filter(|held| held.event.pubkey == *author)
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
        let mut change = EventChange {
            event: Some(record),
            superseded,
            replaces,
            deletes: deletes.into_iter().collect(),
        };
        self.cache.write(&change);
        // `FavaEvents` delivers the copy it interned; reading the record back through it gets
        // that copy. This read is the harness's, not the observations'.
        let delivered = change.event.as_mut().unwrap();
        if let Some(interned) = self
            .views
            .events
            .query(&[Filter::new().id(delivered.event.id)])
            .pop()
        {
            delivered.event = interned.event;
        }
        self.cache.reads.fetch_sub(1, Ordering::Relaxed);
        self.views.update(change);
    }

    pub(super) fn remove(&self, id: EventId) {
        self.cache.write(&EventChange {
            deletes: vec![id],
            ..Default::default()
        });
        self.views.update(EventChange {
            deletes: vec![id],
            ..Default::default()
        });
    }
}
