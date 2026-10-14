//! Combined event selection and observations.
#![doc = include_str!("../README.md")]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use fava_event_model::{
    Event, EventRecord, Names, Source, Supporting, deletes, expired, matches_filter, supersedes,
};
use fava_event_store::{CacheRead, EventCache};
use fava_live::{Changes, Live, Value};
use nostr::prelude::{Coordinate, EventId, Filter, Kind, RelayUrl, Timestamp};

/// The owner of useful-event selection across all event sources.
#[derive(Clone)]
pub struct Events {
    inner: Arc<Inner>,
}

struct Inner {
    changes: Mutex<()>,
    direct: Mutex<Retained>,
    sources: Mutex<Vec<Arc<dyn Source>>>,
    cache: Mutex<Option<Arc<dyn EventCache>>>,
    observations: Mutex<Vec<Weak<ObservationInner>>>,
    expiry: Arc<Expiry>,
    closed: AtomicBool,
}

#[derive(Clone, Default)]
struct Retained {
    records: BTreeMap<EventId, EventRecord>,
    support: Supporting,
}

struct Expiry {
    state: Mutex<ExpiryState>,
    changed: Condvar,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    #[cfg(test)]
    before_expire: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

#[derive(Default)]
struct ExpiryState {
    deadline: Option<Timestamp>,
    closed: bool,
}

impl Events {
    /// Builds Events with its optional physical cache. Events is the only owner
    /// that selects cache reads or submits selected updates for persistence.
    pub fn new(cache: Option<Arc<dyn EventCache>>) -> Self {
        let expiry = Arc::new(Expiry {
            state: Mutex::new(ExpiryState::default()),
            changed: Condvar::new(),
            worker: Mutex::new(None),
            #[cfg(test)]
            before_expire: Mutex::new(None),
        });
        let inner = Arc::new(Inner {
            changes: Mutex::new(()),
            direct: Mutex::new(Retained::default()),
            sources: Mutex::new(Vec::new()),
            cache: Mutex::new(cache),
            observations: Mutex::new(Vec::new()),
            expiry: Arc::clone(&expiry),
            closed: AtomicBool::new(false),
        });
        let worker = std::thread::spawn({
            let inner = Arc::downgrade(&inner);
            move || expiry_worker(expiry, inner)
        });
        *inner
            .expiry
            .worker
            .lock()
            .expect("event expiry worker lock poisoned") = Some(worker);
        Self { inner }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let mut state = self
            .expiry
            .state
            .lock()
            .expect("event expiry lock poisoned");
        state.closed = true;
        self.expiry.changed.notify_one();
    }
}

impl Events {
    /// Stops admission and closes retained observation signals. Their last
    /// snapshots remain readable.
    pub fn shutdown(&self) {
        let worker = {
            let _changes = self
                .inner
                .changes
                .lock()
                .expect("event changes lock poisoned");
            if self.inner.closed.swap(true, AtomicOrdering::AcqRel) {
                return;
            }
            let mut state = self
                .inner
                .expiry
                .state
                .lock()
                .expect("event expiry lock poisoned");
            state.closed = true;
            self.inner.expiry.changed.notify_one();
            for observation in self.observations() {
                observation.close();
            }
            self.inner
                .expiry
                .worker
                .lock()
                .expect("event expiry worker lock poisoned")
                .take()
        };
        if let Some(worker) = worker {
            worker.join().expect("event expiry worker panicked");
        }
    }

    /// Adds a source to the one combined read path.
    pub fn add_source(&self, source: Arc<dyn Source>) {
        let _changes = self
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        if self.inner.closed.load(AtomicOrdering::Acquire) {
            return;
        }
        self.inner
            .sources
            .lock()
            .expect("event sources lock poisoned")
            .push(source);
        self.refresh_observations_locked();
    }

    /// Updates the record known directly by Events.
    ///
    /// A later body for the same id replaces the earlier body; relay facts are
    /// accumulated, so an intended relay never erases an observation.
    pub fn update(&self, record: EventRecord) {
        let _changes = self
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        if self.inner.closed.load(AtomicOrdering::Acquire) {
            return;
        }
        if record.event().kind.is_ephemeral() {
            self.deliver_occurrence(record);
            return;
        }
        let sources = self.sources();
        let support = sources_support(&sources, &names_for(record.event()));
        let update = {
            let mut direct = self
                .inner
                .direct
                .lock()
                .expect("event records lock poisoned");
            admit(&mut direct, &support, record, Timestamp::now())
        };
        if let Some((stored, retired)) = update {
            for observation in self.observations() {
                observation.reduce(&stored, &retired);
            }
            if let Some(cache) = self.cache() {
                cache.persist(vec![stored], retired);
            }
        }
        self.refresh_observations_locked();
    }

    /// Returns the current combined selection.
    pub fn query(
        &self,
        filters: &[Filter],
        cache: bool,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) -> Vec<EventRecord> {
        let cached = self.read_cache(&without_limits(filters), cache);
        let _changes = self
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        self.select(filters, &cached, admitted_relays.as_ref())
    }

    fn select(
        &self,
        filters: &[Filter],
        cached: &Retained,
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<EventRecord> {
        let sources = self.sources();
        let direct = self
            .inner
            .direct
            .lock()
            .expect("event records lock poisoned")
            .clone();
        let selection_filters = without_limits(filters);
        let mut candidates: Vec<_> = direct
            .records
            .values()
            .filter(|record| matches_any(record.event(), &selection_filters))
            .cloned()
            .collect();
        for source in &sources {
            candidates.extend(source.select(&selection_filters));
        }
        candidates.extend(
            cached
                .records
                .values()
                .filter(|record| matches_any(record.event(), &selection_filters))
                .cloned(),
        );

        let names = Names {
            ids: candidates.iter().map(EventRecord::id).collect(),
            addresses: candidates
                .iter()
                .filter_map(|record| record.event().coordinate())
                .collect(),
        };
        let mut support = vec![support_for(&direct, &names)];
        support.extend(
            sources
                .iter()
                .map(|source| source.support(&names))
                .collect::<Vec<_>>(),
        );
        support.push(support_for(cached, &names));
        let records = select(candidates, support, Timestamp::now());
        apply_limits(
            records
                .into_iter()
                .filter(|record| admitted(record, admitted_relays))
                .collect(),
            filters,
        )
    }

    /// Counts the current combined selection without each filter's read limit.
    pub fn count(
        &self,
        filters: &[Filter],
        cache: bool,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) -> u64 {
        let filters: Vec<_> = filters
            .iter()
            .cloned()
            .map(|mut filter| {
                filter.limit = None;
                filter
            })
            .collect();
        self.query(&filters, cache, admitted_relays).len() as u64
    }

    /// Starts a source-neutral observation of the combined selection.
    pub fn observe(
        &self,
        filters: Vec<Filter>,
        cache: bool,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) -> Observation {
        let cached = self.read_cache(&without_limits(&filters), cache);
        let inner = Arc::new(ObservationInner {
            filters: Mutex::new(filters),
            cache: Mutex::new(cache),
            admitted_relays: Mutex::new(admitted_relays),
            cached: Mutex::new(cached),
            records: Value::new(Arc::from([])),
            occurrences: Mutex::new(VecDeque::new()),
            occurrence_changes: Value::new(()),
        });
        let _changes = self
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        self.inner
            .observations
            .lock()
            .expect("event observations lock poisoned")
            .push(Arc::downgrade(&inner));
        self.refresh_observations_locked();
        if self.inner.closed.load(AtomicOrdering::Acquire) {
            inner.close();
        }
        Observation {
            events: self.clone(),
            inner,
        }
    }

    fn refresh_observations(&self) {
        if self.inner.closed.load(AtomicOrdering::Acquire) {
            return;
        }
        let _changes = self
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        self.refresh_observations_locked();
    }

    fn refresh_observations_locked(&self) {
        let observations = self.observations();
        for observation in observations {
            let (filters, cached, admitted_relays) = observation.selection();
            let _ = observation
                .records
                .set(Arc::<[EventRecord]>::from(self.select(
                    &filters,
                    &cached,
                    admitted_relays.as_ref(),
                )));
        }
        self.reschedule_expiry();
    }

    fn cache(&self) -> Option<Arc<dyn EventCache>> {
        self.inner
            .cache
            .lock()
            .expect("event cache lock poisoned")
            .as_ref()
            .cloned()
    }

    fn read_cache(&self, filters: &[Filter], enabled: bool) -> Retained {
        if !enabled {
            return Retained::default();
        }
        let mut cached = Retained::default();
        if let Some(cache) = self.cache() {
            merge_cache_read(&mut cached, cache.read(filters));
        }
        cached
    }

    fn expire(&self) {
        let _changes = self
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        let now = Timestamp::now();
        let mut retired = self
            .inner
            .direct
            .lock()
            .expect("event records lock poisoned")
            .remove_expired(now);
        for observation in self.observations() {
            retired.extend(observation.expire(now));
        }
        if let Some(cache) = self.cache()
            && !retired.is_empty()
        {
            cache.persist(Vec::new(), retired);
        }
    }

    fn deliver_occurrence(&self, record: EventRecord) {
        let sources = self.sources();
        let support = sources_support(&sources, &names_for(record.event()));
        let mut record = record;
        merge_support_record(&mut record, &support);
        let observations = self.observations();
        for observation in observations {
            let (filters, _, admitted_relays) = observation.selection();
            if matches_any(record.event(), &filters) && admitted(&record, admitted_relays.as_ref())
            {
                observation
                    .occurrences
                    .lock()
                    .expect("observation occurrences lock poisoned")
                    .push_back(record.clone());
                let _ = observation.occurrence_changes.set(());
            }
        }
    }

    fn observations(&self) -> Vec<Arc<ObservationInner>> {
        let mut observations = self
            .inner
            .observations
            .lock()
            .expect("event observations lock poisoned");
        observations.retain(|observation| observation.strong_count() != 0);
        observations.iter().filter_map(Weak::upgrade).collect()
    }

    fn sources(&self) -> Vec<Arc<dyn Source>> {
        self.inner
            .sources
            .lock()
            .expect("event sources lock poisoned")
            .clone()
    }

    fn reschedule_expiry(&self) {
        let deadline = self
            .observations()
            .iter()
            .filter_map(|observation| {
                observation
                    .records
                    .snapshot()
                    .iter()
                    .filter_map(|record| record.event().tags.expiration())
                    .map(|expiration| Timestamp::from_secs(expiration.as_secs().saturating_add(1)))
                    .min()
            })
            .min();
        let mut state = self
            .inner
            .expiry
            .state
            .lock()
            .expect("event expiry lock poisoned");
        if state.deadline != deadline {
            state.deadline = deadline;
            self.inner.expiry.changed.notify_one();
        }
    }
}

fn expiry_worker(expiry: Arc<Expiry>, inner: Weak<Inner>) {
    loop {
        let mut state = expiry.state.lock().expect("event expiry lock poisoned");
        loop {
            if state.closed {
                return;
            }
            let Some(deadline) = state.deadline else {
                state = expiry
                    .changed
                    .wait(state)
                    .expect("event expiry lock poisoned");
                continue;
            };
            let now = Timestamp::now();
            if deadline <= now {
                break;
            }
            let (next, timeout) = expiry
                .changed
                .wait_timeout(
                    state,
                    Duration::from_secs(deadline.as_secs() - now.as_secs()),
                )
                .expect("event expiry lock poisoned");
            state = next;
            if timeout.timed_out() && state.deadline == Some(deadline) {
                break;
            }
        }
        drop(state);
        let Some(inner) = inner.upgrade() else {
            return;
        };
        #[cfg(test)]
        if let Some((ready, proceed)) = expiry
            .before_expire
            .lock()
            .expect("event expiry test hook poisoned")
            .take()
        {
            let _ = ready.send(());
            let _ = proceed.recv();
        }
        let events = Events { inner };
        events.expire();
        events.refresh_observations();
    }
}

/// A live view of one combined selection.
pub struct Observation {
    events: Events,
    inner: Arc<ObservationInner>,
}

struct ObservationInner {
    filters: Mutex<Vec<Filter>>,
    cache: Mutex<bool>,
    admitted_relays: Mutex<Option<BTreeSet<RelayUrl>>>,
    cached: Mutex<Retained>,
    records: Value<Arc<[EventRecord]>>,
    occurrences: Mutex<VecDeque<EventRecord>>,
    occurrence_changes: Value<()>,
}

impl Observation {
    pub fn records(&self) -> Live<Arc<[EventRecord]>> {
        self.inner.records.live()
    }

    /// Drains transient matching events that never enter the retained selection.
    pub fn occurrences(&self) -> Occurrences {
        Occurrences {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn refilter(
        &self,
        filters: Vec<Filter>,
        cache: bool,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) {
        if self.events.inner.closed.load(AtomicOrdering::Acquire) {
            return;
        }
        let cached = self.events.read_cache(&without_limits(&filters), cache);
        let _changes = self
            .events
            .inner
            .changes
            .lock()
            .expect("event changes lock poisoned");
        if self.events.inner.closed.load(AtomicOrdering::Acquire) {
            return;
        }
        *self
            .inner
            .filters
            .lock()
            .expect("observation filters lock poisoned") = filters;
        *self
            .inner
            .cache
            .lock()
            .expect("observation cache lock poisoned") = cache;
        *self
            .inner
            .admitted_relays
            .lock()
            .expect("observation admission lock poisoned") = admitted_relays;
        *self
            .inner
            .cached
            .lock()
            .expect("observation cache snapshot lock poisoned") = cached;
        self.events.refresh_observations_locked();
    }

    pub fn close(&self) {
        self.inner.close();
    }
}

/// The transient matching events of one observation.
pub struct Occurrences {
    inner: Arc<ObservationInner>,
}

impl Occurrences {
    pub fn next(&self) -> Option<EventRecord> {
        self.inner
            .occurrences
            .lock()
            .expect("observation occurrences lock poisoned")
            .pop_front()
    }

    pub fn changes(&self) -> Changes {
        self.inner.occurrence_changes.live().changes()
    }
}

impl ObservationInner {
    fn close(&self) {
        self.records.close();
        self.occurrence_changes.close();
    }
    fn selection(&self) -> (Vec<Filter>, Retained, Option<BTreeSet<RelayUrl>>) {
        let filters = self
            .filters
            .lock()
            .expect("observation filters lock poisoned")
            .clone();
        let cache = *self.cache.lock().expect("observation cache lock poisoned");
        let cached = if cache {
            self.cached
                .lock()
                .expect("observation cache snapshot lock poisoned")
                .clone()
        } else {
            Retained::default()
        };
        let admitted_relays = self
            .admitted_relays
            .lock()
            .expect("observation admission lock poisoned")
            .clone();
        (filters, cached, admitted_relays)
    }

    fn reduce(&self, record: &EventRecord, retired: &BTreeSet<EventId>) {
        if *self.cache.lock().expect("observation cache lock poisoned") {
            reduce(
                &mut self
                    .cached
                    .lock()
                    .expect("observation cache snapshot lock poisoned"),
                record,
                retired,
            );
        }
    }

    fn expire(&self, now: Timestamp) -> BTreeSet<EventId> {
        self.cached
            .lock()
            .expect("observation cache snapshot lock poisoned")
            .remove_expired(now)
    }
}

impl Retained {
    fn remove_expired(&mut self, now: Timestamp) -> BTreeSet<EventId> {
        let retired: BTreeSet<_> = self
            .records
            .values()
            .filter(|record| expired(record.event(), now))
            .map(EventRecord::id)
            .collect();
        self.records.retain(|id, _| !retired.contains(id));
        self.support.events.retain(|_, event| !expired(event, now));
        self.support
            .relays
            .retain(|id, _| self.records.contains_key(id));
        retired
    }
}

fn admit(
    direct: &mut Retained,
    source_support: &Supporting,
    incoming: EventRecord,
    now: Timestamp,
) -> Option<(EventRecord, BTreeSet<EventId>)> {
    let mut stored = incoming;
    if let Some(known) = direct.records.get(&stored.id()) {
        merge_record(&mut stored, known);
    }
    merge_support_record(&mut stored, source_support);
    if is_deleted(stored.event(), direct, source_support)
        || is_superseded(stored.event(), direct, source_support)
    {
        return None;
    }

    let retired = retired_by(&stored, direct);
    if expired(stored.event(), now) {
        if stored.event().kind != Kind::EventDeletion && stored.event().coordinate().is_none() {
            return None;
        }
        retain_support(direct, &stored);
        direct.records.retain(|id, _| !retired.contains(id));
        return Some((stored, retired));
    }

    apply(direct, &stored, &retired);
    Some((stored, retired))
}

fn is_deleted(event: &Event, direct: &Retained, source_support: &Supporting) -> bool {
    direct
        .support
        .deletions
        .iter()
        .chain(source_support.deletions.iter())
        .any(|deletion| deletes(deletion, event))
}

fn is_superseded(event: &Event, direct: &Retained, source_support: &Supporting) -> bool {
    let Some(coordinate) = event.coordinate() else {
        return false;
    };
    [
        direct.support.newest.get(&coordinate),
        source_support.newest.get(&coordinate),
    ]
    .into_iter()
    .flatten()
    .any(|newest| supersedes(newest, event))
}

fn retired_by(record: &EventRecord, direct: &Retained) -> BTreeSet<EventId> {
    direct
        .records
        .values()
        .filter(|held| {
            held.id() != record.id()
                && (deletes(record.event(), held.event())
                    || supersedes(record.event(), held.event()))
        })
        .map(EventRecord::id)
        .collect()
}

fn apply(retained: &mut Retained, record: &EventRecord, retired: &BTreeSet<EventId>) {
    retained
        .records
        .entry(record.id())
        .and_modify(|held| merge_record(held, record))
        .or_insert_with(|| record.clone());
    retain_support(retained, record);
    retained.records.retain(|id, _| !retired.contains(id));
}

fn reduce(retained: &mut Retained, record: &EventRecord, retired: &BTreeSet<EventId>) {
    retain_support(retained, record);
    retained.records.retain(|id, _| !retired.contains(id));
}

fn merge_support_record(record: &mut EventRecord, support: &Supporting) {
    if let Some(event) = support.events.get(&record.id()) {
        merge_body(record, Arc::clone(event));
    }
    if let Some(relays) = support.relays.get(&record.id()) {
        merge_relays(record, relays);
    }
}

fn names_for(event: &Event) -> Names {
    Names {
        ids: BTreeSet::from([event.id]),
        addresses: event.coordinate().into_iter().collect(),
    }
}

fn sources_support(sources: &[Arc<dyn Source>], names: &Names) -> Supporting {
    let mut retained = Retained::default();
    for source in sources {
        merge_support(&mut retained, source.support(names));
    }
    retained.support
}

fn admitted(record: &EventRecord, admitted_relays: Option<&BTreeSet<RelayUrl>>) -> bool {
    admitted_relays.is_none_or(|admitted_relays| {
        record
            .relays()
            .keys()
            .any(|relay| admitted_relays.contains(relay))
    })
}

fn retain_support(retained: &mut Retained, record: &EventRecord) {
    let event = record.event();
    if event.kind == Kind::EventDeletion
        && !retained
            .support
            .deletions
            .iter()
            .any(|known| known.id == event.id)
    {
        retained.support.deletions.push(Arc::clone(event));
    }
    if let Some(coordinate) = event.coordinate() {
        retained
            .support
            .newest
            .entry(coordinate)
            .and_modify(|held| {
                if supersedes(event, held) {
                    *held = Arc::clone(event);
                }
            })
            .or_insert_with(|| Arc::clone(event));
    }
}

fn merge_cache_read(retained: &mut Retained, read: CacheRead) {
    for record in read.records {
        retained
            .records
            .entry(record.id())
            .and_modify(|held| merge_record(held, &record))
            .or_insert(record);
    }
    merge_support(retained, read.support);
}

fn merge_support(retained: &mut Retained, support: Supporting) {
    for (id, event) in support.events {
        if let Some(record) = retained.records.get_mut(&id) {
            merge_body(record, event);
        } else {
            retained.support.events.insert(id, event);
        }
    }
    for (id, relays) in support.relays {
        if let Some(record) = retained.records.get_mut(&id) {
            merge_relays(record, &relays);
        } else {
            retained.support.relays.insert(id, relays);
        }
    }
    for deletion in support.deletions {
        if !retained
            .support
            .deletions
            .iter()
            .any(|known| known.id == deletion.id)
        {
            retained.support.deletions.push(deletion);
        }
    }
    for (coordinate, event) in support.newest {
        retained
            .support
            .newest
            .entry(coordinate)
            .and_modify(|held| {
                if supersedes(&event, held) {
                    *held = event.clone();
                }
            })
            .or_insert(event);
    }
    let records: Vec<_> = retained.records.values().cloned().collect();
    for record in &records {
        retain_support(retained, record);
    }
}

fn support_for(retained: &Retained, names: &Names) -> Supporting {
    let mut support = Supporting::default();
    for record in retained.records.values() {
        if names.ids.contains(&record.id()) {
            support
                .events
                .insert(record.id(), Arc::clone(record.event()));
            support.relays.insert(record.id(), record.relays().clone());
        }
    }
    for (id, event) in &retained.support.events {
        if names.ids.contains(id) {
            support.events.insert(*id, Arc::clone(event));
        }
    }
    for (id, relays) in &retained.support.relays {
        if names.ids.contains(id) {
            support.relays.insert(*id, relays.clone());
        }
    }
    support.deletions = retained.support.deletions.clone();
    for (coordinate, event) in &retained.support.newest {
        if names.addresses.contains(coordinate) {
            support.newest.insert(coordinate.clone(), Arc::clone(event));
        }
    }
    support
}

fn select(
    candidates: Vec<EventRecord>,
    support: Vec<fava_event_model::Supporting>,
    now: Timestamp,
) -> Vec<EventRecord> {
    let mut records = BTreeMap::<EventId, EventRecord>::new();
    let mut newest = BTreeMap::<Coordinate, Arc<Event>>::new();
    let mut deletions = Vec::new();

    for candidate in candidates {
        if candidate.event().kind.is_ephemeral() {
            continue;
        }
        if candidate.event().kind == Kind::EventDeletion {
            deletions.push(Arc::clone(candidate.event()));
        }
        records
            .entry(candidate.id())
            .and_modify(|held| merge_record(held, &candidate))
            .or_insert(candidate);
    }
    for source in support {
        for (id, event) in source.events {
            if let Some(record) = records.get_mut(&id) {
                merge_body(record, event);
            }
        }
        for (id, relays) in source.relays {
            if let Some(record) = records.get_mut(&id) {
                merge_relays(record, &relays);
            }
        }
        for (coordinate, event) in source.newest {
            newest
                .entry(coordinate)
                .and_modify(|held| {
                    if supersedes(&event, held) {
                        *held = event.clone();
                    }
                })
                .or_insert(event);
        }
        deletions.extend(source.deletions);
    }

    records.retain(|_, record| {
        let event = record.event();
        !expired(event, now)
            && !deletions.iter().any(|deletion| deletes(deletion, event))
            && !event.coordinate().is_some_and(|coordinate| {
                newest
                    .get(&coordinate)
                    .is_some_and(|newer| supersedes(newer, event))
            })
    });

    let mut records: Vec<_> = records.into_values().collect();
    records.sort_by(|left, right| event_order(left.event(), right.event()));
    records
}

fn without_limits(filters: &[Filter]) -> Vec<Filter> {
    filters
        .iter()
        .cloned()
        .map(|mut filter| {
            filter.limit = None;
            filter
        })
        .collect()
}

fn apply_limits(records: Vec<EventRecord>, filters: &[Filter]) -> Vec<EventRecord> {
    let mut included = BTreeSet::new();
    for filter in filters {
        included.extend(
            records
                .iter()
                .filter(|record| matches_filter(record.event(), filter))
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(EventRecord::id),
        );
    }
    records
        .into_iter()
        .filter(|record| included.contains(&record.id()))
        .collect()
}

fn merge_record(held: &mut EventRecord, incoming: &EventRecord) {
    merge_body(held, Arc::clone(incoming.event()));
    merge_relays(held, incoming.relays());
}

fn merge_body(held: &mut EventRecord, incoming: Arc<Event>) {
    if held.event().sig.is_none() && incoming.sig.is_some() {
        *held = EventRecord::new(incoming, held.relays().clone());
    }
}

fn merge_relays(held: &mut EventRecord, incoming: &BTreeMap<RelayUrl, Option<Timestamp>>) {
    let mut relays = held.relays().clone();
    for (relay, incoming) in incoming {
        relays
            .entry(relay.clone())
            .and_modify(|known| {
                if incoming > known {
                    *known = *incoming;
                }
            })
            .or_insert(*incoming);
    }
    *held = EventRecord::new(Arc::clone(held.event()), relays);
}

fn event_order(left: &Event, right: &Event) -> Ordering {
    right
        .created_at
        .cmp(&left.created_at)
        .then_with(|| left.id.cmp(&right.id))
}

fn matches_any(event: &Event, filters: &[Filter]) -> bool {
    filters.iter().any(|filter| matches_filter(event, filter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_store::{EventStore, StoreBackend};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Tag};
    use std::convert::Infallible;
    use std::io;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    fn event(keys: &Keys, kind: Kind, created_at: u64) -> Event {
        EventBuilder::new(kind, "")
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
            .into()
    }

    fn event_with_tags(
        keys: &Keys,
        kind: Kind,
        created_at: u64,
        tags: impl IntoIterator<Item = Tag>,
    ) -> Event {
        EventBuilder::new(kind, "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
            .into()
    }

    fn record(event: Event, relay: Option<Timestamp>) -> EventRecord {
        EventRecord::new(
            Arc::new(event),
            BTreeMap::from([(RelayUrl::parse("wss://relay.example").unwrap(), relay)]),
        )
    }

    #[derive(Debug, PartialEq, Eq)]
    enum CacheOperation {
        Write(Vec<EventRecord>),
        Remove(BTreeSet<EventId>),
    }

    #[derive(Clone)]
    struct RecordingBackend {
        operations: mpsc::Sender<CacheOperation>,
    }

    impl StoreBackend for RecordingBackend {
        type Error = Infallible;

        fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error> {
            self.operations
                .send(CacheOperation::Write(records.to_vec()))
                .unwrap();
            Ok(())
        }

        fn read(&self, _: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            Ok(Vec::new())
        }

        fn read_named(&self, _: &Names) -> Result<fava_event_model::Supporting, Self::Error> {
            Ok(Default::default())
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Ok(0)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            self.operations
                .send(CacheOperation::Remove(ids.clone()))
                .unwrap();
            Ok(())
        }
    }

    #[derive(Clone)]
    struct SeedBackend {
        record: EventRecord,
        reads: Arc<AtomicUsize>,
    }

    impl StoreBackend for SeedBackend {
        type Error = Infallible;

        fn write(&self, _: &[EventRecord]) -> Result<(), Self::Error> {
            Ok(())
        }

        fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            Ok(matches_any(self.record.event(), filters)
                .then(|| self.record.clone())
                .into_iter()
                .collect())
        }

        fn read_named(&self, names: &Names) -> Result<fava_event_model::Supporting, Self::Error> {
            Ok(names
                .ids
                .contains(&self.record.id())
                .then(|| Supporting {
                    events: BTreeMap::from([(self.record.id(), Arc::clone(self.record.event()))]),
                    relays: BTreeMap::from([(self.record.id(), self.record.relays().clone())]),
                    ..Default::default()
                })
                .unwrap_or_default())
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Ok(0)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn remove(&self, _: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[derive(Clone)]
    struct FirstReadOnlyBackend {
        record: EventRecord,
        reads: Arc<AtomicUsize>,
    }

    impl StoreBackend for FirstReadOnlyBackend {
        type Error = io::Error;

        fn write(&self, _: &[EventRecord]) -> Result<(), Self::Error> {
            Ok(())
        }

        fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            if self.reads.fetch_add(1, Ordering::Relaxed) == 0 {
                Ok(matches_any(self.record.event(), filters)
                    .then(|| self.record.clone())
                    .into_iter()
                    .collect())
            } else {
                Err(io::Error::other("read failed"))
            }
        }

        fn read_named(&self, _: &Names) -> Result<Supporting, Self::Error> {
            Ok(Default::default())
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Ok(0)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn remove(&self, _: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[derive(Clone)]
    struct BlockingReadBackend {
        entered: mpsc::Sender<()>,
        release: Arc<Mutex<mpsc::Receiver<()>>>,
    }

    impl StoreBackend for BlockingReadBackend {
        type Error = Infallible;

        fn write(&self, _: &[EventRecord]) -> Result<(), Self::Error> {
            Ok(())
        }

        fn read(&self, _: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            Ok(Vec::new())
        }

        fn read_named(&self, _: &Names) -> Result<Supporting, Self::Error> {
            Ok(Default::default())
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Ok(0)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn remove(&self, _: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn signed_update_keeps_the_same_id_and_accumulates_relay_observation() {
        let events = Events::new(None);
        let signed = event(&Keys::generate(), Kind::TextNote, 1);
        let unsigned = Event {
            sig: None,
            ..signed.clone()
        };
        events.update(record(unsigned, None));
        events.update(record(signed.clone(), Some(Timestamp::from_secs(2))));

        let records = events.query(&[Filter::new().id(signed.id)], false, None);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].event().sig, signed.sig);
        assert_eq!(
            records[0].relays().values().next(),
            Some(&Some(Timestamp::from_secs(2)))
        );
    }

    #[test]
    fn cache_receives_events_selected_records_and_retirements() {
        let (operations, received) = mpsc::channel();
        let events = Events::new(Some(Arc::new(EventStore::new(RecordingBackend {
            operations,
        }))));
        let keys = Keys::generate();
        let old = record(event(&keys, Kind::Metadata, 1), None);
        let new = record(
            event(&keys, Kind::Metadata, 2),
            Some(Timestamp::from_secs(2)),
        );

        events.update(old.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![old.clone()])
        );

        events.update(new.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![new])
        );
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Remove(BTreeSet::from([old.id()]))
        );
    }

    #[test]
    fn cache_off_excludes_seeded_cache_and_refresh_does_not_reread_it() {
        let reads = Arc::new(AtomicUsize::new(0));
        let cached = record(event(&Keys::generate(), Kind::TextNote, 1), None);
        let events = Events::new(Some(Arc::new(EventStore::new(SeedBackend {
            record: cached.clone(),
            reads: Arc::clone(&reads),
        }))));
        let filter = Filter::new().kind(Kind::TextNote);

        assert!(
            events
                .query(std::slice::from_ref(&filter), false, None)
                .is_empty()
        );
        let observation = events.observe(vec![filter.clone()], true, None);
        assert_eq!(
            observation.records().snapshot().as_ref().as_ref(),
            &[cached.clone()]
        );
        assert_eq!(reads.load(Ordering::Relaxed), 1);

        events.update(record(event(&Keys::generate(), Kind::Metadata, 2), None));

        assert_eq!(reads.load(Ordering::Relaxed), 1);
        assert!(
            events
                .query(std::slice::from_ref(&filter), false, None)
                .is_empty()
        );
        assert_eq!(events.query(&[filter], true, None), vec![cached]);
    }

    #[test]
    fn failed_cache_snapshot_does_not_reuse_another_observations_records() {
        let cached = record(event(&Keys::generate(), Kind::TextNote, 1), None);
        let events = Events::new(Some(Arc::new(EventStore::new(FirstReadOnlyBackend {
            record: cached.clone(),
            reads: Arc::new(AtomicUsize::new(0)),
        }))));
        let filter = Filter::new().kind(Kind::TextNote);

        let first = events.observe(vec![filter.clone()], true, None);
        let second = events.observe(vec![filter], true, None);

        assert_eq!(first.records().snapshot().as_ref().as_ref(), &[cached]);
        assert!(second.records().snapshot().is_empty());
    }

    #[test]
    fn opening_after_an_input_keeps_that_input_in_the_initial_observation() {
        let (entered, waiting) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let events = Events::new(Some(Arc::new(EventStore::new(BlockingReadBackend {
            entered,
            release: Arc::new(Mutex::new(resume)),
        }))));
        let opening = {
            let events = events.clone();
            std::thread::spawn(move || {
                events.observe(vec![Filter::new().kind(Kind::TextNote)], true, None)
            })
        };
        waiting.recv_timeout(Duration::from_secs(1)).unwrap();
        let input = record(event(&Keys::generate(), Kind::TextNote, 1), None);
        events.update(input.clone());
        release.send(()).unwrap();

        let observation = opening.join().unwrap();
        assert_eq!(observation.records().snapshot().as_ref().as_ref(), &[input]);
    }

    #[test]
    fn refilter_seeds_the_cache_once() {
        let reads = Arc::new(AtomicUsize::new(0));
        let cached = record(event(&Keys::generate(), Kind::TextNote, 1), None);
        let events = Events::new(Some(Arc::new(EventStore::new(SeedBackend {
            record: cached.clone(),
            reads: Arc::clone(&reads),
        }))));
        let observation = events.observe(vec![Filter::new().kind(Kind::Metadata)], false, None);

        observation.refilter(vec![Filter::new().kind(Kind::TextNote)], true, None);

        assert_eq!(
            observation.records().snapshot().as_ref().as_ref(),
            &[cached]
        );
        assert_eq!(reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn observation_snapshot_merges_cache_facts_with_later_input() {
        let keys = Keys::generate();
        let signed = event(&keys, Kind::TextNote, 1);
        let cached = record(signed.clone(), None);
        let relay = RelayUrl::parse("wss://confirmed.example").unwrap();
        let incoming = EventRecord::new(
            Arc::new(Event {
                sig: None,
                ..signed.clone()
            }),
            BTreeMap::from([(relay.clone(), Some(Timestamp::from_secs(2)))]),
        );
        let events = Events::new(Some(Arc::new(EventStore::new(SeedBackend {
            record: cached.clone(),
            reads: Arc::new(AtomicUsize::new(0)),
        }))));
        let filter = Filter::new().id(signed.id);

        let observation = events.observe(vec![filter], true, None);
        events.update(incoming);

        let records = observation.records().snapshot();
        assert_eq!(records[0].event().sig, signed.sig);
        assert_eq!(
            records[0].relays().get(&relay),
            Some(&Some(Timestamp::from_secs(2)))
        );
    }

    #[test]
    fn older_or_deleted_input_is_not_sent_to_the_cache() {
        let (operations, received) = mpsc::channel();
        let events = Events::new(Some(Arc::new(EventStore::new(RecordingBackend {
            operations,
        }))));
        let keys = Keys::generate();
        let old = record(event(&keys, Kind::Metadata, 1), None);
        let new = record(event(&keys, Kind::Metadata, 2), None);
        let deletion = record(
            event_with_tags(&keys, Kind::EventDeletion, 3, [Tag::event(new.id())]),
            None,
        );

        events.update(old.clone());
        let _ = received.recv_timeout(Duration::from_secs(1)).unwrap();
        events.update(new.clone());
        let _ = received.recv_timeout(Duration::from_secs(1)).unwrap();
        let _ = received.recv_timeout(Duration::from_secs(1)).unwrap();
        events.update(old.clone());
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());

        events.update(deletion);
        let _ = received.recv_timeout(Duration::from_secs(1)).unwrap();
        let _ = received.recv_timeout(Duration::from_secs(1)).unwrap();
        events.update(new);
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());
    }

    #[test]
    fn newer_source_support_excludes_an_older_candidate() {
        struct Current(EventRecord);

        impl Source for Current {
            fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
                matches_any(self.0.event(), filters)
                    .then(|| self.0.clone())
                    .into_iter()
                    .collect()
            }

            fn support(&self, names: &Names) -> fava_event_model::Supporting {
                let event = Arc::clone(self.0.event());
                let coordinate = event.coordinate().unwrap();
                names
                    .addresses
                    .contains(&coordinate)
                    .then(|| fava_event_model::Supporting {
                        newest: BTreeMap::from([(coordinate, event)]),
                        ..Default::default()
                    })
                    .unwrap_or_default()
            }
        }

        let keys = Keys::generate();
        let old = record(
            event(&keys, Kind::Metadata, 1),
            Some(Timestamp::from_secs(1)),
        );
        let new = record(
            event(&keys, Kind::Metadata, 2),
            Some(Timestamp::from_secs(2)),
        );
        let events = Events::new(None);
        events.update(old.clone());
        events.add_source(Arc::new(Current(new.clone())));

        assert_eq!(
            events.query(&[Filter::new().id(old.id())], false, None),
            Vec::<EventRecord>::new()
        );
        assert_eq!(
            events.query(&[Filter::new().id(new.id())], false, None),
            vec![new]
        );
    }

    #[test]
    fn source_deletion_and_newest_facts_reject_useless_input() {
        struct Facts(Supporting);

        impl Source for Facts {
            fn select(&self, _: &[Filter]) -> Vec<EventRecord> {
                Vec::new()
            }

            fn support(&self, _: &Names) -> Supporting {
                self.0.clone()
            }
        }

        let keys = Keys::generate();
        let old = record(event(&keys, Kind::Metadata, 1), None);
        let newer = event(&keys, Kind::Metadata, 2);
        let deletion = event_with_tags(&keys, Kind::EventDeletion, 3, [Tag::event(old.id())]);
        let (operations, received) = mpsc::channel();
        let events = Events::new(Some(Arc::new(EventStore::new(RecordingBackend {
            operations,
        }))));
        events.add_source(Arc::new(Facts(Supporting {
            deletions: vec![Arc::new(deletion)],
            newest: BTreeMap::from([(newer.coordinate().unwrap(), Arc::new(newer))]),
            ..Default::default()
        })));

        events.update(old.clone());

        assert!(
            events
                .query(&[Filter::new().id(old.id())], false, None)
                .is_empty()
        );
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());
    }

    #[test]
    fn scope_admission_uses_combined_relay_facts_for_records_and_occurrences() {
        struct RelayFact {
            id: EventId,
            relay: RelayUrl,
        }

        impl Source for RelayFact {
            fn select(&self, _: &[Filter]) -> Vec<EventRecord> {
                Vec::new()
            }

            fn support(&self, names: &Names) -> Supporting {
                names
                    .ids
                    .contains(&self.id)
                    .then(|| Supporting {
                        relays: BTreeMap::from([(
                            self.id,
                            BTreeMap::from([(self.relay.clone(), None)]),
                        )]),
                        ..Default::default()
                    })
                    .unwrap_or_default()
            }
        }

        let events = Events::new(None);
        let record = record(event(&Keys::generate(), Kind::TextNote, 1), None);
        let admitted_relay = RelayUrl::parse("wss://admitted.example").unwrap();
        events.add_source(Arc::new(RelayFact {
            id: record.id(),
            relay: admitted_relay.clone(),
        }));
        events.update(record.clone());
        let admitted = Some(BTreeSet::from([admitted_relay.clone()]));

        assert_eq!(
            events.query(&[Filter::new().id(record.id())], false, admitted.clone()),
            vec![EventRecord::new(
                Arc::clone(record.event()),
                BTreeMap::from([
                    (RelayUrl::parse("wss://relay.example").unwrap(), None),
                    (admitted_relay.clone(), None),
                ]),
            )]
        );
        assert_eq!(
            events.count(&[Filter::new().id(record.id())], false, admitted.clone()),
            1
        );
        let bare = EventRecord::new(
            Arc::new(event(&Keys::generate(), Kind::TextNote, 2)),
            BTreeMap::new(),
        );
        events.update(bare.clone());
        assert!(
            events
                .query(&[Filter::new().id(bare.id())], false, admitted.clone())
                .is_empty()
        );

        let observation = events.observe(
            vec![Filter::new().kind(Kind::Custom(20_001))],
            false,
            admitted,
        );
        let transient = EventRecord::new(
            Arc::new(event(&Keys::generate(), Kind::Custom(20_001), 2)),
            BTreeMap::from([(admitted_relay, None)]),
        );
        events.update(transient.clone());
        assert_eq!(observation.occurrences().next(), Some(transient));
    }

    #[test]
    fn observation_refreshes_through_the_same_selection_as_query() {
        let events = Events::new(None);
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
        let note = event(&Keys::generate(), Kind::TextNote, 1);
        events.update(record(note.clone(), None));

        assert_eq!(
            observation.records().snapshot().as_ref().as_ref(),
            &[record(note, None)]
        );
    }

    #[test]
    fn direct_newest_and_deletions_support_selected_records() {
        let keys = Keys::generate();
        let old = record(event(&keys, Kind::Metadata, 1), None);
        let new = record(event(&keys, Kind::Metadata, 2), None);
        let note = record(event(&keys, Kind::TextNote, 3), None);
        let deletion = record(
            event_with_tags(&keys, Kind::EventDeletion, 4, [Tag::event(note.id())]),
            None,
        );
        let events = Events::new(None);
        events.update(old.clone());
        events.update(new.clone());
        events.update(note.clone());
        events.update(deletion);

        assert!(
            events
                .query(&[Filter::new().id(old.id())], false, None)
                .is_empty()
        );
        assert!(
            events
                .query(&[Filter::new().id(note.id())], false, None)
                .is_empty()
        );
        assert_eq!(
            events.query(&[Filter::new().kind(Kind::Metadata)], false, None),
            vec![new]
        );
    }

    #[test]
    fn expiry_removes_bodies_without_forgetting_deletion_or_replacement_facts() {
        let keys = Keys::generate();
        let old = record(
            event_with_tags(
                &keys,
                Kind::Metadata,
                1,
                [Tag::expiration(Timestamp::from_secs(1))],
            ),
            None,
        );
        let newer = record(
            event_with_tags(
                &keys,
                Kind::Metadata,
                2,
                [Tag::expiration(Timestamp::from_secs(1))],
            ),
            None,
        );
        let deleted = record(
            event_with_tags(
                &keys,
                Kind::EventDeletion,
                3,
                [
                    Tag::event(old.id()),
                    Tag::expiration(Timestamp::from_secs(1)),
                ],
            ),
            None,
        );
        let mut retained = Retained::default();
        apply(&mut retained, &old, &BTreeSet::new());
        apply(&mut retained, &newer, &BTreeSet::from([old.id()]));
        apply(&mut retained, &deleted, &BTreeSet::new());

        retained.remove_expired(Timestamp::from_secs(u64::MAX));

        assert!(retained.records.is_empty());
        assert_eq!(
            retained.support.deletions,
            vec![Arc::clone(deleted.event())]
        );
        assert_eq!(
            retained
                .support
                .newest
                .get(&newer.event().coordinate().unwrap()),
            Some(newer.event())
        );
    }

    #[test]
    fn expired_causal_replay_keeps_views_closed_without_retaining_bodies() {
        let keys = Keys::generate();
        let deleted = record(event(&keys, Kind::TextNote, 1), None);
        let older = record(event(&keys, Kind::Metadata, 1), None);
        let deletion = record(
            event_with_tags(
                &keys,
                Kind::EventDeletion,
                3,
                [
                    Tag::event(deleted.id()),
                    Tag::expiration(Timestamp::from_secs(1)),
                ],
            ),
            None,
        );
        let newest = record(
            event_with_tags(
                &keys,
                Kind::Metadata,
                2,
                [Tag::expiration(Timestamp::from_secs(1))],
            ),
            None,
        );
        let expired_body = record(
            event_with_tags(
                &keys,
                Kind::TextNote,
                4,
                [Tag::expiration(Timestamp::from_secs(1))],
            ),
            None,
        );
        let (operations, received) = mpsc::channel();
        let replayed = Events::new(Some(Arc::new(EventStore::new(RecordingBackend {
            operations,
        }))));

        replayed.update(deletion.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![deletion.clone()])
        );
        replayed.update(newest.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![newest.clone()])
        );
        replayed.update(expired_body.clone());
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());

        replayed.update(deleted.clone());
        replayed.update(older.clone());
        assert!(
            replayed
                .query(&[Filter::new().id(deleted.id())], false, None)
                .is_empty()
        );
        assert!(
            replayed
                .query(&[Filter::new().id(older.id())], false, None)
                .is_empty()
        );
        assert!(
            replayed
                .query(&[Filter::new().id(expired_body.id())], false, None)
                .is_empty()
        );
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());

        let (operations, received) = mpsc::channel();
        let live = Events::new(Some(Arc::new(EventStore::new(RecordingBackend {
            operations,
        }))));
        live.update(deleted.clone());
        live.update(older.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![deleted.clone()])
        );
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![older.clone()])
        );
        let deleted_view = live.observe(vec![Filter::new().id(deleted.id())], false, None);
        let older_view = live.observe(vec![Filter::new().id(older.id())], false, None);

        live.update(deletion.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![deletion])
        );
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Remove(BTreeSet::from([deleted.id()]))
        );
        live.update(newest.clone());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Write(vec![newest])
        );
        assert_eq!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            CacheOperation::Remove(BTreeSet::from([older.id()]))
        );

        assert!(deleted_view.records().snapshot().is_empty());
        assert!(older_view.records().snapshot().is_empty());
    }

    #[test]
    fn filter_limits_apply_after_sources_are_combined() {
        struct Limited(EventRecord);

        impl Source for Limited {
            fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
                let limit = filters
                    .iter()
                    .find_map(|filter| filter.limit)
                    .unwrap_or(usize::MAX);
                matches_any(self.0.event(), filters)
                    .then(|| self.0.clone())
                    .into_iter()
                    .take(limit)
                    .collect()
            }

            fn support(&self, _: &Names) -> fava_event_model::Supporting {
                Default::default()
            }
        }

        let first = record(event(&Keys::generate(), Kind::TextNote, 1), None);
        let second = record(event(&Keys::generate(), Kind::TextNote, 2), None);
        let events = Events::new(None);
        events.add_source(Arc::new(Limited(first)));
        events.add_source(Arc::new(Limited(second.clone())));

        assert_eq!(
            events.query(&[Filter::new().kind(Kind::TextNote).limit(1)], false, None),
            vec![second]
        );
    }

    #[test]
    fn ephemeral_events_are_occurrences_not_retained_records() {
        let events = Events::new(None);
        let observation =
            events.observe(vec![Filter::new().kind(Kind::Custom(20_001))], false, None);
        let ephemeral = record(event(&Keys::generate(), Kind::Custom(20_001), 1), None);

        events.update(ephemeral.clone());

        assert!(
            events
                .query(&[Filter::new().kind(Kind::Custom(20_001))], false, None)
                .is_empty()
        );
        assert!(observation.records().snapshot().is_empty());
        assert_eq!(observation.occurrences().next(), Some(ephemeral));
        assert_eq!(observation.occurrences().next(), None);
    }

    #[test]
    fn occurrence_admission_combines_intended_and_observed_source_relays() {
        struct EphemeralFacts {
            record: EventRecord,
        }

        impl Source for EphemeralFacts {
            fn select(&self, _: &[Filter]) -> Vec<EventRecord> {
                Vec::new()
            }

            fn support(&self, names: &Names) -> Supporting {
                names
                    .ids
                    .contains(&self.record.id())
                    .then(|| Supporting {
                        events: BTreeMap::from([(
                            self.record.id(),
                            Arc::clone(self.record.event()),
                        )]),
                        relays: BTreeMap::from([(self.record.id(), self.record.relays().clone())]),
                        ..Default::default()
                    })
                    .unwrap_or_default()
            }
        }

        let event = event(&Keys::generate(), Kind::Custom(20_001), 1);
        let intended = RelayUrl::parse("wss://intended.example").unwrap();
        let observed = RelayUrl::parse("wss://observed.example").unwrap();
        let sourced = EventRecord::new(
            Arc::new(event.clone()),
            BTreeMap::from([
                (intended.clone(), None),
                (observed.clone(), Some(Timestamp::from_secs(2))),
            ]),
        );
        let incoming = EventRecord::new(Arc::new(event), BTreeMap::new());
        let events = Events::new(None);
        events.add_source(Arc::new(EphemeralFacts {
            record: sourced.clone(),
        }));
        let intended_observation = events.observe(
            vec![Filter::new().kind(Kind::Custom(20_001))],
            false,
            Some(BTreeSet::from([intended])),
        );
        let observed_observation = events.observe(
            vec![Filter::new().kind(Kind::Custom(20_001))],
            false,
            Some(BTreeSet::from([observed])),
        );

        events.update(incoming);

        assert_eq!(
            intended_observation.occurrences().next(),
            Some(sourced.clone())
        );
        assert_eq!(observed_observation.occurrences().next(), Some(sourced));
        assert!(
            events
                .query(&[Filter::new().kind(Kind::Custom(20_001))], false, None)
                .is_empty()
        );
    }

    #[test]
    fn expiry_refreshes_open_records_without_a_later_update() {
        let events = Events::new(None);
        let expiration = Timestamp::from_secs(Timestamp::now().as_secs() + 1);
        let record = record(
            event_with_tags(
                &Keys::generate(),
                Kind::TextNote,
                1,
                [Tag::expiration(expiration)],
            ),
            None,
        );
        events.update(record);
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
        let records = observation.records();
        let revision = records.revision();

        std::thread::sleep(Duration::from_secs(3));

        assert!(records.revision() > revision);
        assert!(records.snapshot().is_empty());
    }

    #[test]
    fn source_expiry_refreshes_open_records_without_a_later_update() {
        struct Visible(EventRecord);

        impl Source for Visible {
            fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
                matches_any(self.0.event(), filters)
                    .then(|| self.0.clone())
                    .into_iter()
                    .collect()
            }

            fn support(&self, _: &Names) -> fava_event_model::Supporting {
                Default::default()
            }
        }

        let expiration = Timestamp::from_secs(Timestamp::now().as_secs() + 1);
        let events = Events::new(None);
        events.add_source(Arc::new(Visible(record(
            event_with_tags(
                &Keys::generate(),
                Kind::TextNote,
                1,
                [Tag::expiration(expiration)],
            ),
            None,
        ))));
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
        let records = observation.records();
        let revision = records.revision();

        std::thread::sleep(Duration::from_secs(3));

        assert!(records.revision() > revision);
        assert!(records.snapshot().is_empty());
    }

    #[test]
    fn repeated_expiring_updates_schedule_one_owner_refresh() {
        let events = Events::new(None);
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
        let records = observation.records();
        let expiration = Timestamp::from_secs(Timestamp::now().as_secs() + 1);
        let signed = event_with_tags(
            &Keys::generate(),
            Kind::TextNote,
            1,
            [Tag::expiration(expiration)],
        );
        let unsigned = Event {
            sig: None,
            ..signed.clone()
        };

        events.update(record(unsigned, None));
        events.update(record(signed.clone(), None));
        events.update(record(signed, None));
        let revision = records.revision();

        std::thread::sleep(Duration::from_secs(3));

        assert_eq!(records.revision(), revision + 1);
        assert!(records.snapshot().is_empty());
    }

    #[test]
    fn shutdown_releases_the_change_boundary_before_joining_expiry() {
        let events = Events::new(None);
        let (ready, reached) = std::sync::mpsc::channel();
        let (proceed, released) = std::sync::mpsc::channel();
        *events.inner.expiry.before_expire.lock().unwrap() = Some((ready, released));
        {
            let mut state = events.inner.expiry.state.lock().unwrap();
            state.deadline = Some(Timestamp::now());
            events.inner.expiry.changed.notify_one();
        }
        reached
            .recv_timeout(Duration::from_secs(1))
            .expect("expiry worker reached the mutation boundary");

        let stopping = events.clone();
        let (finished, stopped) = std::sync::mpsc::channel();
        let shutdown = std::thread::spawn(move || {
            stopping.shutdown();
            finished.send(()).unwrap();
        });
        while !events.inner.closed.load(AtomicOrdering::Acquire) {
            std::thread::yield_now();
        }
        proceed.send(()).unwrap();
        stopped
            .recv_timeout(Duration::from_secs(1))
            .expect("shutdown joins expiry without holding the mutation boundary");
        shutdown.join().unwrap();
    }
}
