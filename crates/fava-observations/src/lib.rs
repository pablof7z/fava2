//! Event reads and source-neutral live selections.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::{
    DeletionTarget, Event, EventChange, EventChangeCallback, PreparedEvent, select_records,
};
use fava_event_store::CacheRead;
use fava_live::{Changes, Live, Value};
use nostr::prelude::{Coordinate, EventId, Filter, RelayUrl};

mod routing;
mod selection;
use routing::Routing;
use selection::{Delta, Selection};

/// What `observe` watches for its filters: either a fixed set that never changes, or the current
/// snapshot of a `Live<Vec<Filter>>` that `observe` re-reads and refilters against every time it
/// changes.
///
/// A bare `Filter`, `Vec<Filter>` or `[Filter; N]` converts into `FilterInput::Fixed`; build a
/// `FilterInput::Live` through [`FilterInput::live`].
#[derive(Clone)]
pub enum FilterInput {
    /// A filter set that stays the same for the whole life of the observation.
    Fixed(Arc<[Filter]>),
    /// The current filters of a `Live<Vec<Filter>>`; `observe` re-reads it and refilters every
    /// time it changes.
    Live(Live<Vec<Filter>>),
}

impl FilterInput {
    /// Wraps `filters` so `observe` re-reads it and refilters the observation every time it
    /// changes, instead of watching one fixed set for the observation's whole lifetime.
    ///
    /// See [`Observation::close`]'s example, which opens an observation through this
    /// constructor, changes the underlying filters, observes the refiltered result, then closes
    /// it.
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
/// Wraps one fixed `Filter` as a `FilterInput::Fixed` of length one.
impl From<Filter> for FilterInput {
    fn from(filter: Filter) -> Self {
        Self::Fixed(Arc::from([filter]))
    }
}
/// Wraps a fixed set of filters as `FilterInput::Fixed`.
impl From<Vec<Filter>> for FilterInput {
    fn from(filters: Vec<Filter>) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}
/// Wraps a fixed, const-sized array of filters as `FilterInput::Fixed`.
impl<const N: usize> From<[Filter; N]> for FilterInput {
    fn from(filters: [Filter; N]) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}

/// Supplies current records and resolved replacement/removal IDs for a filter set.
///
/// `observe`, `query`, `count` and live filter changes strip each filter's `limit` before
/// calling this closure. Admission and per-filter limits select the stored seed or one-shot
/// result afterward. Matching held bodies survive refiltering independently of seed limits.
pub type Seed = Arc<dyn Fn(&[Filter]) -> CacheRead + Send + Sync>;

/// The shared registry of every still-live observation an app has open: a cheap `Clone` handle
/// that holds no filters or records of its own, only the registry every `observe`'d view
/// registers itself in and every incoming change is matched against.
///
/// Cloning an existing `FavaObservations` shares that one registry; `FavaObservations::new()` (and the
/// equivalent `Default`) always starts a fresh, independent, empty one.
#[derive(Clone, Default)]
pub struct FavaObservations {
    inner: Arc<Mutex<Registry>>,
}

#[derive(Default)]
struct Registry {
    next: usize,
    views: BTreeMap<usize, Weak<View>>,
    holders: BTreeMap<EventId, BTreeSet<usize>>,
    coordinates: BTreeMap<Coordinate, BTreeSet<usize>>,
    routing: Routing,
}

impl FavaObservations {
    /// Creates a fresh, independent, empty registry of observations, holding no views yet.
    /// Equivalent to `FavaObservations::default()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the `EventChangeCallback` that supplies resolved event changes to affected views.
    ///
    /// Holds the registry only weakly: a view's own `Arc` into the registry, not this
    /// callback, is what keeps it alive after the last `FavaObservations` clone drops. See
    /// [`FavaObservations::observe`]'s example, which calls the callback it returns to deliver two
    /// changes to open observations.
    pub fn change_callback(&self) -> EventChangeCallback {
        let inner = Arc::downgrade(&self.inner);
        Arc::new(move |change| {
            if let Some(inner) = inner.upgrade() {
                Self { inner }.update(change);
            }
        })
    }

    /// Opens a live, filtered view over matching records: an initial seed read now, kept fresh
    /// afterward by every later matching `change_callback()` change, beyond the seed's limits,
    /// and, for a `FilterInput::Live` filter
    /// set, every filter change too.
    ///
    /// `seed` supplies current records and replacement/removal IDs;
    /// `admitted_relays` fixes, for this observation's whole lifetime, which
    /// relay facts count towards a record being included (`None` admits every combined record
    /// regardless of its relay facts). Dropping the returned `Observation`, or calling its
    /// `close()`, ends the view — see the crate documentation for exactly how a later refresh
    /// decides what a view returns.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use fava_event_model::{EventChange, EventRecord};
    /// use fava_event_store::CacheRead;
    /// use fava_observations::{FavaObservations, Seed};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    ///
    /// let keys = Keys::generate();
    /// let profile = |at: u64| {
    ///     let event = EventBuilder::new(Kind::Metadata, at.to_string())
    ///         .custom_created_at(Timestamp::from_secs(at))
    ///         .finalize(&keys)
    ///         .unwrap();
    ///     EventRecord::new(Arc::new(event.into()), Default::default())
    /// };
    /// let first = profile(1);
    /// let second = profile(2);
    /// let views = FavaObservations::new();
    /// // This host has no stored seeds; incoming changes still update its live views.
    /// let seed: Seed = Arc::new(|_| CacheRead::default());
    /// let latest = views.observe(Filter::new().kind(Kind::Metadata), seed.clone(), None);
    /// let exact = views.observe(Filter::new().id(first.id()), seed, None);
    /// let receive = views.change_callback();
    /// receive(EventChange {
    ///     event: Some(first.clone()),
    ///     ..Default::default()
    /// });
    /// receive(EventChange {
    ///     event: Some(second.clone()),
    ///     replaced: [first.id()].into(),
    ///     ..Default::default()
    /// });
    /// // `latest` tracks the current kind:0; `exact` keeps the id it asked for even though a
    /// // newer version replaced it.
    /// assert_eq!(latest.events().snapshot()[0].id, second.id());
    /// assert_eq!(exact.events().snapshot()[0].id, first.id());
    /// ```
    pub fn observe(
        &self,
        filter_input: impl Into<FilterInput>,
        seed: Seed,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
    ) -> Observation {
        let filter_input = filter_input.into();
        let mut changes = filter_input.changes();
        let filters = filter_input.filters();
        let id = {
            let mut registry = self.inner.lock().expect("observations lock poisoned");
            let id = registry.next;
            registry.next += 1;
            id
        };
        let view = Arc::new(View {
            id,
            registry: Arc::clone(&self.inner),
            selection: Mutex::new(Selection::default()),
            filters: Value::new(filters.clone()),
            events: Value::new(Arc::from([])),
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
        view.refilter(&filters);
        if let Some(mut changes) = changes.take() {
            let weak = Arc::downgrade(&view);
            let task = tokio::spawn(async move {
                while changes.changed().await.is_ok() {
                    let Some(view) = weak.upgrade() else {
                        return;
                    };
                    view.refilter(&filter_input.filters());
                }
            });
            *view.task.lock().expect("observation task lock poisoned") = Some(task);
        }
        Observation { inner: view }
    }

    /// Reads matching event bodies for `filters` right now, applying each filter's limit
    /// as a one-shot selection — this retains no view and registers nothing in the
    /// shared registry, so a later change is never delivered for this call the way it would be
    /// for an open `Observation`.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use fava_event_model::EventRecord;
    /// use fava_event_store::CacheRead;
    /// use fava_observations::{FavaObservations, Seed};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    ///
    /// let keys = Keys::generate();
    /// let event = EventBuilder::new(Kind::TextNote, "gm")
    ///     .custom_created_at(Timestamp::from_secs(1))
    ///     .finalize(&keys)
    ///     .unwrap();
    /// let record = EventRecord::new(Arc::new(event.into()), Default::default());
    ///
    /// let views = FavaObservations::new();
    /// let seeded = record.clone();
    /// let seed: Seed = Arc::new(move |_| CacheRead {
    ///     records: vec![seeded.clone()],
    ///     ..Default::default()
    /// });
    /// assert_eq!(
    ///     views.query(&[Filter::new().kind(Kind::TextNote)], &seed, None)[0].id,
    ///     record.id()
    /// );
    /// ```
    pub fn query(
        &self,
        filters: &[Filter],
        seed: &Seed,
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<Arc<Event>> {
        let seed = read(seed, filters);
        select_records(
            seed.records,
            filters,
            admitted_relays,
            &seed.replaced,
            &seed.removed,
        )
        .into_iter()
        .map(|record| Arc::clone(record.event()))
        .collect()
    }

    /// Counts every currently matching record for `filters`, the same selection `query` returns
    /// — except every filter's `limit` is stripped first, so a `limit`-bounded filter does not
    /// undercount how many records actually match.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use fava_event_model::EventRecord;
    /// use fava_event_store::CacheRead;
    /// use fava_observations::{FavaObservations, Seed};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    ///
    /// let keys = Keys::generate();
    /// let record = |at: u64| {
    ///     let event = EventBuilder::new(Kind::TextNote, at.to_string())
    ///         .custom_created_at(Timestamp::from_secs(at))
    ///         .finalize(&keys)
    ///         .unwrap();
    ///     EventRecord::new(Arc::new(event.into()), Default::default())
    /// };
    /// let records = vec![record(1), record(2)];
    ///
    /// let views = FavaObservations::new();
    /// let seeded = records.clone();
    /// let seed: Seed = Arc::new(move |_| CacheRead {
    ///     records: seeded.clone(),
    ///     ..Default::default()
    /// });
    /// let filters = [Filter::new().kind(Kind::TextNote).limit(1)];
    ///
    /// // `observe` with this same limited filter holds only the newest record...
    /// let view = views.observe(filters.to_vec(), seed.clone(), None);
    /// assert_eq!(view.events().snapshot().len(), 1);
    /// // ...but `count` reports every record that matches, limit or not.
    /// assert_eq!(views.count(&filters, &seed, None), 2);
    /// ```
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
        let prepared = change
            .event
            .as_ref()
            .map(|record| PreparedEvent::new(record.event()));
        let views = {
            let registry = self.inner.lock().expect("observations lock poisoned");
            let mut affected = change
                .event
                .as_ref()
                .zip(prepared.as_ref())
                .map(|(record, prepared)| registry.routing.matching(record.event(), prepared))
                .unwrap_or_default();
            for id in change.replaced.iter().chain(&change.removed) {
                if let Some(holders) = registry.holders.get(id) {
                    for id in holders {
                        affected.entry(*id).or_default();
                    }
                }
            }
            if let Some(record) = &change.event {
                if let Some(holders) = registry.holders.get(&record.id()) {
                    for id in holders {
                        affected.entry(*id).or_default();
                    }
                }
                if let Some(coordinate) = record.event().coordinate()
                    && let Some(holders) = registry.coordinates.get(&coordinate)
                {
                    for id in holders {
                        affected.entry(*id).or_default();
                    }
                }
            }
            for deletion in &change.deletions {
                let holders = match deletion {
                    DeletionTarget::Id { id, .. } => registry.holders.get(id),
                    DeletionTarget::Coordinate { coordinate, .. } => {
                        registry.coordinates.get(coordinate)
                    }
                };
                if let Some(holders) = holders {
                    for id in holders {
                        affected.entry(*id).or_default();
                    }
                }
            }
            affected
                .into_iter()
                .filter_map(|(id, slots)| {
                    Some((
                        registry.views.get(&id)?.upgrade()?,
                        slots,
                        registry.routing.generation(id),
                    ))
                })
                .collect::<Vec<_>>()
        };
        for (view, slots, generation) in views {
            #[cfg(test)]
            burst::work(|work| work.updates += 1);
            view.apply(&change, &slots, generation, prepared.as_ref());
        }
    }
}

/// One `observe`d view: its currently selected event bodies, its current filters, and the means to
/// end it. Not `Clone` — one `Observation` is the one strong owner of its view; the shared
/// registry only references it weakly.
pub struct Observation {
    inner: Arc<View>,
}

impl Observation {
    /// The event bodies this observation currently selects, kept live: it updates on every later
    /// change this view is affected by, and, for a `FilterInput::Live` request, on every filter
    /// change too.
    ///
    /// See [`FavaObservations::observe`]'s example, which reads this after delivering two changes
    /// through `change_callback()`.
    pub fn events(&self) -> Live<Arc<[Arc<Event>]>> {
        self.inner.events.live()
    }
    /// The filters currently in effect for this observation — the fixed set it was given, or
    /// the `FilterInput::Live` snapshot most recently refiltered against.
    ///
    /// See [`Observation::close`]'s example, which reads this after a live filter change.
    pub fn filters(&self) -> Live<Vec<Filter>> {
        self.inner.filters.live()
    }
    /// Ends this observation now: aborts its live-refilter task if `observe` was given a
    /// `FilterInput::Live` filter set, closes `events()` and `filters()` so an outstanding
    /// `changes()` waiter on either ends rather than hanging, and removes it from the shared
    /// registry so a later change never considers it again. `Drop` runs this same logic; calling
    /// it again, or dropping afterward, has no further effect. There is no way to reopen a
    /// closed `Observation` — call `observe` again for the same filters.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use std::sync::Arc;
    /// use fava_event_model::EventRecord;
    /// use fava_event_store::CacheRead;
    /// use fava_live::Value;
    /// use fava_observations::{FilterInput, FavaObservations, Seed};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    ///
    /// let keys = Keys::generate();
    /// let note = EventRecord::new(
    ///     Arc::new(
    ///         EventBuilder::new(Kind::TextNote, "note")
    ///             .custom_created_at(Timestamp::from_secs(1))
    ///             .finalize(&keys)
    ///             .unwrap()
    ///             .into(),
    ///     ),
    ///     Default::default(),
    /// );
    /// let profile = EventRecord::new(
    ///     Arc::new(
    ///         EventBuilder::new(Kind::Metadata, "profile")
    ///             .custom_created_at(Timestamp::from_secs(2))
    ///             .finalize(&keys)
    ///             .unwrap()
    ///             .into(),
    ///     ),
    ///     Default::default(),
    /// );
    ///
    /// let views = FavaObservations::new();
    /// let (seeded_note, seeded_profile) = (note.clone(), profile.clone());
    /// let seed: Seed = Arc::new(move |_| CacheRead {
    ///     records: vec![seeded_note.clone(), seeded_profile.clone()],
    ///     ..Default::default()
    /// });
    /// let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
    /// let view = views.observe(FilterInput::live(filters.live()), seed, None);
    /// assert_eq!(view.events().snapshot()[0].id, note.id());
    ///
    /// // Changing the live filters refilters this same view...
    /// let mut changed = view.events().changes();
    /// filters.set(vec![Filter::new().kind(Kind::Metadata)]).unwrap();
    /// changed.changed().await.unwrap();
    /// assert_eq!(view.events().snapshot()[0].id, profile.id());
    /// assert_eq!(view.filters().snapshot().as_slice(), &[Filter::new().kind(Kind::Metadata)]);
    ///
    /// // ...and `close()` ends its signals for good.
    /// view.close();
    /// assert!(changed.changed().await.is_err());
    /// # }
    /// ```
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
    selection: Mutex<Selection>,
    filters: Value<Vec<Filter>>,
    events: Value<Arc<[Arc<Event>]>>,
    seed: Seed,
    admitted_relays: Option<BTreeSet<RelayUrl>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
}

impl View {
    fn refilter(&self, filters: &[Filter]) {
        let mut selection = self
            .selection
            .lock()
            .expect("observation transition lock poisoned");
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        // Publish routing before the source read: arrivals wait on this transition
        // instead of falling between the source snapshot and initial registration.
        let prepared_filters: Vec<_> = filters.iter().cloned().map(Arc::new).collect();
        self.registry
            .lock()
            .expect("observations lock poisoned")
            .routing
            .insert(self.id, selection.generation() + 1, &prepared_filters);
        let next = selection.seeded(
            prepared_filters,
            read(&self.seed, filters),
            self.admitted_relays.as_ref(),
        );
        let touched = selection.memberships().chain(next.memberships()).collect();
        *selection = next;
        {
            let mut registry = self.registry.lock().expect("observations lock poisoned");
            registry.memberships(self.id, &selection, touched);
        }
        self.publish(&mut selection);
        if self.filters.live().snapshot().as_slice() != filters {
            let _ = self.filters.set(filters.to_vec());
        }
    }

    fn apply(
        &self,
        change: &EventChange,
        slots: &[usize],
        generation: usize,
        prepared: Option<&PreparedEvent<'_>>,
    ) {
        let mut selection = self
            .selection
            .lock()
            .expect("observation transition lock poisoned");
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        // A refilter may complete after routing released the registry lock.
        let rematched;
        let slots = if generation != selection.generation() {
            rematched = prepared
                .map(|prepared| selection.matching(prepared))
                .unwrap_or_default();
            rematched.as_slice()
        } else {
            slots
        };
        let Delta { touched, visible } =
            selection.apply(change, slots, self.admitted_relays.as_ref());
        if !touched.is_empty() {
            self.registry
                .lock()
                .expect("observations lock poisoned")
                .memberships(self.id, &selection, touched);
        }
        if visible {
            self.publish(&mut selection);
        }
    }

    fn publish(&self, selection: &mut Selection) {
        let records = selection.snapshot();
        let previous = self.events.live().snapshot();
        if previous.as_ref() != &records {
            let _ = self.events.set(records);
        } else {
            selection.reuse_snapshot(Arc::clone(previous.as_ref()));
        }
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let selection = self
            .selection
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
        self.events.close();
        self.filters.close();
        {
            let mut registry = self.registry.lock().expect("observations lock poisoned");
            registry.views.remove(&self.id);
            registry.routing.remove(self.id);
            for (id, coordinate) in selection.memberships() {
                unregister(&mut registry.holders, &id, self.id);
                if let Some(coordinate) = coordinate {
                    unregister(&mut registry.coordinates, &coordinate, self.id);
                }
            }
        }
    }
}

impl Registry {
    fn memberships(
        &mut self,
        view: usize,
        selection: &Selection,
        touched: BTreeMap<EventId, Option<Coordinate>>,
    ) {
        for (id, coordinate) in touched {
            if selection.contains(&id) {
                self.holders.entry(id).or_default().insert(view);
            } else {
                unregister(&mut self.holders, &id, view);
            }
            if let Some(coordinate) = coordinate {
                if selection.holds_coordinate(&coordinate) {
                    self.coordinates.entry(coordinate).or_default().insert(view);
                } else {
                    unregister(&mut self.coordinates, &coordinate, view);
                }
            }
        }
    }
}

fn unregister<K: Ord>(index: &mut BTreeMap<K, BTreeSet<usize>>, key: &K, view: usize) {
    if let Some(holders) = index.get_mut(key) {
        holders.remove(&view);
        if holders.is_empty() {
            index.remove(key);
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

#[cfg(test)]
mod burst;

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::replaces;
    use fava_event_model::{Event, EventRecord};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};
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
        fn put(&self, observation: &FavaObservations, record: EventRecord) {
            let mut state = self.state.lock().unwrap();
            let replaced: BTreeSet<_> = state
                .records
                .iter()
                .filter(|held| replaces(record.event(), held.event()))
                .map(EventRecord::id)
                .collect();
            state.replaced.extend(&replaced);
            let deletions = fava_event_model::deletion_targets(record.event());
            let removed: BTreeSet<_> = state
                .records
                .iter()
                .filter(|held| deletions.iter().any(|target| target.applies(held.event())))
                .map(EventRecord::id)
                .collect();
            state.removed.extend(&removed);
            state.records.retain(|held| held.id() != record.id());
            state.records.push(record.clone());
            drop(state);
            observation.update(EventChange {
                event: Some(record),
                replaced,
                deletions,
                removed,
            });
        }
        fn remove(&self, observations: &FavaObservations, id: EventId) {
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
            .events()
            .snapshot()
            .iter()
            .map(|event| event.id)
            .collect()
    }

    #[test]
    fn replacement_moves_tag_views_but_preserves_explicit_ids_per_filter() {
        let views = FavaObservations::new();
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
        let exact_revision = exact.events().capture().revision();
        let second = record(&author, Kind::from(30000), 2, Some("not-rust"));
        source.put(&views, second.clone());
        assert!(ids(&rust).is_empty());
        assert_eq!(ids(&other), vec![second.id()]);
        assert_eq!(ids(&latest), vec![second.id()]);
        assert_eq!(ids(&exact), vec![first.id()]);
        assert_eq!(exact.events().capture().revision(), exact_revision);
        assert_eq!(ids(&mixed), vec![second.id(), first.id()]);
        assert_eq!(
            views
                .query(&mixed_filters, &source.seed(), None)
                .iter()
                .map(|event| event.id)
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
    fn removal_keeps_limit_unfilled_and_unrelated_input_does_not_reseed() {
        let views = FavaObservations::new();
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
        assert!(ids(&view).is_empty());
    }

    #[test]
    fn live_results_survive_eviction_until_removed_including_pinned_ids() {
        let views = FavaObservations::new();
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
    fn relay_admission_precedes_limits_on_coherent_query_results() {
        let views = FavaObservations::new();
        let relay = RelayUrl::parse("wss://admitted.example").unwrap();
        let older = record(&Keys::generate(), Kind::TextNote, 1, None);
        let older = EventRecord::new(
            Arc::clone(older.event()),
            BTreeMap::from([(relay.clone(), None)]),
        );
        let newer = record(&Keys::generate(), Kind::TextNote, 2, None);
        let records = vec![older.clone(), newer];
        let seed: Seed = Arc::new(move |filters| {
            assert!(filters.iter().all(|filter| filter.limit.is_none()));
            CacheRead {
                records: select_records(
                    records.clone(),
                    filters,
                    None,
                    &BTreeSet::new(),
                    &BTreeSet::new(),
                ),
                ..Default::default()
            }
        });
        let filter = Filter::new().kind(Kind::TextNote).limit(1);
        let admitted = BTreeSet::from([relay]);
        assert_eq!(
            views.query(std::slice::from_ref(&filter), &seed, Some(&admitted)),
            vec![Arc::clone(older.event())]
        );
        let observation = views.observe(filter, seed, Some(admitted));
        assert_eq!(
            observation.events().snapshot().as_ref().as_ref(),
            &[Arc::clone(older.event())]
        );
    }

    #[test]
    fn intended_relay_facts_unsigned_updates_and_ephemeral_records_use_normal_results() {
        let views = FavaObservations::new();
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
        assert!(view.events().snapshot()[0].sig.is_none());
        let signed = EventRecord::new(
            Arc::clone(signed.event()),
            BTreeMap::from([(relay, Some(Timestamp::from_secs(2)))]),
        );
        source.put(&views, signed);
        assert!(view.events().snapshot()[0].sig.is_some());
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
        let views = FavaObservations::new();
        let source = Source::default();
        let keys = Keys::generate();
        let note = record(&keys, Kind::TextNote, 1, None);
        let profile = record(&keys, Kind::Metadata, 2, None);
        source.put(&views, note.clone());
        source.put(&views, profile.clone());
        let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
        let view = views.observe(FilterInput::live(filters.live()), source.seed(), None);
        let mut changed = view.events().changes();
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
        let views = FavaObservations::new();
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

    #[test]
    fn interpreted_deletion_reaches_evicted_holders_without_refill() {
        let views = FavaObservations::new();
        let source = Source::default();
        let alice = Keys::generate();
        let bodies: Vec<_> = (1..=21)
            .map(|at| record(&alice, Kind::TextNote, at, None))
            .collect();
        for body in &bodies {
            source.put(&views, body.clone());
        }
        let view = views.observe(
            Filter::new().kind(Kind::TextNote).limit(20),
            source.seed(),
            None,
        );
        let target = bodies.last().unwrap();
        let exact = views.observe(Filter::new().id(target.id()), source.seed(), None);
        assert_eq!(ids(&view).len(), 20);
        let reads = source.reads.load(Ordering::Relaxed);
        source.state.lock().unwrap().records.clear();
        // Empty tags deliberately prove the view applies the interpreted effect, not NIP-09 parsing.
        let deletion = record(&alice, Kind::EventDeletion, 22, None);
        views.change_callback()(EventChange {
            event: Some(deletion),
            deletions: vec![fava_event_model::DeletionTarget::Id {
                id: target.id(),
                author: alice.public_key(),
            }],
            ..Default::default()
        });
        assert_eq!(ids(&view).len(), 19);
        assert!(ids(&exact).is_empty());
        assert_eq!(source.reads.load(Ordering::Relaxed), reads);
        source.put(&views, record(&alice, Kind::TextNote, 23, None));
        assert_eq!(ids(&view).len(), 20);
    }

    #[test]
    fn alternatives_are_indexed_once_and_residual_constraints_still_apply() {
        let views = FavaObservations::new();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let seed: Seed = Arc::new(|_| CacheRead::default());
        let filter = Filter::new()
            .authors([alice.public_key(), bob.public_key()])
            .kinds([Kind::TextNote, Kind::Metadata])
            .hashtags(["rust", "nostr"])
            .since(Timestamp::from_secs(10))
            .until(Timestamp::from_secs(20));
        let constrained = views.observe(filter, seed.clone(), None);
        let tags = views.observe(Filter::new().hashtags(["rust", "nostr"]), seed, None);
        let body: Event = EventBuilder::new(Kind::Metadata, "both tags")
            .tags([
                Tag::hashtag("nostr"),
                Tag::hashtag("rust"),
                Tag::hashtag("nostr"),
            ])
            .custom_created_at(Timestamp::from_secs(20))
            .finalize(&bob)
            .unwrap()
            .into();
        let body = EventRecord::new(Arc::new(body), Default::default());
        burst::work(|work| *work = Default::default());
        views.update(EventChange {
            event: Some(body.clone()),
            ..Default::default()
        });
        assert_eq!(ids(&constrained), vec![body.id()]);
        assert_eq!(ids(&tags), vec![body.id()]);
        burst::work(|work| assert_eq!(work.predicates, 2, "one full match per indexed filter"));
        let late = record(&bob, Kind::TextNote, 21, Some("nostr"));
        views.update(EventChange {
            event: Some(late.clone()),
            ..Default::default()
        });
        assert_eq!(ids(&constrained), vec![body.id()]);
        assert_eq!(ids(&tags), vec![late.id(), body.id()]);
    }

    #[test]
    fn seed_limits_apply_independently_before_combining_filters() {
        let views = FavaObservations::new();
        let source = Source::default();
        let author = Keys::generate();
        let first = record(&author, Kind::TextNote, 1, None);
        let second = record(&author, Kind::TextNote, 2, None);
        let third = record(&author, Kind::TextNote, 3, None);
        for event in [&first, &second, &third] {
            source.put(&views, event.clone());
        }
        let view = views.observe(
            [
                Filter::new().kind(Kind::TextNote).limit(2),
                Filter::new().id(first.id()),
            ],
            source.seed(),
            None,
        );
        source.remove(&views, third.id());
        assert_eq!(ids(&view), vec![second.id(), first.id()]);
        let later_arrival = record(&author, Kind::TextNote, 0, None);
        source.put(&views, later_arrival.clone());
        assert_eq!(
            ids(&view),
            vec![second.id(), first.id(), later_arrival.id()]
        );
    }

    #[test]
    fn held_coordinate_effects_route_without_cached_ids_or_matching_new_body() {
        let views = FavaObservations::new();
        let source = Source::default();
        let alice = Keys::generate();
        let old = record(&alice, Kind::Metadata, 1, Some("rust"));
        source.put(&views, old.clone());
        let tagged = views.observe(Filter::new().hashtag("rust"), source.seed(), None);
        let exact = views.observe(Filter::new().id(old.id()), source.seed(), None);
        let reads = source.reads.load(Ordering::Relaxed);
        *source.state.lock().unwrap() = CacheRead::default();
        views.update(EventChange {
            event: Some(record(&alice, Kind::Metadata, 2, Some("other"))),
            ..Default::default()
        });
        assert!(ids(&tagged).is_empty());
        assert_eq!(ids(&exact), vec![old.id()]);
        views.update(EventChange {
            deletions: vec![DeletionTarget::Coordinate {
                coordinate: old.event().coordinate().unwrap(),
                before: Timestamp::from_secs(1),
            }],
            ..Default::default()
        });
        assert!(ids(&exact).is_empty());
        assert_eq!(source.reads.load(Ordering::Relaxed), reads);
    }

    #[test]
    fn relay_admission_persists_and_metadata_only_updates_do_not_wake() {
        let views = FavaObservations::new();
        let seed: Seed = Arc::new(|_| CacheRead::default());
        let alice = Keys::generate();
        let signed = record(&alice, Kind::TextNote, 1, None);
        let mut unsigned = (**signed.event()).clone();
        unsigned.sig = None;
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let view = views.observe(
            Filter::new().kind(Kind::TextNote),
            seed,
            Some([a.clone()].into()),
        );
        views.update(EventChange {
            event: Some(EventRecord::new(
                Arc::new(unsigned),
                [(a.clone(), None)].into(),
            )),
            ..Default::default()
        });
        let confirmed = EventRecord::new(
            Arc::clone(signed.event()),
            [(b.clone(), Some(Timestamp::from_secs(2)))].into(),
        );
        let unsigned_revision = view.events().revision();
        views.update(EventChange {
            event: Some(confirmed.clone()),
            ..Default::default()
        });
        let event = view.events().snapshot()[0].clone();
        assert!(event.sig.is_some());
        let revision = view.events().revision();
        assert!(revision > unsigned_revision);
        views.update(EventChange {
            event: Some(confirmed),
            ..Default::default()
        });
        assert_eq!(view.events().revision(), revision);
        views.update(EventChange {
            event: Some(EventRecord::new(
                Arc::clone(&event),
                [(a.clone(), Some(Timestamp::from_secs(3)))].into(),
            )),
            ..Default::default()
        });
        assert_eq!(view.events().revision(), revision);
        views.update(EventChange {
            deletions: vec![DeletionTarget::Id {
                id: event.id,
                author: Keys::generate().public_key(),
            }],
            ..Default::default()
        });
        assert_eq!(view.events().revision(), revision);
        views.update(EventChange {
            deletions: vec![DeletionTarget::Id {
                id: event.id,
                author: alice.public_key(),
            }],
            ..Default::default()
        });
        assert!(ids(&view).is_empty());
        view.close();
        let registry = views.inner.lock().unwrap();
        assert!(registry.holders.is_empty());
        assert!(registry.coordinates.is_empty());
        assert!(
            registry
                .routing
                .matching(&event, &PreparedEvent::new(&event))
                .is_empty()
        );
    }

    #[tokio::test]
    async fn exact_id_held_replacement_stays_replaced_after_eviction_and_refilter() {
        let views = FavaObservations::new();
        let source = Source::default();
        let alice = Keys::generate();
        let old = record(&alice, Kind::Metadata, 1, None);
        source.put(&views, old.clone());
        let filters = Value::new(vec![Filter::new().id(old.id())]);
        let view = views.observe(FilterInput::live(filters.live()), source.seed(), None);
        source.put(&views, record(&alice, Kind::Metadata, 2, None));
        *source.state.lock().unwrap() = CacheRead::default();
        assert_eq!(ids(&view), vec![old.id()]);
        // A later same-ID contribution must not reset the interpreted disposition.
        views.update(EventChange {
            event: Some(old),
            ..Default::default()
        });
        let mut changed = view.events().changes();
        filters
            .set(vec![Filter::new().kind(Kind::Metadata)])
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(ids(&view).is_empty());
    }

    #[test]
    fn unrelated_registrations_are_not_considered_for_each_arrival() {
        let views = FavaObservations::new();
        let seed: Seed = Arc::new(|_| CacheRead::default());
        let event = record(&Keys::generate(), Kind::TextNote, 1, None);
        let observers: Vec<_> = (0u64..1000)
            .map(|index| {
                let mut bytes = [0; 32];
                bytes[..8].copy_from_slice(&index.to_be_bytes());
                let id = if index == 500 {
                    event.id()
                } else {
                    EventId::from_byte_array(bytes)
                };
                views.observe(Filter::new().id(id), seed.clone(), None)
            })
            .collect();
        burst::work(|work| *work = Default::default());
        views.update(EventChange {
            event: Some(event.clone()),
            ..Default::default()
        });
        burst::work(|work| {
            assert_eq!(work.candidates, 1);
            assert_eq!(work.predicates, 1);
            assert_eq!(work.updates, 1);
            assert_eq!(work.held_checks, 0);
        });
        assert_eq!(ids(&observers[500]), vec![event.id()]);
    }

    #[test]
    fn routed_slots_are_rematched_after_a_concurrent_refilter() {
        let registry = FavaObservations::new();
        let seed: Seed = Arc::new(|_| CacheRead::default());
        let view = registry.observe(
            [
                Filter::new().kind(Kind::Metadata),
                Filter::new().kind(Kind::TextNote),
            ],
            seed,
            None,
        );
        let event = record(&Keys::generate(), Kind::TextNote, 1, None);
        let prepared = PreparedEvent::new(event.event());
        let (slots, generation) = {
            let registry = registry.inner.lock().unwrap();
            (
                registry.routing.matching(event.event(), &prepared)[&view.inner.id].clone(),
                registry.routing.generation(view.inner.id),
            )
        };
        assert_eq!(slots, vec![1]);
        view.inner.refilter(&[Filter::new().kind(Kind::Metadata)]);
        let change = EventChange {
            event: Some(event.clone()),
            ..Default::default()
        };
        view.inner
            .apply(&change, &slots, generation, Some(&prepared));
        assert!(ids(&view).is_empty());

        let generation = registry
            .inner
            .lock()
            .unwrap()
            .routing
            .generation(view.inner.id);
        view.inner.refilter(&[Filter::new().kind(Kind::TextNote)]);
        view.inner.apply(&change, &[], generation, Some(&prepared));
        assert_eq!(ids(&view), vec![event.id()]);
    }

    #[test]
    fn initial_seed_read_has_routing_before_its_snapshot_returns() {
        let registry = FavaObservations::new();
        let (captured, snapshot) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let resume = Mutex::new(resume);
        let seed: Seed = Arc::new(move |_| {
            let empty = CacheRead::default();
            captured.send(()).unwrap();
            resume.lock().unwrap().recv().unwrap();
            empty
        });
        let opener = registry.clone();
        let opening = std::thread::spawn(move || {
            opener.observe(Filter::new().kind(Kind::TextNote), seed, None)
        });
        snapshot.recv().unwrap();
        let event = record(&Keys::generate(), Kind::TextNote, 1, None);
        {
            let registry = registry.inner.lock().unwrap();
            assert_eq!(
                registry
                    .routing
                    .matching(event.event(), &PreparedEvent::new(event.event()))
                    .len(),
                1
            );
        }
        let arrival = event.clone();
        let producer = std::thread::spawn(move || {
            registry.update(EventChange {
                event: Some(arrival),
                ..Default::default()
            })
        });
        release.send(()).unwrap();
        let view = opening.join().unwrap();
        producer.join().unwrap();
        assert_eq!(ids(&view), vec![event.id()]);
    }

    #[test]
    fn limits_cap_seed_only_and_older_live_events_join_without_eviction() {
        let registry = FavaObservations::new();
        let source = Source::default();
        let keys = Keys::generate();
        let stored = record(&keys, Kind::TextNote, 10, None);
        source.put(&registry, stored.clone());
        let view = registry.observe(
            Filter::new().kind(Kind::TextNote).limit(1),
            source.seed(),
            None,
        );
        let zero = registry.observe(
            Filter::new().kind(Kind::TextNote).limit(0),
            source.seed(),
            None,
        );
        assert_eq!(ids(&view), vec![stored.id()]);
        assert!(ids(&zero).is_empty());
        let older = record(&keys, Kind::TextNote, 1, None);
        source.put(&registry, older.clone());
        assert_eq!(ids(&view), vec![stored.id(), older.id()]);
        assert_eq!(ids(&zero), vec![older.id()]);
        let newer = record(&keys, Kind::TextNote, 11, None);
        source.put(&registry, newer.clone());
        assert_eq!(ids(&view), vec![newer.id(), stored.id(), older.id()]);
        assert_eq!(ids(&zero), vec![newer.id(), older.id()]);
        source.remove(&registry, stored.id());
        assert_eq!(ids(&view), vec![newer.id(), older.id()]);
    }

    #[test]
    fn refilter_preserves_matching_held_events_and_limits_only_new_seed() {
        let registry = FavaObservations::new();
        let source = Source::default();
        let keys = Keys::generate();
        let first = record(&keys, Kind::TextNote, 1, None);
        let second = record(&keys, Kind::TextNote, 2, None);
        let view = registry.observe(
            Filter::new().kind(Kind::TextNote).limit(1),
            source.seed(),
            None,
        );
        source.put(&registry, first.clone());
        source.put(&registry, second.clone());
        let third = record(&keys, Kind::TextNote, 3, None);
        let fourth = record(&keys, Kind::TextNote, 4, None);
        source.state.lock().unwrap().records = vec![third, fourth.clone()];
        view.inner
            .refilter(&[Filter::new().kind(Kind::TextNote).limit(0)]);
        assert_eq!(ids(&view), vec![second.id(), first.id()]);
        view.inner
            .refilter(&[Filter::new().kind(Kind::TextNote).limit(1)]);
        assert_eq!(ids(&view), vec![fourth.id(), second.id(), first.id()]);
    }

    #[test]
    fn later_relay_association_can_admit_a_previously_unselected_body() {
        let registry = FavaObservations::new();
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let body = record(&Keys::generate(), Kind::TextNote, 1, None);
        let view = registry.observe(
            Filter::new().kind(Kind::TextNote).limit(0),
            Arc::new(|_| CacheRead::default()),
            Some([a.clone()].into()),
        );
        registry.update(EventChange {
            event: Some(EventRecord::new(
                Arc::clone(body.event()),
                [(b, None)].into(),
            )),
            ..Default::default()
        });
        assert!(ids(&view).is_empty());
        registry.update(EventChange {
            event: Some(EventRecord::new(
                Arc::clone(body.event()),
                [(a, None)].into(),
            )),
            ..Default::default()
        });
        assert_eq!(ids(&view), vec![body.id()]);
    }
}
