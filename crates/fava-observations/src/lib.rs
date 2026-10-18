//! Event reads and source-neutral live selections.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::{
    EventChange, EventChangeCallback, EventRecord, deletes, expired, matches_filter, merge_record,
    supersedes,
};
use fava_event_store::CacheRead;
use fava_live::{Changes, Live, Value};
use nostr::prelude::{EventId, Filter, RelayUrl, Timestamp};

/// Fixed filters or the current filters of a live request.
#[derive(Clone)]
pub enum Request {
    Fixed(Arc<[Filter]>),
    Live(Live<Vec<Filter>>),
}

impl Request {
    pub fn live(filters: Live<Vec<Filter>>) -> Self {
        Self::Live(filters)
    }
    fn filters(&self) -> Vec<Filter> {
        match self {
            Self::Fixed(filters) => filters.to_vec(),
            Self::Live(filters) => (*filters.snapshot()).clone(),
        }
    }
    fn changes(&self) -> Option<Changes> {
        match self {
            Self::Fixed(_) => None,
            Self::Live(filters) => Some(filters.changes()),
        }
    }
}
impl From<Filter> for Request {
    fn from(filter: Filter) -> Self {
        Self::Fixed(Arc::from([filter]))
    }
}
impl From<Vec<Filter>> for Request {
    fn from(filters: Vec<Filter>) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}
impl<const N: usize> From<[Filter; N]> for Request {
    fn from(filters: [Filter; N]) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}

/// Assembly's combined Events/cache/pending-publications read.
pub type Seed = Arc<dyn Fn(&[Filter]) -> CacheRead + Send + Sync>;

#[derive(Clone, Default)]
pub struct Observations {
    inner: Arc<Mutex<Registry>>,
}

#[derive(Default)]
struct Registry {
    next: usize,
    views: BTreeMap<usize, Weak<View>>,
    holders: BTreeMap<EventId, BTreeSet<usize>>,
}

impl Observations {
    pub fn new() -> Self {
        Self::default()
    }

    /// The event producer does not keep this registry alive.
    pub fn receiver(&self) -> EventChangeCallback {
        let inner = Arc::downgrade(&self.inner);
        Arc::new(move |change| {
            if let Some(inner) = inner.upgrade() {
                Self { inner }.update(change);
            }
        })
    }

    pub fn observe(
        &self,
        request: impl Into<Request>,
        seed: Seed,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) -> Observation {
        let request = request.into();
        let mut changes = request.changes();
        let filters = request.filters();
        let id = {
            let mut registry = self.inner.lock().expect("observations lock poisoned");
            let id = registry.next;
            registry.next += 1;
            id
        };
        let view = Arc::new(View {
            id,
            registry: Arc::clone(&self.inner),
            transition: Mutex::new(()),
            filters: Value::new(filters.clone()),
            records: Value::new(Arc::from([])),
            seed,
            admitted_relays,
            task: Mutex::new(None),
            closed: AtomicBool::new(false),
        });
        self.inner
            .lock()
            .expect("observations lock poisoned")
            .views
            .insert(id, Arc::downgrade(&view));
        view.refresh(Some(&filters), None);
        if let Some(mut changes) = changes.take() {
            let weak = Arc::downgrade(&view);
            let task = tokio::spawn(async move {
                while changes.changed().await.is_ok() {
                    let Some(view) = weak.upgrade() else {
                        return;
                    };
                    view.refresh(Some(&request.filters()), None);
                }
            });
            *view.task.lock().expect("observation task lock poisoned") = Some(task);
        }
        Observation { inner: view }
    }

    pub fn query(
        &self,
        filters: &[Filter],
        seed: &Seed,
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<EventRecord> {
        select(read(seed, filters), filters, admitted_relays, None)
    }

    pub fn count(
        &self,
        filters: &[Filter],
        seed: &Seed,
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> u64 {
        self.query(&without_limits(filters), seed, admitted_relays)
            .len() as u64
    }

    fn update(&self, change: EventChange) {
        let views = {
            let mut registry = self.inner.lock().expect("observations lock poisoned");
            registry.views.retain(|_, view| view.strong_count() > 0);
            let mut affected = BTreeSet::new();
            for id in change.superseded.iter().chain(&change.removed) {
                if let Some(holders) = registry.holders.get(id) {
                    affected.extend(holders);
                }
            }
            if let Some(record) = &change.record {
                if let Some(holders) = registry.holders.get(&record.id()) {
                    affected.extend(holders);
                }
                for (id, view) in &registry.views {
                    if let Some(view) = view.upgrade()
                        && (view
                            .filters
                            .live()
                            .snapshot()
                            .iter()
                            .any(|filter| matches_filter(record.event(), filter))
                            || view.records.live().snapshot().iter().any(|held| {
                                supersedes(record.event(), held.event())
                                    || deletes(record.event(), held.event())
                            }))
                    {
                        affected.insert(*id);
                    }
                }
            }
            affected
                .into_iter()
                .filter_map(|id| registry.views.get(&id)?.upgrade())
                .collect::<Vec<_>>()
        };
        for view in views {
            view.refresh(None, Some(&change));
        }
    }
}

pub struct Observation {
    inner: Arc<View>,
}

impl Observation {
    pub fn records(&self) -> Live<Arc<[EventRecord]>> {
        self.inner.records.live()
    }
    pub fn filters(&self) -> Live<Vec<Filter>> {
        self.inner.filters.live()
    }
    pub fn close(&self) {
        self.inner.close();
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        self.inner.close();
    }
}

struct View {
    id: usize,
    registry: Arc<Mutex<Registry>>,
    transition: Mutex<()>,
    filters: Value<Vec<Filter>>,
    records: Value<Arc<[EventRecord]>>,
    seed: Seed,
    admitted_relays: Option<BTreeSet<RelayUrl>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
}

impl View {
    fn refresh(&self, requested: Option<&[Filter]>, change: Option<&EventChange>) {
        let _transition = self
            .transition
            .lock()
            .expect("observation transition lock poisoned");
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let current_filters = self.filters.live().snapshot();
        let filters = requested.unwrap_or(current_filters.as_slice());
        let old = self.records.live().snapshot();
        let mut seeded = read(&self.seed, filters);
        // A live result retains its bodies independently of backend eviction.
        seeded.records.extend(old.iter().cloned());
        if let Some(change) = change {
            if let Some(record) = &change.record {
                seeded.records.push(record.clone());
                if record.event().kind == nostr::prelude::Kind::EventDeletion {
                    seeded.facts.deletions.push(Arc::clone(record.event()));
                }
                if let Some(coordinate) = record.event().coordinate() {
                    seeded
                        .facts
                        .latest_versions
                        .entry(coordinate)
                        .and_modify(|latest| {
                            if supersedes(record.event(), latest) {
                                *latest = Arc::clone(record.event());
                            }
                        })
                        .or_insert_with(|| Arc::clone(record.event()));
                }
            }
            seeded
                .records
                .retain(|record| !change.removed.contains(&record.id()));
        }
        let records = select(
            seeded,
            filters,
            self.admitted_relays.as_ref(),
            change.map(|change| &change.superseded),
        );
        {
            let mut registry = self.registry.lock().expect("observations lock poisoned");
            for record in old.iter() {
                if let Some(holders) = registry.holders.get_mut(&record.id()) {
                    holders.remove(&self.id);
                }
            }
            registry.holders.retain(|_, holders| !holders.is_empty());
            for record in &records {
                registry
                    .holders
                    .entry(record.id())
                    .or_default()
                    .insert(self.id);
            }
        }
        if old.as_ref().as_ref() != records.as_slice() {
            let _ = self.records.set(records.into());
        }
        if self.filters.live().snapshot().as_slice() != filters {
            let _ = self.filters.set(filters.to_vec());
        }
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _transition = self
            .transition
            .lock()
            .expect("observation transition lock poisoned");
        if let Some(task) = self
            .task
            .lock()
            .expect("observation task lock poisoned")
            .take()
        {
            task.abort();
        }
        self.records.close();
        self.filters.close();
        {
            let mut registry = self.registry.lock().expect("observations lock poisoned");
            registry.views.remove(&self.id);
            for holders in registry.holders.values_mut() {
                holders.remove(&self.id);
            }
            registry.holders.retain(|_, holders| !holders.is_empty());
        }
    }
}

fn read(seed: &Seed, filters: &[Filter]) -> CacheRead {
    seed(&without_limits(filters))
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

fn explicit_id(filter: &Filter, id: &EventId) -> bool {
    filter.ids.as_ref().is_some_and(|ids| ids.contains(id))
}

fn select(
    mut seed: CacheRead,
    filters: &[Filter],
    admitted_relays: Option<&BTreeSet<RelayUrl>>,
    superseded: Option<&BTreeSet<EventId>>,
) -> Vec<EventRecord> {
    let mut records = BTreeMap::<EventId, EventRecord>::new();
    for record in seed.records {
        records
            .entry(record.id())
            .and_modify(|held| merge_record(held, &record))
            .or_insert(record);
    }
    for record in records.values_mut() {
        if let Some(event) = seed.facts.events.get(&record.id()) {
            let known = EventRecord::new(
                Arc::clone(event),
                seed.facts
                    .relays
                    .get(&record.id())
                    .cloned()
                    .unwrap_or_default(),
            );
            merge_record(record, &known);
        }
        if record.event().kind == nostr::prelude::Kind::EventDeletion {
            seed.facts.deletions.push(Arc::clone(record.event()));
        }
        if let Some(coordinate) = record.event().coordinate() {
            seed.facts
                .latest_versions
                .entry(coordinate)
                .and_modify(|latest| {
                    if supersedes(record.event(), latest) {
                        *latest = Arc::clone(record.event());
                    }
                })
                .or_insert_with(|| Arc::clone(record.event()));
        }
    }
    let mut records: Vec<_> = records
        .into_values()
        .filter(|record| {
            !expired(record.event(), Timestamp::now())
                && !seed
                    .facts
                    .deletions
                    .iter()
                    .any(|deletion| deletes(deletion, record.event()))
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
                        && (explicit_id(filter, &record.id())
                            || (!superseded.is_some_and(|ids| ids.contains(&record.id()))
                                && !record.event().coordinate().is_some_and(|coordinate| {
                                    seed.facts
                                        .latest_versions
                                        .get(&coordinate)
                                        .is_some_and(|newer| supersedes(newer, record.event()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag};
    use std::sync::atomic::AtomicUsize;

    #[derive(Clone, Default)]
    struct Source {
        state: Arc<Mutex<CacheRead>>,
        reads: Arc<AtomicUsize>,
    }
    impl Source {
        fn seed(&self) -> Seed {
            let source = self.clone();
            Arc::new(move |_| {
                source.reads.fetch_add(1, Ordering::Relaxed);
                source.state.lock().unwrap().clone()
            })
        }
        fn put(&self, observation: &Observations, record: EventRecord) {
            let mut state = self.state.lock().unwrap();
            state.records.retain(|held| held.id() != record.id());
            state.records.push(record.clone());
            if let Some(coordinate) = record.event().coordinate() {
                state
                    .facts
                    .latest_versions
                    .insert(coordinate, Arc::clone(record.event()));
            }
            drop(state);
            observation.update(EventChange {
                record: Some(record),
                ..Default::default()
            });
        }
        fn remove(&self, observations: &Observations, id: EventId) {
            self.state
                .lock()
                .unwrap()
                .records
                .retain(|held| held.id() != id);
            observations.update(EventChange {
                removed: BTreeSet::from([id]),
                ..Default::default()
            });
        }
    }

    fn record(keys: &Keys, kind: Kind, at: u64, tag: Option<&str>) -> EventRecord {
        let mut builder =
            EventBuilder::new(kind, at.to_string()).custom_created_at(Timestamp::from_secs(at));
        if let Some(tag) = tag {
            builder = builder.tag(Tag::parse(["t", tag]).unwrap());
        }
        let event: Event = builder.finalize(keys).unwrap().into();
        EventRecord::new(Arc::new(event), BTreeMap::new())
    }
    fn ids(observation: &Observation) -> Vec<EventId> {
        observation
            .records()
            .snapshot()
            .iter()
            .map(EventRecord::id)
            .collect()
    }

    #[test]
    fn replacement_moves_tag_views_but_preserves_explicit_ids_per_filter() {
        let views = Observations::new();
        let source = Source::default();
        let author = Keys::generate();
        let first = record(&author, Kind::from(30000), 1, Some("rust"));
        source.put(&views, first.clone());
        let rust = views.observe(Filter::new().hashtag("rust"), source.seed(), None);
        let other = views.observe(Filter::new().hashtag("not-rust"), source.seed(), None);
        let latest = views.observe(Filter::new().kind(Kind::from(30000)), source.seed(), None);
        let exact = views.observe(Filter::new().id(first.id()), source.seed(), None);
        let mixed_filters = vec![
            Filter::new().id(first.id()),
            Filter::new().kind(Kind::from(30000)),
        ];
        let mixed = views.observe(mixed_filters.clone(), source.seed(), None);
        let exact_revision = exact.records().level().revision();
        let second = record(&author, Kind::from(30000), 2, Some("not-rust"));
        source.put(&views, second.clone());
        assert!(ids(&rust).is_empty());
        assert_eq!(ids(&other), vec![second.id()]);
        assert_eq!(ids(&latest), vec![second.id()]);
        assert_eq!(ids(&exact), vec![first.id()]);
        assert_eq!(exact.records().level().revision(), exact_revision);
        assert_eq!(ids(&mixed), vec![second.id(), first.id()]);
        assert_eq!(
            views
                .query(&mixed_filters, &source.seed(), None)
                .iter()
                .map(EventRecord::id)
                .collect::<Vec<_>>(),
            ids(&mixed)
        );
        let third = record(&author, Kind::from(30000), 3, None);
        source.put(&views, third.clone());
        assert!(ids(&other).is_empty());
        assert_eq!(ids(&latest), vec![third.id()]);
        assert_eq!(ids(&exact), vec![first.id()]);
    }

    #[test]
    fn removal_refills_limit_and_unrelated_input_does_not_reseed() {
        let views = Observations::new();
        let source = Source::default();
        let author = Keys::generate();
        let first = record(&author, Kind::TextNote, 1, None);
        let second = record(&author, Kind::TextNote, 2, None);
        source.put(&views, first.clone());
        source.put(&views, second.clone());
        let filters = vec![Filter::new().kind(Kind::TextNote).limit(1)];
        let view = views.observe(filters.clone(), source.seed(), None);
        assert_eq!(ids(&view), vec![second.id()]);
        assert_eq!(views.count(&filters, &source.seed(), None), 2);
        let reads = source.reads.load(Ordering::Relaxed);
        source.put(&views, record(&author, Kind::Metadata, 3, None));
        assert_eq!(source.reads.load(Ordering::Relaxed), reads);
        source.remove(&views, second.id());
        assert_eq!(ids(&view), vec![first.id()]);
    }

    #[test]
    fn live_results_survive_eviction_until_removed_including_pinned_ids() {
        let views = Observations::new();
        let source = Source::default();
        let keys = Keys::generate();
        let first = record(&keys, Kind::TextNote, 1, None);
        source.put(&views, first.clone());
        let ordinary = views.observe(Filter::new().kind(Kind::TextNote), source.seed(), None);
        let pinned = views.observe(Filter::new().id(first.id()), source.seed(), None);
        source.state.lock().unwrap().records.clear();
        let next = record(&keys, Kind::TextNote, 2, None);
        source.put(&views, next.clone());
        assert_eq!(ids(&ordinary), vec![next.id(), first.id()]);
        source.remove(&views, first.id());
        assert_eq!(ids(&ordinary), vec![next.id()]);
        assert!(ids(&pinned).is_empty());
    }

    #[test]
    fn intended_relay_facts_unsigned_updates_and_ephemeral_records_use_normal_results() {
        let views = Observations::new();
        let source = Source::default();
        let relay = RelayUrl::parse("wss://one.example").unwrap();
        let keys = Keys::generate();
        let signed = record(&keys, Kind::from(20000), 1, None);
        let mut unsigned = (**signed.event()).clone();
        unsigned.sig = None;
        let unsigned =
            EventRecord::new(Arc::new(unsigned), BTreeMap::from([(relay.clone(), None)]));
        source.put(&views, unsigned);
        let view = views.observe(
            Filter::new().kind(Kind::from(20000)),
            source.seed(),
            Some(BTreeSet::from([relay.clone()])),
        );
        assert_eq!(ids(&view), vec![signed.id()]);
        assert!(view.records().snapshot()[0].event().sig.is_none());
        let signed = EventRecord::new(
            Arc::clone(signed.event()),
            BTreeMap::from([(relay, Some(Timestamp::from_secs(2)))]),
        );
        source.put(&views, signed);
        assert!(view.records().snapshot()[0].event().sig.is_some());
        assert_eq!(
            views.count(
                &[Filter::new().kind(Kind::from(20000))],
                &source.seed(),
                None
            ),
            1
        );
    }

    #[tokio::test]
    async fn live_filters_refilter_same_view_and_close_ends_signals() {
        let views = Observations::new();
        let source = Source::default();
        let keys = Keys::generate();
        let note = record(&keys, Kind::TextNote, 1, None);
        let profile = record(&keys, Kind::Metadata, 2, None);
        source.put(&views, note.clone());
        source.put(&views, profile.clone());
        let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
        let view = views.observe(Request::live(filters.live()), source.seed(), None);
        let mut changed = view.records().changes();
        filters
            .set(vec![Filter::new().kind(Kind::Metadata)])
            .unwrap();
        changed.changed().await.unwrap();
        assert_eq!(ids(&view), vec![profile.id()]);
        view.close();
        assert!(changed.changed().await.is_err());
    }

    #[test]
    fn explicit_id_does_not_bypass_expiry_or_deletion() {
        let views = Observations::new();
        let source = Source::default();
        let keys = Keys::generate();
        let event = record(&keys, Kind::TextNote, 1, None);
        source.put(&views, event.clone());
        let view = views.observe(Filter::new().id(event.id()), source.seed(), None);
        let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::parse(["e", &event.id().to_hex()]).unwrap())
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap()
            .into();
        source.put(
            &views,
            EventRecord::new(Arc::new(deletion), BTreeMap::new()),
        );
        assert!(ids(&view).is_empty());
        let expired: Event = EventBuilder::new(Kind::TextNote, "expired")
            .tag(Tag::parse(["expiration", "1"]).unwrap())
            .finalize(&keys)
            .unwrap()
            .into();
        let expired = EventRecord::new(Arc::new(expired), BTreeMap::new());
        source.put(&views, expired.clone());
        assert!(
            views
                .query(&[Filter::new().id(expired.id())], &source.seed(), None)
                .is_empty()
        );
    }
}
