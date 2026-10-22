//! Event reads and source-neutral live selections.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::{DeletionTarget, Event, EventChange, PreparedEvent, select_records};
use fava_event_store::CacheRead;
use fava_events::FavaEvents;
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

/// The shared registry of every still-live observation an app has open: a cheap `Clone` handle
/// that holds no filters or records of its own, only the registry every `observe`'d view
/// registers itself in and every incoming change is matched against.
///
/// Backfills come from the [`FavaEvents`] it was created over: `observe`, `query` and live filter
/// changes call `FavaEvents::query` with each filter's `limit` stripped. Admission and
/// per-filter limits select the stored backfill or one-shot result afterward. Matching held events
/// survive refiltering independently of backfill limits.
///
/// Cloning an existing `FavaObservations` shares that one registry.
#[derive(Clone)]
pub struct FavaObservations {
    inner: Arc<Mutex<Registry>>,
    events: FavaEvents,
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
    /// Creates an empty registry over `events` and installs, through
    /// [`FavaEvents::on_change`], the callback that delivers every resolved change to affected
    /// views. Create one `FavaObservations` per `FavaEvents`; a second one panics.
    ///
    /// The callback holds the registry only weakly: open observations, not the callback, keep
    /// it alive after the last `FavaObservations` clone drops. See
    /// [`FavaObservations::observe`]'s example, which delivers two changes to open
    /// observations through `FavaEvents::accept`.
    pub fn new(events: FavaEvents) -> Self {
        let inner = Arc::new(Mutex::new(Registry::default()));
        let registry = Arc::downgrade(&inner);
        events.on_change(Arc::new(move |change| {
            if let Some(registry) = registry.upgrade() {
                deliver(&registry, change);
            }
        }));
        Self { inner, events }
    }

    /// Opens a live, filtered view over matching records: an initial backfill read from
    /// `FavaEvents::query` now, kept fresh afterward by every later matching resolved change,
    /// beyond the backfill's limits, and, for a `FilterInput::Live` filter set, every filter change
    /// too.
    ///
    /// `admitted_relays` fixes, for this observation's whole lifetime, which
    /// relays count towards a record being included (`None` admits every combined record
    /// regardless of its relays). Dropping the returned `Observation`, or calling its
    /// `close()`, ends the view — see the crate documentation for exactly how a later refresh
    /// decides what a view returns.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use std::sync::{Arc, Mutex};
    /// use fava_event_model::EventRecord;
    /// use fava_event_store::EventStore;
    /// use fava_event_store_sqlite::SqliteStoreBackend;
    /// use fava_events::FavaEvents;
    /// use fava_observations::FavaObservations;
    /// use fava_publications::{FavaPublications, PublicationRecord, PublicationStore, StoreFailure};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    /// # #[derive(Default)]
    /// # struct MemoryStore(Mutex<Vec<PublicationRecord>>);
    /// # impl PublicationStore for MemoryStore {
    /// #     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
    /// #         Ok(self.0.lock().unwrap().clone())
    /// #     }
    /// #     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
    /// #         self.0.lock().unwrap().push(publication.clone());
    /// #         Ok(())
    /// #     }
    /// # }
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
    /// let cache = Arc::new(EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()));
    /// let events = FavaEvents::new(FavaPublications::open(MemoryStore::default()).unwrap(), cache);
    /// let views = FavaObservations::new(events.clone());
    /// let latest = views.observe(Filter::new().kind(Kind::Metadata), None);
    /// let exact = views.observe(Filter::new().id(first.id()), None);
    /// let mut changes = latest.events().changes();
    /// events.accept(first.clone());
    /// events.accept(second.clone());
    /// while latest.events().snapshot().first().map(|event| event.id) != Some(second.id()) {
    ///     changes.changed().await.unwrap();
    /// }
    /// // `latest` tracks the current kind:0; `exact` keeps the id it asked for even though a
    /// // newer version replaced it.
    /// assert_eq!(latest.events().snapshot()[0].id, second.id());
    /// assert_eq!(exact.events().snapshot()[0].id, first.id());
    /// # }
    /// ```
    pub fn observe(
        &self,
        filter_input: impl Into<FilterInput>,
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
            source: self.events.clone(),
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

    /// Reads matching events for `filters` right now, applying each filter's limit
    /// as a one-shot selection — this retains no view and registers nothing in the
    /// shared registry, so a later change is never delivered for this call the way it would be
    /// for an open `Observation`.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::{Arc, Mutex};
    /// use fava_event_model::EventRecord;
    /// use fava_event_store::{CacheWrite, EventCache, EventStore};
    /// use fava_event_store_sqlite::SqliteStoreBackend;
    /// use fava_events::FavaEvents;
    /// use fava_observations::FavaObservations;
    /// use fava_publications::{FavaPublications, PublicationRecord, PublicationStore, StoreFailure};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    /// # #[derive(Default)]
    /// # struct MemoryStore(Mutex<Vec<PublicationRecord>>);
    /// # impl PublicationStore for MemoryStore {
    /// #     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
    /// #         Ok(self.0.lock().unwrap().clone())
    /// #     }
    /// #     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
    /// #         self.0.lock().unwrap().push(publication.clone());
    /// #         Ok(())
    /// #     }
    /// # }
    ///
    /// let keys = Keys::generate();
    /// let event = EventBuilder::new(Kind::TextNote, "gm")
    ///     .custom_created_at(Timestamp::from_secs(1))
    ///     .finalize(&keys)
    ///     .unwrap();
    /// let record = EventRecord::new(Arc::new(event.into()), Default::default());
    ///
    /// let cache = Arc::new(EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()));
    /// cache.write(CacheWrite {
    ///     records: vec![record.clone()],
    ///     ..Default::default()
    /// });
    /// let events = FavaEvents::new(FavaPublications::open(MemoryStore::default()).unwrap(), cache);
    /// let views = FavaObservations::new(events);
    /// assert_eq!(
    ///     views.query(&[Filter::new().kind(Kind::TextNote)], None)[0].id,
    ///     record.id()
    /// );
    /// ```
    pub fn query(
        &self,
        filters: &[Filter],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<Arc<Event>> {
        let candidates = read(&self.events, filters);
        select_records(
            candidates.records,
            filters,
            admitted_relays,
            &candidates.replaced,
            &candidates.removed,
        )
        .into_iter()
        .map(|record| Arc::clone(record.event()))
        .collect()
    }

    #[cfg(test)]
    fn update(&self, change: EventChange) {
        deliver(&self.inner, change);
    }
}

fn deliver(inner: &Mutex<Registry>, change: EventChange) {
    let prepared = change
        .event
        .as_ref()
        .map(|record| PreparedEvent::new(record.event()));
    let views = {
        let registry = inner.lock().expect("observations lock poisoned");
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

/// One `observe`d view: its currently selected events, its current filters, and the means to
/// end it. Not `Clone` — one `Observation` is the one strong owner of its view; the shared
/// registry only references it weakly.
pub struct Observation {
    inner: Arc<View>,
}

impl Observation {
    /// The events this observation currently selects, kept live: it updates on every later
    /// change this view is affected by, and, for a `FilterInput::Live` request, on every filter
    /// change too.
    ///
    /// See [`FavaObservations::observe`]'s example, which reads this after two arrivals reach
    /// `FavaEvents::accept`.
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
    /// use std::sync::{Arc, Mutex};
    /// use fava_event_model::EventRecord;
    /// use fava_event_store::{CacheWrite, EventCache, EventStore};
    /// use fava_event_store_sqlite::SqliteStoreBackend;
    /// use fava_events::FavaEvents;
    /// use fava_live::Value;
    /// use fava_observations::{FilterInput, FavaObservations};
    /// use fava_publications::{FavaPublications, PublicationRecord, PublicationStore, StoreFailure};
    /// use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    /// # #[derive(Default)]
    /// # struct MemoryStore(Mutex<Vec<PublicationRecord>>);
    /// # impl PublicationStore for MemoryStore {
    /// #     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
    /// #         Ok(self.0.lock().unwrap().clone())
    /// #     }
    /// #     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
    /// #         self.0.lock().unwrap().push(publication.clone());
    /// #         Ok(())
    /// #     }
    /// # }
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
    /// let cache = Arc::new(EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()));
    /// cache.write(CacheWrite {
    ///     records: vec![note.clone(), profile.clone()],
    ///     ..Default::default()
    /// });
    /// let events = FavaEvents::new(FavaPublications::open(MemoryStore::default()).unwrap(), cache);
    /// let views = FavaObservations::new(events);
    /// let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
    /// let view = views.observe(FilterInput::live(filters.live()), None);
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
    source: FavaEvents,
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
        let next = selection.backfilled(
            prepared_filters,
            read(&self.source, filters),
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

fn read(events: &FavaEvents, filters: &[Filter]) -> CacheRead {
    events.query(&without_limits(filters))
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
mod support;
#[cfg(test)]
mod tests;
