//! Incremental filtered event delivery.
#![doc = include_str!("../README.md")]

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::{DeletionTarget, Event, EventChange, PreparedEvent};
use fava_events::{FavaEvents, QueryResult};
use fava_live::{Changes, Live, Value};
use nostr::prelude::{Coordinate, EventId, Filter, RelayUrl};

mod routing;
mod selection;
use routing::Routing;
use selection::{Delta, Selection};

/// One change to an observation's selected events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservationChange {
    /// A newly selected event or a same-ID signature upgrade.
    AddedOrUpdated(Arc<Event>),
    /// An event no longer selected after replacement, deletion, expiry or refiltering.
    Removed(EventId),
}
/// Receives changes for one observation, starting with its backfill.
pub type ObservationChangeCallback = Arc<dyn Fn(ObservationChange) + Send + Sync>;

/// Fixed filters or filters followed from a live value.
#[derive(Clone)]
pub enum FilterInput {
    Fixed(Arc<[Filter]>),
    Live(Live<Vec<Filter>>),
}
impl FilterInput {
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
impl From<Filter> for FilterInput {
    fn from(filter: Filter) -> Self {
        Self::Fixed(Arc::from([filter]))
    }
}
impl From<Vec<Filter>> for FilterInput {
    fn from(filters: Vec<Filter>) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}
impl<const N: usize> From<[Filter; N]> for FilterInput {
    fn from(filters: [Filter; N]) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}

/// Shared observation registry and its retained query source.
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
    /// Installs the resolved-change callback on `events`. Create one registry per source;
    /// cloning this handle shares its registry. A second installation panics.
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
    /// Registers a callback before selecting a limited stored backfill. Backfill delivery
    /// completes before this returns. Later matching events join beyond the backfill limits.
    /// Relay admission is fixed for the observation's lifetime; `None` admits every relay.
    pub fn observe(
        &self,
        filter_input: impl Into<FilterInput>,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
        on_change: ObservationChangeCallback,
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
            delivery: Mutex::new(()),
            on_change,
            filters: Value::new(filters.clone()),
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
    /// Selects stored events once, independently applying each filter's limit and ordering
    /// results by descending `created_at`, then ascending event ID.
    pub fn query(
        &self,
        filters: &[Filter],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<Arc<Event>> {
        Selection::default()
            .backfilled(
                filters.iter().cloned().map(Arc::new).collect(),
                read(&self.events, filters),
                admitted_relays,
            )
            .into_events()
    }
    #[cfg(test)]
    fn update(&self, change: EventChange) {
        deliver(&self.inner, change);
    }
}

fn deliver(inner: &Mutex<Registry>, change: EventChange) {
    let prepared = OnceCell::new();
    let views = {
        let mut registry = inner.lock().expect("observations lock poisoned");
        let mut affected = BTreeMap::<usize, Vec<usize>>::new();
        if let Some(record) = &change.event {
            let contexts = registry.routing.pending(record.event.id, &record.relays);
            if !contexts.is_empty() {
                #[cfg(test)]
                burst::work(|work| work.preparations += 1);
                let event = prepared.get_or_init(|| PreparedEvent::new(&record.event));
                affected = registry.routing.matching(
                    &record.event,
                    event,
                    &contexts,
                    registry.holders.get(&record.event.id),
                );
                // Completion precedes user callbacks. A callback changing registrations clears it.
                registry.routing.complete(record.event.id, &contexts);
            }
        }
        let mut add_holders = |holders: Option<&BTreeSet<usize>>| {
            if let Some(holders) = holders {
                for view in holders {
                    affected.entry(*view).or_default();
                }
            }
        };
        for id in change.replaced.iter().chain(&change.removed) {
            add_holders(registry.holders.get(id));
        }
        if let Some(record) = &change.event {
            add_holders(registry.holders.get(&record.event.id));
            if let Some(coordinate) = record.event.coordinate() {
                add_holders(registry.coordinates.get(&coordinate));
            }
        }
        for deletion in &change.deletions {
            add_holders(match deletion {
                DeletionTarget::Id { id, .. } => registry.holders.get(id),
                DeletionTarget::Coordinate { coordinate, .. } => {
                    registry.coordinates.get(coordinate)
                }
            });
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
        view.apply(&change, &slots, generation, &prepared);
    }
}

/// Owns one observation's registrations and delivery lifetime.
pub struct Observation {
    inner: Arc<View>,
}
impl Observation {
    /// The filters currently committed for this observation.
    pub fn filters(&self) -> Live<Vec<Filter>> {
        self.inner.filters.live()
    }
    /// Stops delivery and live refiltering, closes `filters()`, and removes registrations.
    /// Dropping the observation performs the same operation.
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
    delivery: Mutex<()>,
    on_change: ObservationChangeCallback,
    filters: Value<Vec<Filter>>,
    source: FavaEvents,
    admitted_relays: Option<BTreeSet<RelayUrl>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
}
impl View {
    fn refilter(&self, filters: &[Filter]) {
        let _delivery = self
            .delivery
            .lock()
            .expect("observation delivery lock poisoned");
        let delta = {
            let mut selection = self
                .selection
                .lock()
                .expect("observation transition lock poisoned");
            if self.closed.load(Ordering::Acquire) {
                return;
            }
            let prepared_filters: Vec<_> = filters.iter().cloned().map(Arc::new).collect();
            // Arrivals can route while the source read is in flight, then wait for this commit.
            self.registry
                .lock()
                .expect("observations lock poisoned")
                .routing
                .insert(
                    self.id,
                    selection.generation() + 1,
                    &prepared_filters,
                    self.admitted_relays.as_ref(),
                );
            let next = selection.backfilled(
                prepared_filters,
                read(&self.source, filters),
                self.admitted_relays.as_ref(),
            );
            let delta = selection.difference(&next);
            let touched = selection
                .memberships()
                .chain(next.memberships())
                .collect::<BTreeMap<_, _>>();
            *selection = next;
            self.registry
                .lock()
                .expect("observations lock poisoned")
                .memberships(self.id, &selection, touched);
            delta
        };
        if self.filters.live().snapshot().as_slice() != filters {
            let _ = self.filters.set(filters.to_vec());
        }
        self.emit(delta);
    }
    fn apply<'a>(
        &self,
        change: &'a EventChange,
        slots: &[usize],
        generation: usize,
        prepared: &OnceCell<PreparedEvent<'a>>,
    ) {
        let _delivery = self
            .delivery
            .lock()
            .expect("observation delivery lock poisoned");
        let delta = {
            let mut selection = self
                .selection
                .lock()
                .expect("observation transition lock poisoned");
            if self.closed.load(Ordering::Acquire) {
                return;
            }
            let rematched;
            let slots = if generation != selection.generation()
                && change.event.as_ref().is_some_and(|record| {
                    !selection.contains(&record.event.id)
                        && selection::admits(record, self.admitted_relays.as_ref())
                }) {
                let event = &change.event.as_ref().unwrap().event;
                let event = prepared.get_or_init(|| PreparedEvent::new(event));
                rematched = selection.matching(event);
                rematched.as_slice()
            } else {
                slots
            };
            let delta = selection.apply(change, slots, self.admitted_relays.as_ref());
            let mut registry = self.registry.lock().expect("observations lock poisoned");
            registry.memberships(
                self.id,
                &selection,
                delta
                    .effects()
                    .filter_map(|effect| effect.membership.clone()),
            );
            delta
        };
        self.emit(delta);
    }
    fn emit(&self, delta: Delta) {
        for change in delta.into_changes() {
            if self.closed.load(Ordering::Acquire) {
                break;
            }
            (self.on_change)(change);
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
        self.filters.close();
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
impl Registry {
    fn memberships(
        &mut self,
        view: usize,
        selection: &Selection,
        touched: impl IntoIterator<Item = (EventId, Option<Coordinate>)>,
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
fn read(events: &FavaEvents, filters: &[Filter]) -> QueryResult {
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
mod ingestion;
#[cfg(test)]
mod support;
#[cfg(test)]
mod tests;
