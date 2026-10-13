//! Combined event selection and observations.
#![doc = include_str!("../README.md")]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use fava_event_model::{
    Event, EventRecord, Names, Source, deletes, expired, matches_filter, supersedes,
};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_live::{Changes, Live, Value};
use nostr::prelude::{Coordinate, EventId, Filter, Kind, RelayUrl, Timestamp};

/// The owner of useful-event selection across all event sources.
#[derive(Clone)]
pub struct Events {
    inner: Arc<Inner>,
}

struct Inner {
    records: Mutex<BTreeMap<EventId, EventRecord>>,
    sources: Mutex<Vec<Arc<dyn Source>>>,
    cache: Mutex<Option<Arc<dyn EventCache>>>,
    observations: Mutex<Vec<Weak<ObservationInner>>>,
    expiry: Arc<Expiry>,
}

struct Expiry {
    state: Mutex<ExpiryState>,
    changed: Condvar,
}

#[derive(Default)]
struct ExpiryState {
    deadline: Option<Timestamp>,
    closed: bool,
}

impl Default for Events {
    fn default() -> Self {
        let expiry = Arc::new(Expiry {
            state: Mutex::new(ExpiryState::default()),
            changed: Condvar::new(),
        });
        let inner = Arc::new(Inner {
            records: Mutex::new(BTreeMap::new()),
            sources: Mutex::new(Vec::new()),
            cache: Mutex::new(None),
            observations: Mutex::new(Vec::new()),
            expiry: Arc::clone(&expiry),
        });
        std::thread::spawn({
            let inner = Arc::downgrade(&inner);
            move || expiry_worker(expiry, inner)
        });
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
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds Events with its optional concrete event cache attached to reads and writes.
    pub fn with_store<B>(store: EventStore<B>) -> Self
    where
        B: StoreBackend + Clone + Send + Sync + 'static,
    {
        let events = Self::new();
        let store: Arc<dyn EventCache> = Arc::new(store);
        *events
            .inner
            .cache
            .lock()
            .expect("event cache lock poisoned") = Some(store);
        events
    }

    /// Adds a source to the one combined read path.
    pub fn add_source(&self, source: Arc<dyn Source>) {
        self.inner
            .sources
            .lock()
            .expect("event sources lock poisoned")
            .push(source);
        self.refresh_observations();
    }

    /// Updates the record known directly by Events.
    ///
    /// A later body for the same id replaces the earlier body; relay facts are
    /// accumulated, so an intended relay never erases an observation.
    pub fn update(&self, record: EventRecord) {
        if record.event().kind.is_ephemeral() {
            self.deliver_occurrence(record);
            return;
        }

        let id = record.id();
        let (stored, retired) = {
            let mut records = self
                .inner
                .records
                .lock()
                .expect("event records lock poisoned");
            records
                .entry(id)
                .and_modify(|held| merge_record(held, &record))
                .or_insert(record);
            let stored = records
                .get(&id)
                .expect("inserted event record missing")
                .clone();
            let retired = records
                .values()
                .filter(|held| {
                    held.id() != stored.id()
                        && (deletes(stored.event(), held.event())
                            || supersedes(stored.event(), held.event()))
                })
                .map(EventRecord::id)
                .collect();
            (stored, retired)
        };
        if let Some(cache) = self
            .inner
            .cache
            .lock()
            .expect("event cache lock poisoned")
            .as_ref()
            .cloned()
        {
            cache.persist(vec![stored], retired);
        }
        self.refresh_observations();
    }

    /// Returns the current combined selection.
    pub fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        let sources = self
            .inner
            .sources
            .lock()
            .expect("event sources lock poisoned")
            .clone();
        let cache = self
            .inner
            .cache
            .lock()
            .expect("event cache lock poisoned")
            .as_ref()
            .cloned();
        let selection_filters = without_limits(filters);
        let mut candidates: Vec<_> = self
            .inner
            .records
            .lock()
            .expect("event records lock poisoned")
            .values()
            .filter(|record| matches_any(record.event(), &selection_filters))
            .cloned()
            .collect();
        for source in &sources {
            candidates.extend(source.select(&selection_filters));
        }
        if let Some(cache) = &cache {
            candidates.extend(cache.select(&selection_filters));
        }

        let names = Names {
            ids: candidates.iter().map(EventRecord::id).collect(),
            addresses: candidates
                .iter()
                .filter_map(|record| record.event().coordinate())
                .collect(),
        };
        let mut support = vec![self.direct_support(&names)];
        support.extend(
            sources
                .iter()
                .map(|source| source.support(&names))
                .collect::<Vec<_>>(),
        );
        if let Some(cache) = &cache {
            support.push(cache.support(&names));
        }
        apply_limits(select(candidates, support, Timestamp::now()), filters)
    }

    /// Counts the current combined selection without each filter's read limit.
    pub fn count(&self, filters: &[Filter]) -> u64 {
        let filters: Vec<_> = filters
            .iter()
            .cloned()
            .map(|mut filter| {
                filter.limit = None;
                filter
            })
            .collect();
        self.query(&filters).len() as u64
    }

    /// Starts a source-neutral observation of the combined selection.
    pub fn observe(&self, filters: Vec<Filter>) -> Observation {
        let records = Arc::<[EventRecord]>::from(self.query(&filters));
        let inner = Arc::new(ObservationInner {
            filters: Mutex::new(filters),
            records: Value::new(records),
            occurrences: Mutex::new(VecDeque::new()),
            occurrence_changes: Value::new(()),
        });
        self.inner
            .observations
            .lock()
            .expect("event observations lock poisoned")
            .push(Arc::downgrade(&inner));
        self.reschedule_expiry();
        Observation {
            events: self.clone(),
            inner,
        }
    }

    fn refresh_observations(&self) {
        let observations = self.observations();
        for observation in observations {
            let filters = observation
                .filters
                .lock()
                .expect("observation filters lock poisoned")
                .clone();
            let _ = observation
                .records
                .set(Arc::<[EventRecord]>::from(self.query(&filters)));
        }
        self.reschedule_expiry();
    }

    fn direct_support(&self, names: &Names) -> fava_event_model::Supporting {
        let records = self
            .inner
            .records
            .lock()
            .expect("event records lock poisoned");
        let mut support = fava_event_model::Supporting::default();
        for record in records.values() {
            let event = record.event();
            if names.ids.contains(&record.id()) {
                support.events.insert(record.id(), Arc::clone(event));
                support.relays.insert(record.id(), record.relays().clone());
            }
            if event.kind == Kind::EventDeletion {
                support.deletions.push(Arc::clone(event));
            }
            if let Some(coordinate) = event
                .coordinate()
                .filter(|coordinate| names.addresses.contains(coordinate))
            {
                support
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
        support
    }

    fn deliver_occurrence(&self, record: EventRecord) {
        let observations = self.observations();
        for observation in observations {
            let filters = observation
                .filters
                .lock()
                .expect("observation filters lock poisoned")
                .clone();
            if matches_any(record.event(), &filters) {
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
        Events { inner }.refresh_observations();
    }
}

/// A live view of one combined selection.
pub struct Observation {
    events: Events,
    inner: Arc<ObservationInner>,
}

struct ObservationInner {
    filters: Mutex<Vec<Filter>>,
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

    pub fn refilter(&self, filters: Vec<Filter>) {
        *self
            .inner
            .filters
            .lock()
            .expect("observation filters lock poisoned") = filters;
        self.events.refresh_observations();
    }

    pub fn close(self) {}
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
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Tag};
    use std::convert::Infallible;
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

    #[test]
    fn signed_update_keeps_the_same_id_and_accumulates_relay_observation() {
        let events = Events::new();
        let signed = event(&Keys::generate(), Kind::TextNote, 1);
        let unsigned = Event {
            sig: None,
            ..signed.clone()
        };
        events.update(record(unsigned, None));
        events.update(record(signed.clone(), Some(Timestamp::from_secs(2))));

        let records = events.query(&[Filter::new().id(signed.id)]);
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
        let events = Events::with_store(EventStore::new(RecordingBackend { operations }));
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
        let events = Events::new();
        events.update(old.clone());
        events.add_source(Arc::new(Current(new.clone())));

        assert_eq!(
            events.query(&[Filter::new().id(old.id())]),
            Vec::<EventRecord>::new()
        );
        assert_eq!(events.query(&[Filter::new().id(new.id())]), vec![new]);
    }

    #[test]
    fn observation_refreshes_through_the_same_selection_as_query() {
        let events = Events::new();
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)]);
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
        let events = Events::new();
        events.update(old.clone());
        events.update(new.clone());
        events.update(note.clone());
        events.update(deletion);

        assert!(events.query(&[Filter::new().id(old.id())]).is_empty());
        assert!(events.query(&[Filter::new().id(note.id())]).is_empty());
        assert_eq!(
            events.query(&[Filter::new().kind(Kind::Metadata)]),
            vec![new]
        );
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
        let events = Events::new();
        events.add_source(Arc::new(Limited(first)));
        events.add_source(Arc::new(Limited(second.clone())));

        assert_eq!(
            events.query(&[Filter::new().kind(Kind::TextNote).limit(1)]),
            vec![second]
        );
    }

    #[test]
    fn ephemeral_events_are_occurrences_not_retained_records() {
        let events = Events::new();
        let observation = events.observe(vec![Filter::new().kind(Kind::Custom(20_001))]);
        let ephemeral = record(event(&Keys::generate(), Kind::Custom(20_001), 1), None);

        events.update(ephemeral.clone());

        assert!(
            events
                .query(&[Filter::new().kind(Kind::Custom(20_001))])
                .is_empty()
        );
        assert!(observation.records().snapshot().is_empty());
        assert_eq!(observation.occurrences().next(), Some(ephemeral));
        assert_eq!(observation.occurrences().next(), None);
    }

    #[test]
    fn expiry_refreshes_open_records_without_a_later_update() {
        let events = Events::new();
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
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)]);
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
        let events = Events::new();
        events.add_source(Arc::new(Visible(record(
            event_with_tags(
                &Keys::generate(),
                Kind::TextNote,
                1,
                [Tag::expiration(expiration)],
            ),
            None,
        ))));
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)]);
        let records = observation.records();
        let revision = records.revision();

        std::thread::sleep(Duration::from_secs(3));

        assert!(records.revision() > revision);
        assert!(records.snapshot().is_empty());
    }

    #[test]
    fn repeated_expiring_updates_schedule_one_owner_refresh() {
        let events = Events::new();
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)]);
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
}
