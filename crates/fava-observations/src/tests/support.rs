//! Test fixtures: a real `FavaEvents` over an in-memory SQLite cache, observed by a real
//! `FavaObservations`.

use crate::*;
use fava_event_model::{CoordinateState, DeletionTarget, EventWithRelays, merge};
use fava_event_store::{CacheError, EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{Coordinate, matches_filter};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

/// A plain workload oracle for the measurement harnesses: the events matching `filters`,
/// newest first, with each filter's limit applied after relay admission. It resolves no
/// replacement, deletion or expiry: the caller states in `hidden` the events the workload
/// replaces or deletes by construction, and they never appear.
pub(super) fn plain_selection(
    input: Vec<EventWithRelays>,
    filters: &[FilterSnapshot],
    admitted_relays: Option<&BTreeSet<RelayUrl>>,
    hidden: &BTreeSet<EventId>,
) -> Vec<EventWithRelays> {
    let mut records = BTreeMap::<EventId, EventWithRelays>::new();
    for record in input {
        records
            .entry(record.id())
            .and_modify(|held| merge(held, &record))
            .or_insert(record);
    }
    let mut records: Vec<_> = records
        .into_values()
        .filter(|record| {
            !hidden.contains(&record.id())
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
                .filter(|record| matches_filter(&record.event, filter))
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(EventWithRelays::id),
        );
    }
    records
        .into_iter()
        .filter(|record| included.contains(&record.id()))
        .collect()
}

/// The ID `Source::settle` stops to learn that the `FavaEvents` worker has finished every
/// earlier input.
fn settle_id() -> EventId {
    EventId::from_byte_array([0; 32])
}

/// The SQLite cache, counting reads and able to hide records as if the cache had evicted them.
pub(super) struct TestCache {
    store: EventStore<SqliteStoreBackend>,
    pub(super) reads: AtomicUsize,
    worker_thread: std::sync::OnceLock<std::thread::ThreadId>,
    hidden: Mutex<BTreeSet<EventId>>,
    settled: mpsc::Sender<()>,
    settling: Mutex<mpsc::Receiver<()>>,
}
impl TestCache {
    pub(super) fn new() -> Arc<Self> {
        let (settled, settling) = mpsc::channel();
        Arc::new(Self {
            store: EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()),
            reads: AtomicUsize::new(0),
            worker_thread: std::sync::OnceLock::new(),
            hidden: Mutex::default(),
            settled,
            settling: Mutex::new(settling),
        })
    }

    /// Returns once the `events` worker has finished every earlier input: it handles inputs in
    /// order, and stopping a record the cache does not hold only reads the cache. `events` reads
    /// this cache, directly or through a wrapper that forwards reads.
    pub(super) fn settle(&self, events: &FavaEvents) {
        events.stop_callback()(settle_id());
        self.settling
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("fava-events worker did not settle");
    }
}
impl EventCache for TestCache {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        if let [filter] = filters
            && filter
                .ids
                .as_ref()
                .is_some_and(|ids| ids.contains(&settle_id()))
        {
            let _ = self.worker_thread.set(std::thread::current().id());
            self.settled.send(()).unwrap();
            return Ok(Vec::new());
        }
        if self.worker_thread.get() != Some(&std::thread::current().id()) {
            self.reads.fetch_add(1, Ordering::Relaxed);
        }
        let hidden = self.hidden.lock().unwrap();
        let mut records = self.store.query(filters, admitted)?;
        records.retain(|record| !hidden.contains(&record.id()));
        Ok(records)
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
        self.store.latest(coordinate)
    }
    fn is_deleted(
        &self,
        id: &EventId,
        author: &fava_primitives::PublicKey,
    ) -> Result<bool, CacheError> {
        self.store.is_deleted(id, author)
    }
    fn count(&self) -> Result<u64, CacheError> {
        self.store.count()
    }
    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.store.set_intended_relays(id, relays);
    }
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.store.intended_relays(id)
    }
    fn write(&self, change: &[EventChange]) {
        self.store.write(change);
    }
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.store.stop(stopped, unmark);
    }
    fn flush(&self) {
        self.store.flush();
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
/// A change listing `added` and `removed`.
pub(super) fn observed(added: &[&Arc<Event>], removed: &[EventId]) -> ObservationChange {
    ObservationChange {
        added_or_updated: added.iter().map(|event| Arc::clone(event)).collect(),
        removed: removed.iter().copied().collect(),
    }
}
impl TestObservations {
    pub(super) fn observe(
        &self,
        filters: impl AsInput,
        admitted: Option<BTreeSet<RelayUrl>>,
    ) -> CollectedObservation {
        self.observe_with(filters, admitted, true)
    }

    pub(super) fn observe_with(
        &self,
        filters: impl AsInput,
        admitted: Option<BTreeSet<RelayUrl>>,
        backfill: bool,
    ) -> CollectedObservation {
        let events = Arc::new(Value::new(Arc::<[Arc<Event>]>::from([])));
        let output = Arc::clone(&events);
        let observation = self.0.observe(
            filters.input(),
            admitted,
            backfill,
            Arc::new(move |change| {
                let mut selected: Vec<_> = output.live().snapshot().iter().cloned().collect();
                for id in change.removed {
                    selected.retain(|event| event.id != id);
                }
                for event in change.added_or_updated {
                    selected.retain(|known| known.id != event.id);
                    selected.push(event);
                }
                selected.sort_by_key(|event| (std::cmp::Reverse(event.created_at), event.id));
                output.set(Arc::from(selected)).unwrap();
                ObservationAdmission::Accepted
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

/// Stored events behind a real `FavaEvents`. `put` and `remove` go through it, so the
/// observations receive the changes it resolves.
pub(super) struct Source {
    pub(super) cache: Arc<TestCache>,
    pub(super) views: TestObservations,
}
impl Source {
    pub(super) fn new() -> Self {
        let cache = TestCache::new();
        let views = observations(cache.clone());
        let source = Self { cache, views };
        source.settle();
        source
    }

    pub(super) fn reads(&self) -> usize {
        self.cache.reads.load(Ordering::Relaxed)
    }

    /// Stores `record` without any change reaching the observations.
    pub(super) fn store(&self, record: EventWithRelays) {
        self.cache.write(&[EventChange {
            event: Some(record),
            ..Default::default()
        }]);
    }

    /// Hides every stored record from later reads, as if the cache had evicted them.
    pub(super) fn evict(&self) {
        let all = self
            .cache
            .store
            .query(&[FilterSnapshot::new()], None)
            .unwrap();
        self.cache
            .hidden
            .lock()
            .unwrap()
            .extend(all.iter().map(EventWithRelays::id));
    }

    /// Hands `record` to the real `FavaEvents`, which resolves replacement, deletion and expiry,
    /// and returns once the observations have received the resulting change.
    pub(super) fn put(&self, record: EventWithRelays) {
        self.views.events.accept(record);
        self.settle();
    }

    /// Hands a trusted local `record` (such as an unsigned draft) to `FavaEvents`.
    pub(super) fn put_local(&self, record: EventWithRelays) {
        self.views.events.accept_local(record);
        self.settle();
    }

    pub(super) fn intend(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.views.events.intention_callback()(id, relays);
        self.settle();
    }

    fn settle(&self) {
        self.cache.settle(&self.views.events);
    }

    /// Stops publishing the unconfirmed `id`: `FavaEvents` removes it and gives back the version
    /// it replaced.
    pub(super) fn remove(&self, id: EventId) {
        self.views.events.stop_callback()(id);
        self.settle();
    }
}

/// Test inputs: the plain snapshot lists these tests were written with, as fixed inputs.
pub(super) trait AsInput {
    fn input(self) -> Live<Vec<FilterSnapshot>>;
}
impl AsInput for FilterSnapshot {
    fn input(self) -> Live<Vec<FilterSnapshot>> {
        Live::fixed(vec![self])
    }
}
impl AsInput for Vec<FilterSnapshot> {
    fn input(self) -> Live<Vec<FilterSnapshot>> {
        Live::fixed(self)
    }
}
impl<const N: usize> AsInput for [FilterSnapshot; N] {
    fn input(self) -> Live<Vec<FilterSnapshot>> {
        Live::fixed(Vec::from(self))
    }
}
/// A filter list the test changes later.
impl AsInput for &Value<Vec<FilterSnapshot>> {
    fn input(self) -> Live<Vec<FilterSnapshot>> {
        self.live()
    }
}

/// Reads `filters` once.
pub(super) fn read(
    views: &FavaObservations,
    filters: &[FilterSnapshot],
    admitted: Option<&BTreeSet<RelayUrl>>,
) -> Vec<Arc<Event>> {
    views.query(filters, admitted).unwrap()
}
