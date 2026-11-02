//! Incremental filtered event delivery.
#![doc = include_str!("../README.md")]

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::EventChange;
use fava_events::FavaEvents;
use fava_live::{Changes, Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, PreparedEvent, RelayUrl};

mod items;
mod routing;
mod selection;
pub use items::Items;
use routing::Routing;
use selection::{Generation, Selection};

/// Everything one store step changed in an observation's selected events: an arriving event
/// with what it replaces or deletes, a refilter, or the backfill. Never empty when delivered;
/// the two lists share no ID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservationChange {
    /// Newly selected events and same-ID signature upgrades.
    pub added_or_updated: Items<Arc<Event>>,
    /// IDs no longer selected after replacement, deletion, expiry or refiltering.
    pub removed: Items<EventId>,
}
impl ObservationChange {
    pub fn is_empty(&self) -> bool {
        self.added_or_updated.is_empty() && self.removed.is_empty()
    }
    fn touched(&self) -> impl Iterator<Item = EventId> + '_ {
        self.added_or_updated
            .iter()
            .map(|event| event.id)
            .chain(self.removed.iter().copied())
    }
}
/// Receives changes for one observation, starting with its backfill.
pub type ObservationChangeCallback = Arc<dyn Fn(ObservationChange) + Send + Sync>;

/// Fixed filters or filters followed from a live value.
#[derive(Clone)]
pub enum FilterInput {
    Fixed(Arc<[FilterSnapshot]>),
    Live(Live<Vec<FilterSnapshot>>),
}
impl FilterInput {
    pub fn live(filters: Live<Vec<FilterSnapshot>>) -> Self {
        Self::Live(filters)
    }
    fn filters(&self) -> Vec<FilterSnapshot> {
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
impl From<FilterSnapshot> for FilterInput {
    fn from(filter: FilterSnapshot) -> Self {
        Self::Fixed(Arc::from([filter]))
    }
}
impl From<Vec<FilterSnapshot>> for FilterInput {
    fn from(filters: Vec<FilterSnapshot>) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}
impl<const N: usize> From<[FilterSnapshot; N]> for FilterInput {
    fn from(filters: [FilterSnapshot; N]) -> Self {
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
    /// Registers a callback before backfilling from the cache, which applies each filter's
    /// limit. Backfill delivery completes before this returns. Later matching events join
    /// beyond the backfill limits.
    /// Relay admission is fixed for the observation's lifetime; `None` admits every relay.
    /// With `backfill` false nothing stored is read, at start or on a filter change: the
    /// observation starts empty, keeps held events that still match, and receives every matching
    /// event that arrives afterwards, repeats included.
    pub fn observe(
        &self,
        filter_input: impl Into<FilterInput>,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
        backfill: bool,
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
            backfill,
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
    /// Reads stored events once, newest first, as the cache answers: it applies each filter's
    /// limit (500 when a filter has none), relay admission and version selection, so the answer
    /// can hold fewer events than a limit.
    pub fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<Arc<Event>> {
        self.events
            .query(filters, admitted_relays)
            .into_iter()
            .map(|record| record.event)
            .collect()
    }
}

fn deliver(inner: &Mutex<Registry>, change: EventChange) {
    let prepared = OnceCell::new();
    let views = {
        let mut registry = inner.lock().expect("observations lock poisoned");
        let mut affected = BTreeMap::<usize, Vec<usize>>::new();
        for id in change.replaces.iter().chain(&change.deletes) {
            registry.routing.forget(*id);
        }
        if let Some(record) = &change.event {
            let contexts = registry.routing.pending(record.event.id, &record.relays);
            if !contexts.is_empty() {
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
        for id in change.replaces.iter().chain(&change.deletes) {
            add_holders(registry.holders.get(id));
        }
        if let Some(record) = &change.event {
            add_holders(registry.holders.get(&record.event.id));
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
        view.apply(&change, &slots, generation, &prepared);
    }
}

/// Owns one observation's registrations and delivery lifetime.
pub struct Observation {
    inner: Arc<View>,
}
impl Observation {
    /// The filters currently committed for this observation.
    pub fn filters(&self) -> Live<Vec<FilterSnapshot>> {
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
    filters: Value<Vec<FilterSnapshot>>,
    source: FavaEvents,
    admitted_relays: Option<BTreeSet<RelayUrl>>,
    backfill: bool,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
}
impl View {
    fn refilter(&self, filters: &[FilterSnapshot]) {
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
            let generation = selection.next_generation();
            // Arrivals can route while the source read is in flight, then wait for this commit.
            self.registry
                .lock()
                .expect("observations lock poisoned")
                .routing
                .insert(
                    self.id,
                    generation,
                    &prepared_filters,
                    self.admitted_relays.as_ref(),
                );
            let mut backfill = Vec::new();
            if self.backfill {
                backfill = self.source.query(filters, self.admitted_relays.as_ref());
                // Held events the limited read missed come back by ID, so they stay held.
                let missed = selection.missed(&backfill);
                if !missed.is_empty() {
                    backfill.extend(
                        self.source
                            .query(&[FilterSnapshot::new().ids(missed)], None),
                    );
                }
            }
            let (next, events) =
                selection.backfilled(generation, prepared_filters, backfill, |id| {
                    self.source.event(id)
                });
            let delta = selection.difference(&next, &events);
            let touched = selection
                .memberships()
                .chain(next.memberships())
                .collect::<BTreeSet<_>>();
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
        generation: Generation,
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
            registry.memberships(self.id, &selection, delta.touched());
            delta
        };
        self.emit(delta);
    }
    fn emit(&self, change: ObservationChange) {
        if !change.is_empty() && !self.closed.load(Ordering::Acquire) {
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
        for id in selection.memberships() {
            unregister(&mut registry.holders, &id, self.id);
        }
    }
}
impl Registry {
    fn memberships(
        &mut self,
        view: usize,
        selection: &Selection,
        touched: impl IntoIterator<Item = EventId>,
    ) {
        for id in touched {
            if selection.contains(&id) {
                self.holders.entry(id).or_default().insert(view);
            } else {
                unregister(&mut self.holders, &id, view);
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
#[cfg(test)]
mod tests;
