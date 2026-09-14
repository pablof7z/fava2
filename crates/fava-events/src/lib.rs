//! Verified event ingestion and filtered change streams over an event store.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

pub use fava_event_model::{Delivery, EventRecord, Source};
use fava_event_store::EventStore;
use fava_live::{Live, Value};
use nostr::prelude::{
    Coordinate, Event, EventId, Filter, Kind, MatchEventOptions, SingleLetterTag, Timestamp,
};

const VERSIONS_CAPACITY: usize = 4_096;
const RECENT_CAPACITY: usize = 4_096;

/// Failure while accepting one delivery.
#[derive(Debug)]
pub enum AcceptError<E> {
    /// The event id does not describe the event body.
    BadId,
    /// The event signature is invalid.
    BadSignature,
    /// This Events owner has been shut down.
    Closed,
    /// The event store rejected an operation.
    Store(E),
}

impl<E: fmt::Display> fmt::Display for AcceptError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadId => formatter.write_str("event id does not match its body"),
            Self::BadSignature => formatter.write_str("event signature is invalid"),
            Self::Closed => formatter.write_str("Events owner is closed"),
            Self::Store(error) => write!(formatter, "event store: {error}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for AcceptError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::BadId | Self::BadSignature | Self::Closed => None,
        }
    }
}

/// A change queued for a [`Watch`].
#[derive(Clone, Debug)]
pub enum Change {
    /// A matching event was ingested.
    Added(EventRecord),
    /// A previously visible event was replaced or deleted.
    Removed(EventId),
}

struct WatchShared {
    filters: Vec<Filter>,
    changes: Mutex<WatchChanges>,
    signal: Value<u64>,
}

#[derive(Default)]
struct WatchChanges {
    queued: Vec<Change>,
    total: u64,
}

impl WatchShared {
    fn offer(&self, changes: impl IntoIterator<Item = Change>) {
        let notification = {
            let mut state = self.changes.lock().expect("watch queue lock poisoned");
            let before = state.queued.len();
            state.queued.extend(changes);
            let added = state.queued.len() - before;
            if added == 0 {
                return;
            }
            state.total = state.total.saturating_add(added as u64);
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }

    fn matches(&self, event: &Event) -> bool {
        self.filters
            .iter()
            .any(|filter| filter.match_event(event, MatchEventOptions::default()))
    }

    fn could_match(&self, version: Version, coordinate: &Coordinate) -> bool {
        self.filters
            .iter()
            .any(|filter| filter_could_match(filter, version, coordinate))
    }
}

/// A filtered event stream whose opening matches are returned by [`Events::watch`].
///
/// The watch retains only its filters and changes that have not yet been
/// drained. Dropping it unregisters it from its Events owner.
pub struct Watch {
    shared: Arc<WatchShared>,
}

impl Watch {
    /// Takes every queued change in arrival order.
    pub fn drain(&self) -> Vec<Change> {
        std::mem::take(
            &mut self
                .shared
                .changes
                .lock()
                .expect("watch queue lock poisoned")
                .queued,
        )
    }

    /// Returns a live monotonic count that changes when new changes are queued.
    pub fn live(&self) -> Live<u64> {
        self.shared.signal.live()
    }
}

#[derive(Clone, Copy)]
struct Version {
    created_at: Timestamp,
    id: EventId,
}

impl Version {
    fn of(event: &Event) -> Self {
        Self {
            created_at: event.created_at,
            id: event.id,
        }
    }

    fn is_newer_than(self, other: Self) -> bool {
        self.created_at > other.created_at
            || (self.created_at == other.created_at && self.id < other.id)
    }
}

struct LruMap<K, V> {
    capacity: usize,
    entries: BTreeMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Clone + Ord, V: Clone> LruMap<K, V> {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: BTreeMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        let value = self.entries.get(key).cloned()?;
        self.touch(key.clone());
        Some(value)
    }

    fn insert(&mut self, key: K, value: V) {
        self.entries.insert(key.clone(), value);
        self.touch(key);
        while self.entries.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }

    fn touch(&mut self, key: K) {
        self.order.retain(|candidate| candidate != &key);
        self.order.push_back(key);
    }
}

struct EventsInner<S> {
    store: S,
    versions: Mutex<LruMap<Coordinate, Version>>,
    recent: Mutex<LruMap<EventId, ()>>,
    watches: Mutex<Vec<Weak<WatchShared>>>,
    closed: AtomicBool,
}

impl<S> Drop for EventsInner<S> {
    fn drop(&mut self) {
        for watch in self
            .watches
            .get_mut()
            .expect("watch registry lock poisoned")
            .drain(..)
            .filter_map(|watch| watch.upgrade())
        {
            watch.signal.close();
        }
    }
}

/// Verified event ingestion and filtered observation over a mandatory store.
pub struct Events<S: EventStore> {
    inner: Arc<EventsInner<S>>,
}

impl<S: EventStore> Clone for Events<S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<S: EventStore> Events<S> {
    /// Creates an Events owner over `store`.
    pub fn new(store: S) -> Self {
        Self {
            inner: Arc::new(EventsInner {
                store,
                versions: Mutex::new(LruMap::new(VERSIONS_CAPACITY)),
                recent: Mutex::new(LruMap::new(RECENT_CAPACITY)),
                watches: Mutex::new(Vec::new()),
                closed: AtomicBool::new(false),
            }),
        }
    }

    /// Accepts one delivered event according to the Nostr ingest rules.
    pub fn accept(&self, delivery: Delivery) -> Result<(), AcceptError<S::Error>> {
        if self.inner.closed.load(Ordering::Acquire) {
            return Err(AcceptError::Closed);
        }

        let event = delivery.event.as_ref();
        if event.kind.is_ephemeral() {
            if self
                .inner
                .recent
                .lock()
                .expect("recent event lock poisoned")
                .get(&event.id)
                .is_some()
            {
                return Ok(());
            }
            verify(event)?;
            self.inner
                .recent
                .lock()
                .expect("recent event lock poisoned")
                .insert(event.id, ());
            self.stream_added(record(&delivery));
            return Ok(());
        }

        if self
            .inner
            .store
            .has_event_id(&event.id)
            .map_err(AcceptError::Store)?
        {
            self.inner
                .store
                .save(std::slice::from_ref(&delivery))
                .map_err(AcceptError::Store)?;
            return Ok(());
        }

        if let Some(coordinate) = event.coordinate() {
            let previous = self.best_version(&coordinate)?;
            let incoming = Version::of(event);
            if previous.is_some_and(|best| !incoming.is_newer_than(best)) {
                return Ok(());
            }

            verify(event)?;
            self.inner
                .store
                .save(std::slice::from_ref(&delivery))
                .map_err(AcceptError::Store)?;
            self.remember_version(coordinate.clone(), incoming);
            self.stream_replacement(record(&delivery), previous, &coordinate);
            return Ok(());
        }

        if event.kind == Kind::EventDeletion {
            verify(event)?;
            let targets = self.deletion_targets(event)?;
            self.inner
                .store
                .save(std::slice::from_ref(&delivery))
                .map_err(AcceptError::Store)?;
            self.stream_deletion(record(&delivery), targets);
            return Ok(());
        }

        verify(event)?;
        self.inner
            .store
            .save(std::slice::from_ref(&delivery))
            .map_err(AcceptError::Store)?;
        self.stream_added(record(&delivery));
        Ok(())
    }

    /// Opens a filtered watch and returns it with every current stored match.
    pub fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), S::Error> {
        let shared = Arc::new(WatchShared {
            filters: filters.clone(),
            changes: Mutex::new(WatchChanges::default()),
            signal: Value::new(0),
        });
        let matches = {
            let mut watches = self
                .inner
                .watches
                .lock()
                .expect("watch registry lock poisoned");
            watches.retain(|watch| watch.strong_count() != 0);
            watches.push(Arc::downgrade(&shared));
            self.inner.store.query(&filters, None)?
        };
        if self.inner.closed.load(Ordering::Acquire) {
            shared.signal.close();
        }
        Ok((Watch { shared }, matches))
    }

    /// Stops admission and closes every current watch.
    pub fn shutdown(&self) {
        if self.inner.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let watches = std::mem::take(
            &mut *self
                .inner
                .watches
                .lock()
                .expect("watch registry lock poisoned"),
        );
        for watch in watches.into_iter().filter_map(|watch| watch.upgrade()) {
            watch.signal.close();
        }
    }

    fn best_version(
        &self,
        coordinate: &Coordinate,
    ) -> Result<Option<Version>, AcceptError<S::Error>> {
        if let Some(version) = self
            .inner
            .versions
            .lock()
            .expect("versions lock poisoned")
            .get(coordinate)
        {
            return Ok(Some(version));
        }

        let filter = Filter::from(coordinate);
        let best = self
            .inner
            .store
            .query(&[filter], None)
            .map_err(AcceptError::Store)?
            .into_iter()
            .filter(|record| record.event().coordinate().as_ref() == Some(coordinate))
            .map(|record| Version::of(record.event()))
            .reduce(|best, candidate| {
                if candidate.is_newer_than(best) {
                    candidate
                } else {
                    best
                }
            });
        if let Some(best) = best {
            self.remember_version(coordinate.clone(), best);
        }
        Ok(best)
    }

    fn remember_version(&self, coordinate: Coordinate, version: Version) {
        let mut versions = self.inner.versions.lock().expect("versions lock poisoned");
        if versions
            .get(&coordinate)
            .is_none_or(|known| version.is_newer_than(known))
        {
            versions.insert(coordinate, version);
        }
    }

    fn deletion_targets(
        &self,
        deletion: &Event,
    ) -> Result<Vec<EventRecord>, AcceptError<S::Error>> {
        let mut targets = BTreeMap::new();
        let ids: BTreeSet<_> = deletion.tags.event_ids().collect();
        if !ids.is_empty() {
            for record in self
                .inner
                .store
                .query(&[Filter::new().ids(ids).author(deletion.pubkey)], None)
                .map_err(AcceptError::Store)?
            {
                if fava_event_model::deletes(deletion, record.event()) {
                    targets.insert(record.event().id, record);
                }
            }
        }
        for coordinate in deletion
            .tags
            .coordinates()
            .filter(|coordinate| coordinate.public_key == deletion.pubkey)
        {
            let filter = Filter::from(&coordinate).until(deletion.created_at);
            for record in self
                .inner
                .store
                .query(&[filter], None)
                .map_err(AcceptError::Store)?
            {
                if fava_event_model::deletes(deletion, record.event()) {
                    targets.insert(record.event().id, record);
                }
            }
        }
        Ok(targets.into_values().collect())
    }

    fn watches(&self) -> Vec<Arc<WatchShared>> {
        let mut watches = self
            .inner
            .watches
            .lock()
            .expect("watch registry lock poisoned");
        watches.retain(|watch| watch.strong_count() != 0);
        watches.iter().filter_map(Weak::upgrade).collect()
    }

    fn stream_added(&self, record: EventRecord) {
        for watch in self.watches() {
            if watch.matches(record.event()) {
                watch.offer([Change::Added(record.clone())]);
            }
        }
    }

    fn stream_replacement(
        &self,
        record: EventRecord,
        previous: Option<Version>,
        coordinate: &Coordinate,
    ) {
        for watch in self.watches() {
            let mut changes = Vec::with_capacity(2);
            if watch.matches(record.event()) {
                changes.push(Change::Added(record.clone()));
            }
            if let Some(previous) = previous
                && watch.could_match(previous, coordinate)
            {
                changes.push(Change::Removed(previous.id));
            }
            watch.offer(changes);
        }
    }

    fn stream_deletion(&self, deletion: EventRecord, targets: Vec<EventRecord>) {
        for watch in self.watches() {
            let mut changes = Vec::with_capacity(targets.len() + 1);
            if watch.matches(deletion.event()) {
                changes.push(Change::Added(deletion.clone()));
            }
            changes.extend(
                targets
                    .iter()
                    .filter(|target| watch.matches(target.event()))
                    .map(|target| Change::Removed(target.event().id)),
            );
            watch.offer(changes);
        }
    }
}

fn verify<E>(event: &Event) -> Result<(), AcceptError<E>> {
    if !event.verify_id() {
        return Err(AcceptError::BadId);
    }
    if !event.verify_signature() {
        return Err(AcceptError::BadSignature);
    }
    Ok(())
}

fn record(delivery: &Delivery) -> EventRecord {
    EventRecord::new(Arc::clone(&delivery.event), [delivery.source.clone()])
}

fn filter_could_match(filter: &Filter, version: Version, coordinate: &Coordinate) -> bool {
    filter
        .ids
        .as_ref()
        .is_none_or(|ids| ids.is_empty() || ids.contains(&version.id))
        && filter
            .authors
            .as_ref()
            .is_none_or(|authors| authors.is_empty() || authors.contains(&coordinate.public_key))
        && filter
            .kinds
            .as_ref()
            .is_none_or(|kinds| kinds.is_empty() || kinds.contains(&coordinate.kind))
        && filter.since.is_none_or(|since| version.created_at >= since)
        && filter.until.is_none_or(|until| version.created_at <= until)
        && filter
            .generic_tags
            .get(&SingleLetterTag::LOWERCASE_D)
            .is_none_or(|identifiers| identifiers.contains(&coordinate.identifier))
}
