//! Verified event ingestion and filtered change streams over an event store.

mod matcher;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

pub use fava_event_model::{Delivery, EventRecord, SearchProvenance, Source};
use fava_event_store::EventStore;
use fava_live::{Live, Value};
use imbl::OrdMap;
use matcher::{Matcher, WatchId};
use nostr::prelude::{
    Coordinate, Event, EventId, Filter, Kind, MatchEventOptions, SingleLetterTag, Timestamp,
};

const VERSIONS_CAPACITY: usize = 4_096;
const RECENT_CAPACITY: usize = 4_096;

#[cfg(test)]
static VERIFICATION_ATTEMPTS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum AcceptError<E> {
    BadId,
    BadSignature,
    Closed,
    Store(Arc<E>),
}

impl<E: fmt::Display> fmt::Display for AcceptError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadId => f.write_str("event id does not match its body"),
            Self::BadSignature => f.write_str("event signature is invalid"),
            Self::Closed => f.write_str("Events owner is closed"),
            Self::Store(error) => write!(f, "event store: {error}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for AcceptError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Change {
    Added(EventRecord),
    Removed(EventId),
}

pub struct Drained {
    pub changes: Vec<Change>,
    pub current: OrdMap<EventId, EventRecord>,
}

impl std::ops::Deref for Drained {
    type Target = [Change];

    fn deref(&self) -> &Self::Target {
        &self.changes
    }
}

impl IntoIterator for Drained {
    type Item = Change;
    type IntoIter = std::vec::IntoIter<Change>;

    fn into_iter(self) -> Self::IntoIter {
        self.changes.into_iter()
    }
}

type Query = dyn Fn(&[Filter]) -> Result<Vec<EventRecord>, String> + Send + Sync;

struct WatchShared {
    id: WatchId,
    state: Mutex<WatchState>,
    signal: Value<u64>,
    query: Arc<Query>,
}

struct WatchState {
    filters: Vec<Filter>,
    current: OrdMap<EventId, EventRecord>,
    pending: BTreeMap<EventId, Change>,
    ephemeral: Vec<EventRecord>,
    total: u64,
}

impl WatchShared {
    fn offer_added(&self, record: EventRecord, ephemeral: bool) {
        let notification = {
            let mut state = self.state.lock().expect("watch state lock poisoned");
            if !state
                .filters
                .iter()
                .any(|filter| filter.match_event(record.event(), MatchEventOptions::default()))
            {
                return;
            }
            if ephemeral {
                state.ephemeral.push(record);
            } else {
                let id = record.event().id;
                if state.current.contains_key(&id) {
                    return;
                }
                state.current.insert(id, record.clone());
                if matches!(state.pending.get(&id), Some(Change::Removed(_))) {
                    state.pending.remove(&id);
                } else {
                    state.pending.insert(id, Change::Added(record));
                }
            }
            state.total = state.total.saturating_add(1);
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }

    fn offer_removed(&self, id: EventId) {
        let notification = {
            let mut state = self.state.lock().expect("watch state lock poisoned");
            if state.current.remove(&id).is_none() {
                return;
            }
            if matches!(state.pending.get(&id), Some(Change::Added(_))) {
                state.pending.remove(&id);
            } else {
                state.pending.insert(id, Change::Removed(id));
            }
            state.total = state.total.saturating_add(1);
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }

    fn could_match(&self, version: Version, coordinate: &Coordinate) -> bool {
        self.state
            .lock()
            .expect("watch state lock poisoned")
            .filters
            .iter()
            .any(|filter| filter_could_match(filter, version, coordinate))
    }
}

struct Registry {
    matcher: Mutex<Matcher>,
    watches: Mutex<HashMap<WatchId, Weak<WatchShared>>>,
    next_watch: AtomicU64,
}

impl Registry {
    fn new() -> Self {
        Self {
            matcher: Mutex::new(Matcher::default()),
            watches: Mutex::new(HashMap::new()),
            next_watch: AtomicU64::new(1),
        }
    }

    fn register(&self, shared: &Arc<WatchShared>, filters: &[Filter]) {
        self.watches
            .lock()
            .expect("watch registry lock poisoned")
            .insert(shared.id, Arc::downgrade(shared));
        self.matcher
            .lock()
            .expect("matcher lock poisoned")
            .register(shared.id, filters);
    }

    fn matching(&self, event: &Event) -> Vec<Arc<WatchShared>> {
        let ids = self
            .matcher
            .lock()
            .expect("matcher lock poisoned")
            .matching(event);
        let mut watches = self.watches.lock().expect("watch registry lock poisoned");
        let mut found = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(watch) = watches.get(&id).and_then(Weak::upgrade) {
                found.push(watch);
            } else {
                watches.remove(&id);
            }
        }
        found
    }

    fn all(&self) -> Vec<Arc<WatchShared>> {
        let mut watches = self.watches.lock().expect("watch registry lock poisoned");
        watches.retain(|_, watch| watch.strong_count() != 0);
        watches.values().filter_map(Weak::upgrade).collect()
    }

    fn unregister(&self, watch: WatchId) {
        self.watches
            .lock()
            .expect("watch registry lock poisoned")
            .remove(&watch);
        self.matcher
            .lock()
            .expect("matcher lock poisoned")
            .unregister_watch(watch);
    }
}

pub struct Watch {
    shared: Arc<WatchShared>,
    registry: Arc<Registry>,
}

impl Watch {
    pub fn current(&self) -> OrdMap<EventId, EventRecord> {
        self.shared
            .state
            .lock()
            .expect("watch state lock poisoned")
            .current
            .clone()
    }

    pub fn drain(&self) -> Drained {
        let (pending, ephemeral, current) = {
            let mut state = self.shared.state.lock().expect("watch state lock poisoned");
            (
                std::mem::take(&mut state.pending),
                std::mem::take(&mut state.ephemeral),
                state.current.clone(),
            )
        };
        let (mut added, removed): (Vec<_>, Vec<_>) = pending
            .into_values()
            .partition(|change| matches!(change, Change::Added(_)));
        added.extend(ephemeral.into_iter().map(Change::Added));
        added.extend(removed);
        Drained {
            changes: added,
            current,
        }
    }

    pub fn refilter(&self, filters: Vec<Filter>) -> Result<(), String> {
        self.registry
            .matcher
            .lock()
            .expect("matcher lock poisoned")
            .register(self.shared.id, &filters);
        let mut state = self.shared.state.lock().expect("watch state lock poisoned");
        let old = state.filters.clone();
        let queries = refilter_queries(&old, &filters);
        let records = if queries.is_empty() {
            Vec::new()
        } else {
            match (self.shared.query)(&queries) {
                Ok(records) => records,
                Err(error) => {
                    drop(state);
                    self.registry
                        .matcher
                        .lock()
                        .expect("matcher lock poisoned")
                        .unregister(self.shared.id, &filters);
                    return Err(error);
                }
            }
        };
        state.filters = filters.clone();
        let removed: Vec<_> = state
            .current
            .iter()
            .filter(|(_, record)| {
                !filters
                    .iter()
                    .any(|filter| filter.match_event(record.event(), MatchEventOptions::default()))
            })
            .map(|(id, _)| *id)
            .collect();
        let mut changed = false;
        for id in removed {
            state.current.remove(&id);
            if matches!(state.pending.get(&id), Some(Change::Added(_))) {
                state.pending.remove(&id);
            } else {
                state.pending.insert(id, Change::Removed(id));
            }
            changed = true;
        }
        for record in records {
            let id = record.event().id;
            if !state.current.contains_key(&id) {
                state.current.insert(id, record.clone());
                if matches!(state.pending.get(&id), Some(Change::Removed(_))) {
                    state.pending.remove(&id);
                } else {
                    state.pending.insert(id, Change::Added(record));
                }
                changed = true;
            }
        }
        let notification = if changed {
            state.total = state.total.saturating_add(1);
            self.shared.signal.replace(state.total).ok()
        } else {
            None
        };
        drop(state);
        self.registry
            .matcher
            .lock()
            .expect("matcher lock poisoned")
            .unregister(self.shared.id, &old);
        if let Some(notification) = notification {
            notification.notify();
        }
        Ok(())
    }

    pub fn live(&self) -> Live<u64> {
        self.shared.signal.live()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.registry.unregister(self.shared.id);
    }
}

struct SearchShared {
    provenance: SearchProvenance,
    state: Mutex<SearchState>,
    signal: Value<u64>,
}

struct SearchState {
    current: OrdMap<EventId, EventRecord>,
    pending: BTreeMap<EventId, Change>,
    ephemeral: Vec<EventRecord>,
    total: u64,
}

impl SearchShared {
    fn offer_added(&self, record: EventRecord, ephemeral: bool) {
        if !record.searches().contains(&self.provenance) {
            return;
        }
        let notification = {
            let mut state = self.state.lock().expect("search state lock poisoned");
            if ephemeral {
                state.ephemeral.push(record);
            } else {
                let id = record.event().id;
                if state.current.contains_key(&id) {
                    return;
                }
                state.current.insert(id, record.clone());
                if matches!(state.pending.get(&id), Some(Change::Removed(_))) {
                    state.pending.remove(&id);
                } else {
                    state.pending.insert(id, Change::Added(record));
                }
            }
            state.total = state.total.saturating_add(1);
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }

    fn offer_removed(&self, id: EventId) {
        let notification = {
            let mut state = self.state.lock().expect("search state lock poisoned");
            if state.current.remove(&id).is_none() {
                return;
            }
            if matches!(state.pending.get(&id), Some(Change::Added(_))) {
                state.pending.remove(&id);
            } else {
                state.pending.insert(id, Change::Removed(id));
            }
            state.total = state.total.saturating_add(1);
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }
}

#[derive(Default)]
struct SearchRegistry {
    searches: Mutex<BTreeMap<SearchProvenance, Vec<Weak<SearchShared>>>>,
}

impl SearchRegistry {
    fn register(&self, shared: &Arc<SearchShared>) {
        self.searches
            .lock()
            .expect("search registry lock poisoned")
            .entry(shared.provenance.clone())
            .or_default()
            .push(Arc::downgrade(shared));
    }

    fn matching(&self, provenances: &BTreeSet<SearchProvenance>) -> Vec<Arc<SearchShared>> {
        let mut searches = self.searches.lock().expect("search registry lock poisoned");
        let mut found = Vec::new();
        for provenance in provenances {
            if let Some(views) = searches.get_mut(provenance) {
                views.retain(|view| {
                    if let Some(view) = view.upgrade() {
                        found.push(view);
                        true
                    } else {
                        false
                    }
                });
            }
        }
        searches.retain(|_, views| !views.is_empty());
        found
    }

    fn all(&self) -> Vec<Arc<SearchShared>> {
        let mut searches = self.searches.lock().expect("search registry lock poisoned");
        let mut found = Vec::new();
        for views in searches.values_mut() {
            views.retain(|view| {
                if let Some(view) = view.upgrade() {
                    found.push(view);
                    true
                } else {
                    false
                }
            });
        }
        searches.retain(|_, views| !views.is_empty());
        found
    }
}

/// A live cache view of the events that answered one relay search.
pub struct Search {
    shared: Arc<SearchShared>,
}

impl Search {
    pub fn current(&self) -> OrdMap<EventId, EventRecord> {
        self.shared
            .state
            .lock()
            .expect("search state lock poisoned")
            .current
            .clone()
    }

    pub fn drain(&self) -> Drained {
        let (pending, ephemeral, current) = {
            let mut state = self
                .shared
                .state
                .lock()
                .expect("search state lock poisoned");
            (
                std::mem::take(&mut state.pending),
                std::mem::take(&mut state.ephemeral),
                state.current.clone(),
            )
        };
        let (mut added, removed): (Vec<_>, Vec<_>) = pending
            .into_values()
            .partition(|change| matches!(change, Change::Added(_)));
        added.extend(ephemeral.into_iter().map(Change::Added));
        added.extend(removed);
        Drained {
            changes: added,
            current,
        }
    }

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
    registry: Arc<Registry>,
    searches: Arc<SearchRegistry>,
    closed: AtomicBool,
}

impl<S> Drop for EventsInner<S> {
    fn drop(&mut self) {
        for watch in self.registry.all() {
            watch.signal.close();
        }
        for search in self.searches.all() {
            search.signal.close();
        }
    }
}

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

enum Stream {
    Added(EventRecord),
    Replacement(EventRecord, Option<Version>, Coordinate),
    Deletion(EventRecord, Vec<EventRecord>),
}

impl Stream {
    fn id(&self) -> EventId {
        match self {
            Self::Added(record) | Self::Replacement(record, ..) | Self::Deletion(record, ..) => {
                record.event().id
            }
        }
    }
}

impl<S: EventStore> Events<S> {
    pub fn new(store: S) -> Self {
        Self {
            inner: Arc::new(EventsInner {
                store,
                versions: Mutex::new(LruMap::new(VERSIONS_CAPACITY)),
                recent: Mutex::new(LruMap::new(RECENT_CAPACITY)),
                registry: Arc::new(Registry::new()),
                searches: Arc::new(SearchRegistry::default()),
                closed: AtomicBool::new(false),
            }),
        }
    }

    pub fn accept(&self, deliveries: &[Delivery]) -> Vec<Result<(), AcceptError<S::Error>>> {
        if self.inner.closed.load(Ordering::Acquire) {
            return deliveries
                .iter()
                .map(|_| Err(AcceptError::Closed))
                .collect();
        }
        let mut results: Vec<Option<Result<(), AcceptError<S::Error>>>> =
            deliveries.iter().map(|_| None).collect();
        let mut valid = Vec::new();
        let mut valid_indices = Vec::new();
        let mut provenance_updates = Vec::new();
        let mut streams = Vec::new();
        let mut planned_versions = BTreeMap::<Coordinate, Version>::new();
        let mut planned_records = Vec::<EventRecord>::new();

        for (index, delivery) in deliveries.iter().enumerate() {
            let event = delivery.event.as_ref();
            if event.kind.is_ephemeral() {
                let seen = self
                    .inner
                    .recent
                    .lock()
                    .expect("recent event lock poisoned")
                    .get(&event.id)
                    .is_some();
                if seen {
                    results[index] = Some(Ok(()));
                } else {
                    match verify(event) {
                        Ok(()) => {
                            self.inner
                                .recent
                                .lock()
                                .expect("recent event lock poisoned")
                                .insert(event.id, ());
                            self.stream_added(record(delivery), true);
                            results[index] = Some(Ok(()));
                        }
                        Err(error) => results[index] = Some(Err(error)),
                    }
                }
                continue;
            }
            match self.inner.store.has_event_id(&event.id) {
                Err(error) => {
                    results[index] = Some(Err(AcceptError::Store(Arc::new(error))));
                    continue;
                }
                Ok(true) => {
                    valid.push(delivery.clone());
                    valid_indices.push(index);
                    if !delivery.searches.is_empty() {
                        provenance_updates.push((index, delivery.event.id));
                    }
                    continue;
                }
                Ok(false) => {}
            }

            let stream = if let Some(coordinate) = event.coordinate() {
                let previous = if let Some(previous) = planned_versions.get(&coordinate).copied() {
                    Ok(Some(previous))
                } else {
                    self.best_version(&coordinate)
                };
                let previous = match previous {
                    Ok(previous) => previous,
                    Err(error) => {
                        results[index] = Some(Err(error));
                        continue;
                    }
                };
                let incoming = Version::of(event);
                if previous.is_some_and(|best| !incoming.is_newer_than(best)) {
                    results[index] = Some(Ok(()));
                    continue;
                }
                if let Err(error) = verify(event) {
                    results[index] = Some(Err(error));
                    continue;
                }
                planned_versions.insert(coordinate.clone(), incoming);
                Stream::Replacement(record(delivery), previous, coordinate)
            } else if event.kind == Kind::EventDeletion {
                if let Err(error) = verify(event) {
                    results[index] = Some(Err(error));
                    continue;
                }
                let mut targets = match self.deletion_targets(event) {
                    Ok(targets) => targets,
                    Err(error) => {
                        results[index] = Some(Err(error));
                        continue;
                    }
                };
                targets.extend(
                    planned_records
                        .iter()
                        .filter(|record| fava_event_model::deletes(event, record.event()))
                        .cloned(),
                );
                targets.sort_by_key(|target| target.event().id);
                targets.dedup_by_key(|target| target.event().id);
                Stream::Deletion(record(delivery), targets)
            } else {
                if let Err(error) = verify(event) {
                    results[index] = Some(Err(error));
                    continue;
                }
                Stream::Added(record(delivery))
            };
            let planned = match &stream {
                Stream::Added(record)
                | Stream::Replacement(record, ..)
                | Stream::Deletion(record, ..) => record.clone(),
            };
            planned_records.push(planned);
            valid.push(delivery.clone());
            valid_indices.push(index);
            streams.push((index, stream));
        }

        if !valid.is_empty() {
            if let Err(error) = self.inner.store.save(&valid) {
                let error = Arc::new(error);
                for index in valid_indices {
                    results[index] = Some(Err(AcceptError::Store(Arc::clone(&error))));
                }
                return results
                    .into_iter()
                    .map(|result| result.unwrap_or(Ok(())))
                    .collect();
            }
            for index in valid_indices {
                results[index] = Some(Ok(()));
            }
            for (index, id) in provenance_updates {
                match self.inner.store.query(&[Filter::new().id(id)], None) {
                    Ok(records) => {
                        for record in records {
                            for search in self.inner.searches.matching(record.searches()) {
                                search.offer_added(record.clone(), false);
                            }
                        }
                    }
                    Err(error) => results[index] = Some(Err(AcceptError::Store(Arc::new(error)))),
                }
            }
        }
        for (index, stream) in streams {
            match self.inner.store.has_event_id(&stream.id()) {
                Ok(true) => self.emit(stream),
                Ok(false) => {}
                Err(error) => results[index] = Some(Err(AcceptError::Store(Arc::new(error)))),
            }
        }
        results
            .into_iter()
            .map(|result| result.unwrap_or(Ok(())))
            .collect()
    }

    pub fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), S::Error> {
        let store = self.inner.store.clone();
        let query: Arc<Query> = Arc::new(move |filters| {
            store
                .query(filters, None)
                .map_err(|error| error.to_string())
        });
        let shared = Arc::new(WatchShared {
            id: self
                .inner
                .registry
                .next_watch
                .fetch_add(1, Ordering::Relaxed),
            state: Mutex::new(WatchState {
                filters: filters.clone(),
                current: OrdMap::new(),
                pending: BTreeMap::new(),
                ephemeral: Vec::new(),
                total: 0,
            }),
            signal: Value::new(0),
            query,
        });
        self.inner.registry.register(&shared, &filters);
        let matches = if filters.is_empty() {
            Vec::new()
        } else {
            match self.inner.store.query(&filters, None) {
                Ok(matches) => matches,
                Err(error) => {
                    self.inner.registry.unregister(shared.id);
                    return Err(error);
                }
            }
        };
        {
            let mut state = shared.state.lock().expect("watch state lock poisoned");
            for record in &matches {
                state.current.insert(record.event().id, record.clone());
            }
        }
        if self.inner.closed.load(Ordering::Acquire) {
            shared.signal.close();
        }
        Ok((
            Watch {
                shared,
                registry: Arc::clone(&self.inner.registry),
            },
            matches,
        ))
    }

    pub fn search(
        &self,
        provenance: SearchProvenance,
    ) -> Result<(Search, Vec<EventRecord>), S::Error> {
        let shared = Arc::new(SearchShared {
            provenance,
            state: Mutex::new(SearchState {
                current: OrdMap::new(),
                pending: BTreeMap::new(),
                ephemeral: Vec::new(),
                total: 0,
            }),
            signal: Value::new(0),
        });
        self.inner.searches.register(&shared);
        let matches = self.inner.store.query_search(&shared.provenance)?;
        {
            let mut state = shared.state.lock().expect("search state lock poisoned");
            for record in &matches {
                state.current.insert(record.event().id, record.clone());
            }
        }
        if self.inner.closed.load(Ordering::Acquire) {
            shared.signal.close();
        }
        Ok((Search { shared }, matches))
    }

    pub fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, S::Error> {
        self.inner.store.query(filters, sources)
    }

    pub fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, S::Error> {
        self.inner.store.count(filters, sources)
    }

    pub fn shutdown(&self) {
        if self.inner.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        for watch in self.inner.registry.all() {
            watch.signal.close();
        }
        for search in self.inner.searches.all() {
            search.signal.close();
        }
    }

    fn emit(&self, stream: Stream) {
        match stream {
            Stream::Added(record) => self.stream_added(record, false),
            Stream::Replacement(record, previous, coordinate) => {
                self.remember_version(coordinate.clone(), Version::of(record.event()));
                self.stream_replacement(record, previous, &coordinate);
            }
            Stream::Deletion(record, targets) => self.stream_deletion(record, targets),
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
        let best = self
            .inner
            .store
            .query(&[Filter::from(coordinate)], None)
            .map_err(|error| AcceptError::Store(Arc::new(error)))?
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
                .map_err(|error| AcceptError::Store(Arc::new(error)))?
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
            for record in self
                .inner
                .store
                .query(
                    &[Filter::from(&coordinate).until(deletion.created_at)],
                    None,
                )
                .map_err(|error| AcceptError::Store(Arc::new(error)))?
            {
                if fava_event_model::deletes(deletion, record.event()) {
                    targets.insert(record.event().id, record);
                }
            }
        }
        Ok(targets.into_values().collect())
    }

    fn stream_added(&self, record: EventRecord, ephemeral: bool) {
        for watch in self.inner.registry.matching(record.event()) {
            watch.offer_added(record.clone(), ephemeral);
        }
        for search in self.inner.searches.matching(record.searches()) {
            search.offer_added(record.clone(), ephemeral);
        }
    }

    fn stream_replacement(
        &self,
        record: EventRecord,
        previous: Option<Version>,
        coordinate: &Coordinate,
    ) {
        self.stream_added(record, false);
        if let Some(previous) = previous {
            for watch in self.inner.registry.all() {
                if watch.could_match(previous, coordinate) {
                    watch.offer_removed(previous.id);
                }
            }
            for search in self.inner.searches.all() {
                search.offer_removed(previous.id);
            }
        }
    }

    fn stream_deletion(&self, deletion: EventRecord, targets: Vec<EventRecord>) {
        self.stream_added(deletion, false);
        for target in targets {
            for watch in self.inner.registry.all() {
                let matches = watch
                    .state
                    .lock()
                    .expect("watch state lock poisoned")
                    .filters
                    .iter()
                    .any(|filter| filter.match_event(target.event(), MatchEventOptions::default()));
                if matches {
                    watch.offer_removed(target.event().id);
                }
            }
            for search in self.inner.searches.all() {
                search.offer_removed(target.event().id);
            }
        }
    }

    #[cfg(test)]
    fn matcher_counts(&self) -> (usize, u64) {
        self.inner
            .registry
            .matcher
            .lock()
            .expect("matcher lock poisoned")
            .counts()
    }
}

fn verify<E>(event: &Event) -> Result<(), AcceptError<E>> {
    if !event.verify_id() {
        return Err(AcceptError::BadId);
    }
    #[cfg(test)]
    VERIFICATION_ATTEMPTS.fetch_add(1, Ordering::Relaxed);
    if !event.verify_signature() {
        return Err(AcceptError::BadSignature);
    }
    Ok(())
}

fn record(delivery: &Delivery) -> EventRecord {
    let searches = delivery
        .searches
        .iter()
        .filter(
            |search| matches!(&delivery.source, Source::Relay(relay) if relay == search.relay()),
        )
        .cloned();
    EventRecord::with_searches(
        Arc::clone(&delivery.event),
        [delivery.source.clone()],
        searches,
    )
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
            .is_none_or(|ids| ids.contains(&coordinate.identifier))
}

fn refilter_queries(old: &[Filter], new: &[Filter]) -> Vec<Filter> {
    let mut queries = Vec::new();
    for filter in new {
        if old.iter().any(|candidate| candidate == filter) {
            continue;
        }
        if let Some(query) = old
            .iter()
            .find_map(|candidate| only_grew_one_set(candidate, filter))
        {
            queries.push(query);
        } else if !old.iter().any(|candidate| narrows(candidate, filter)) {
            queries.push(filter.clone());
        }
    }
    queries
}

fn only_grew_one_set(old: &Filter, new: &Filter) -> Option<Filter> {
    if old.limit != new.limit
        || old.since != new.since
        || old.until != new.until
        || old.search != new.search
    {
        return None;
    }
    let mut changes = 0;
    let mut query = new.clone();
    if old.ids != new.ids {
        query.ids = Some(added_values(old.ids.as_ref()?, new.ids.as_ref()?)?);
        changes += 1;
    }
    if old.authors != new.authors {
        query.authors = Some(added_values(old.authors.as_ref()?, new.authors.as_ref()?)?);
        changes += 1;
    }
    if old.kinds != new.kinds {
        query.kinds = Some(added_values(old.kinds.as_ref()?, new.kinds.as_ref()?)?);
        changes += 1;
    }
    let letters: BTreeSet<_> = old
        .generic_tags
        .keys()
        .chain(new.generic_tags.keys())
        .copied()
        .collect();
    for letter in letters {
        let before = old.generic_tags.get(&letter);
        let after = new.generic_tags.get(&letter);
        if before != after {
            query
                .generic_tags
                .insert(letter, added_values(before?, after?)?);
            changes += 1;
        }
    }
    (changes == 1).then_some(query)
}

fn added_values<T: Clone + Ord>(old: &BTreeSet<T>, new: &BTreeSet<T>) -> Option<BTreeSet<T>> {
    (old.is_subset(new) && old != new).then(|| new.difference(old).cloned().collect())
}

fn narrows(old: &Filter, new: &Filter) -> bool {
    old.search == new.search
        && limit_narrows(old.limit, new.limit)
        && lower_bound_narrows(old.since, new.since)
        && upper_bound_narrows(old.until, new.until)
        && set_narrows(old.ids.as_ref(), new.ids.as_ref())
        && set_narrows(old.authors.as_ref(), new.authors.as_ref())
        && set_narrows(old.kinds.as_ref(), new.kinds.as_ref())
        && tags_narrow(&old.generic_tags, &new.generic_tags)
}

fn limit_narrows(old: Option<usize>, new: Option<usize>) -> bool {
    match (old, new) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(old), Some(new)) => new <= old,
    }
}

fn set_narrows<T: Ord>(old: Option<&BTreeSet<T>>, new: Option<&BTreeSet<T>>) -> bool {
    match (
        old.filter(|set| !set.is_empty()),
        new.filter(|set| !set.is_empty()),
    ) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(old), Some(new)) => new.is_subset(old),
    }
}

fn tags_narrow(
    old: &BTreeMap<SingleLetterTag, BTreeSet<String>>,
    new: &BTreeMap<SingleLetterTag, BTreeSet<String>>,
) -> bool {
    old.iter().all(|(letter, old_values)| {
        new.get(letter)
            .is_some_and(|new_values| new_values.is_subset(old_values))
    })
}

fn lower_bound_narrows(old: Option<Timestamp>, new: Option<Timestamp>) -> bool {
    match (old, new) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(old), Some(new)) => new >= old,
    }
}

fn upper_bound_narrows(old: Option<Timestamp>, new: Option<Timestamp>) -> bool {
    match (old, new) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(old), Some(new)) => new <= old,
    }
}

#[cfg(test)]
fn tests_lock() -> &'static Mutex<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    &LOCK
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, RelayUrl, Signature};

    #[derive(Debug)]
    struct TestError;

    impl fmt::Display for TestError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("test store failure")
        }
    }

    impl std::error::Error for TestError {}

    #[derive(Clone, Default)]
    struct TestStore {
        records: Arc<Mutex<BTreeMap<EventId, EventRecord>>>,
        fail_save: Arc<AtomicBool>,
        saves: Arc<Mutex<Vec<Vec<EventId>>>>,
    }

    impl EventStore for TestStore {
        type Error = TestError;

        fn has_event_id(&self, id: &EventId) -> Result<bool, Self::Error> {
            Ok(self.records.lock().unwrap().contains_key(id))
        }

        fn save(&self, deliveries: &[Delivery]) -> Result<(), Self::Error> {
            if self.fail_save.load(Ordering::Relaxed) {
                return Err(TestError);
            }
            self.saves.lock().unwrap().push(
                deliveries
                    .iter()
                    .map(|delivery| delivery.event.id)
                    .collect(),
            );
            let mut records = self.records.lock().unwrap();
            for delivery in deliveries {
                records.insert(
                    delivery.event.id,
                    EventRecord::new(Arc::clone(&delivery.event), [delivery.source.clone()]),
                );
            }
            Ok(())
        }

        fn query(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<Vec<EventRecord>, Self::Error> {
            let mut records: Vec<_> = self.records.lock().unwrap().values().cloned().collect();
            records.sort_by(|left, right| right.event().cmp(left.event()));
            let mut result = BTreeMap::new();
            for filter in filters {
                let limit = filter.limit.unwrap_or(usize::MAX);
                for record in records
                    .iter()
                    .filter(|record| {
                        filter.match_event(record.event(), MatchEventOptions::default())
                    })
                    .filter(|_| sources.is_none())
                    .take(limit)
                {
                    result.insert(record.event().id, record.clone());
                }
            }
            Ok(result.into_values().collect())
        }

        fn count(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<u64, Self::Error> {
            Ok(self.query(filters, sources)?.len() as u64)
        }
    }

    fn note(keys: &Keys, index: u64) -> Event {
        EventBuilder::new(Kind::TextNote, index.to_string())
            .custom_created_at(Timestamp::from_secs(index + 1))
            .finalize(keys)
            .unwrap()
    }

    fn delivery(event: &Event, source: Source) -> Delivery {
        Delivery {
            event: Arc::new(event.clone()),
            source,
            searches: Default::default(),
        }
    }

    fn relay(index: usize) -> Source {
        Source::Relay(RelayUrl::parse(&format!("wss://r{index}.example")).unwrap())
    }

    fn changes(watch: &Watch) -> Vec<EventId> {
        watch
            .drain()
            .changes
            .into_iter()
            .filter_map(|change| match change {
                Change::Added(record) => Some(record.event().id),
                Change::Removed(_) => None,
            })
            .collect()
    }

    #[test]
    fn forged_event_in_a_burst_is_refused_alone_and_saved_once() {
        let store = TestStore::default();
        let events = Events::new(store.clone());
        let keys = Keys::generate();
        let valid: Vec<_> = (0..6).map(|index| note(&keys, index)).collect();
        let forged = Event::new(
            valid[2].id,
            valid[2].pubkey,
            valid[2].created_at,
            valid[2].kind,
            valid[2].tags.clone(),
            valid[2].content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        let deliveries: Vec<_> = valid
            .iter()
            .enumerate()
            .map(|(index, event)| delivery(if index == 2 { &forged } else { event }, Source::Local))
            .collect();
        let results = events.accept(&deliveries);
        assert!(matches!(results[2], Err(AcceptError::BadSignature)));
        assert!(
            results
                .iter()
                .enumerate()
                .all(|(index, result)| index == 2 || result.is_ok())
        );
        assert_eq!(store.saves.lock().unwrap()[0].len(), 5);
    }

    #[test]
    fn held_copy_is_not_verified() {
        let _guard = crate::tests_lock().lock().unwrap();
        let events = Events::new(TestStore::default());
        let original = note(&Keys::generate(), 1);
        events.accept(&[delivery(&original, relay(1))])[0]
            .as_ref()
            .unwrap();
        let forged = Event::new(
            original.id,
            original.pubkey,
            original.created_at,
            original.kind,
            original.tags.clone(),
            original.content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        VERIFICATION_ATTEMPTS.store(0, Ordering::Relaxed);
        events.accept(&[delivery(&forged, relay(2))])[0]
            .as_ref()
            .unwrap();
        assert_eq!(VERIFICATION_ATTEMPTS.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn failing_save_fails_every_saved_delivery_and_delivers_nothing() {
        let store = TestStore::default();
        store.fail_save.store(true, Ordering::Relaxed);
        let events = Events::new(store);
        let (watch, _) = events.watch(vec![Filter::new()]).unwrap();
        let keys = Keys::generate();
        let deliveries: Vec<_> = (0..6)
            .map(|index| delivery(&note(&keys, index), Source::Local))
            .collect();
        assert!(
            events
                .accept(&deliveries)
                .iter()
                .all(|result| matches!(result, Err(AcceptError::Store(_))))
        );
        assert!(watch.drain().changes.is_empty());
    }

    #[test]
    fn shutdown_refuses_every_delivery() {
        let events = Events::new(TestStore::default());
        events.shutdown();
        let keys = Keys::generate();
        let deliveries: Vec<_> = (0..4)
            .map(|index| delivery(&note(&keys, index), Source::Local))
            .collect();
        assert!(
            events
                .accept(&deliveries)
                .iter()
                .all(|result| matches!(result, Err(AcceptError::Closed)))
        );
    }

    #[test]
    fn five_relays_at_once_queue_one_change_on_each_of_a_hundred_watches() {
        let events = Events::new(TestStore::default());
        let note = note(&Keys::generate(), 1);
        let watches: Vec<_> = (0..100)
            .map(|_| events.watch(vec![Filter::new().id(note.id)]).unwrap().0)
            .collect();
        let barrier = Arc::new(Barrier::new(6));
        let threads: Vec<_> = (0..5)
            .map(|index| {
                let events = events.clone();
                let note = note.clone();
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    events.accept(&[delivery(&note, relay(index))])[0]
                        .as_ref()
                        .unwrap();
                })
            })
            .collect();
        barrier.wait();
        for thread in threads {
            thread.join().unwrap();
        }
        for watch in watches {
            assert_eq!(changes(&watch), vec![note.id]);
        }
    }

    #[test]
    fn ephemeral_is_drained_once_and_never_current() {
        let events = Events::new(TestStore::default());
        let event = EventBuilder::new(Kind::Custom(20_001), "ephemeral")
            .finalize(&Keys::generate())
            .unwrap();
        let (watch, _) = events.watch(vec![Filter::new().kind(event.kind)]).unwrap();
        events.accept(&[delivery(&event, Source::Local)])[0]
            .as_ref()
            .unwrap();
        let drained = watch.drain();
        assert_eq!(drained.changes.len(), 1);
        assert!(drained.current.is_empty());
        assert!(watch.drain().changes.is_empty());
    }

    #[test]
    fn concurrent_new_copies_leave_one_added() {
        let events = Events::new(TestStore::default());
        let note = note(&Keys::generate(), 1);
        let (watch, _) = events.watch(vec![Filter::new().id(note.id)]).unwrap();
        let barrier = Arc::new(Barrier::new(3));
        let threads: Vec<_> = (0..2)
            .map(|index| {
                let events = events.clone();
                let note = note.clone();
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    events.accept(&[delivery(&note, relay(index))])[0]
                        .as_ref()
                        .unwrap();
                })
            })
            .collect();
        barrier.wait();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(changes(&watch), vec![note.id]);
    }

    #[test]
    fn ten_thousand_drains_return_the_map_reached_by_their_changes() {
        let events = Events::new(TestStore::default());
        let keys = Keys::generate();
        let (watch, _) = events
            .watch(vec![Filter::new().kind(Kind::TextNote)])
            .unwrap();
        let mut previous = OrdMap::new();
        for index in 0..10_000 {
            events.accept(&[delivery(&note(&keys, index), Source::Local)])[0]
                .as_ref()
                .unwrap();
            let drained = watch.drain();
            for change in &drained.changes {
                match change {
                    Change::Added(record) => {
                        previous.insert(record.event().id, record.clone());
                    }
                    Change::Removed(id) => {
                        previous.remove(id);
                    }
                }
            }
            assert_eq!(drained.current, previous);
        }
    }

    #[test]
    fn k_holders_share_one_match_check_and_copies_queue_nothing() {
        for k in [1, 100, 10_000] {
            let events = Events::new(TestStore::default());
            let author = Keys::generate();
            let event = note(&author, 1);
            let holders: Vec<_> = (0..k)
                .map(|_| {
                    events
                        .watch(vec![Filter::new().author(author.public_key())])
                        .unwrap()
                        .0
                })
                .collect();
            let outsiders: Vec<_> = (0..10_000)
                .map(|_| {
                    events
                        .watch(vec![
                            Filter::new()
                                .author(Keys::generate().public_key())
                                .kind(Kind::Metadata),
                        ])
                        .unwrap()
                        .0
                })
                .collect();
            let before = events.matcher_counts().1;
            events.accept(&[delivery(&event, relay(1))])[0]
                .as_ref()
                .unwrap();
            assert_eq!(events.matcher_counts().1 - before, 1);
            assert_eq!(
                holders
                    .iter()
                    .filter(|watch| watch.drain().changes.len() == 1)
                    .count(),
                k
            );
            assert!(
                outsiders
                    .iter()
                    .all(|watch| watch.drain().changes.is_empty())
            );
            events.accept(&[delivery(&event, relay(2))])[0]
                .as_ref()
                .unwrap();
            assert!(holders.iter().all(|watch| watch.drain().changes.is_empty()));
        }
    }

    #[test]
    fn ten_thousand_distinct_events_with_twenty_five_percent_copies_verify_ten_thousand_times() {
        let _guard = crate::tests_lock().lock().unwrap();
        let events = Events::new(TestStore::default());
        let keys = Keys::generate();
        VERIFICATION_ATTEMPTS.store(0, Ordering::Relaxed);
        for index in 0..10_000 {
            let event = note(&keys, index);
            events.accept(&[delivery(&event, relay(0))])[0]
                .as_ref()
                .unwrap();
            if index % 4 == 0 {
                let copies = index as usize % 4 + 2;
                for relay_index in 1..copies {
                    events.accept(&[delivery(&event, relay(relay_index))])[0]
                        .as_ref()
                        .unwrap();
                }
            }
        }
        assert_eq!(VERIFICATION_ATTEMPTS.load(Ordering::Relaxed), 10_000);
    }

    #[test]
    fn drain_and_current_return_while_an_event_is_delivered_to_ten_thousand_watches() {
        let events = Events::new(TestStore::default());
        let keys = Keys::generate();
        let watches: Vec<_> = (0..10_000)
            .map(|_| {
                events
                    .watch(vec![Filter::new().author(keys.public_key())])
                    .unwrap()
                    .0
            })
            .collect();
        let event = note(&keys, 1);
        let writer = {
            let events = events.clone();
            std::thread::spawn(move || {
                events.accept(&[delivery(&event, Source::Local)])[0]
                    .as_ref()
                    .unwrap();
            })
        };
        for _ in 0..100 {
            let _ = watches[0].current();
            let _ = watches[0].drain();
            std::thread::yield_now();
        }
        writer.join().unwrap();
    }

    #[test]
    fn dropping_ten_thousand_watches_empties_the_matcher() {
        let events = Events::new(TestStore::default());
        let watches: Vec<_> = (0..10_000)
            .map(|index| {
                events
                    .watch(vec![Filter::new().kind(Kind::Custom(index))])
                    .unwrap()
                    .0
            })
            .collect();
        drop(watches);
        assert!(events.inner.registry.matcher.lock().unwrap().is_empty());
    }
}
