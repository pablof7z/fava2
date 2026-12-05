//! Incremental filtered event delivery.
#![doc = include_str!("../README.md")]

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::EventChange;
pub use fava_events::CacheError;
use fava_events::FavaEvents;
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, PreparedEvent, RelayUrl};

mod items;
mod mapped;
mod routing;
mod selection;
pub use items::Items;
pub use mapped::{By, Mapped, Seen, Witnesses, mapped, seen_from_witnesses};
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
        filters: Live<Vec<FilterSnapshot>>,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
        backfill: bool,
        on_change: ObservationChangeCallback,
    ) -> Observation {
        let input = filters;
        // Nothing to watch when the input can never change.
        let mut changes = (!input.is_closed()).then(|| input.changes());
        let filters = (*input.snapshot()).clone();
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
            delivered: Value::new(None),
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
                    view.refilter(&input.snapshot());
                }
            });
            *view.task.lock().expect("observation task lock poisoned") = Some(task);
        }
        Observation { inner: view }
    }
    /// How many observations are open: those `observe` returned that are neither closed nor
    /// dropped. A plain read taken when called.
    pub fn open(&self) -> usize {
        self.inner
            .lock()
            .expect("observations lock poisoned")
            .views
            .len()
    }
    /// Reads stored events once for what `filters` hold now, newest first, as the cache answers:
    /// it applies each filter's limit (500 when a filter has none), relay admission and version
    /// selection, so the answer can hold fewer events than a limit.
    pub fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<Arc<Event>>, CacheError> {
        Ok(self
            .events
            .query(filters, admitted_relays)?
            .into_iter()
            .map(|record| record.event)
            .collect())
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
            if change.intended_relays_changed {
                registry.routing.forget(record.id());
            }
            let relays = record
                .relays
                .union(&change.intended_relays)
                .cloned()
                .collect();
            let contexts = registry.routing.pending(record.event.id, &relays);
            if !contexts.is_empty() {
                let event = prepared.get_or_init(|| PreparedEvent::new(&record.event));
                affected = registry.routing.matching(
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
    /// The filters whose changes this observation has delivered: `Some(filters)` once a refilter
    /// to `filters` has delivered its change, `None` while one is delivering. A reader that reads
    /// this together with the mapped set it feeds sees a set that reflects exactly those filters.
    pub fn delivered(&self) -> Live<Option<Vec<FilterSnapshot>>> {
        self.inner.delivered.live()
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
    delivered: Value<Option<Vec<FilterSnapshot>>>,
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
        // Equal filters already delivered change nothing: no cache read, no wake.
        if self.filters.snapshot().as_slice() == filters
            && self.delivered.snapshot().as_deref() == Some(filters)
        {
            return;
        }
        let delta = {
            let mut selection = self
                .selection
                .lock()
                .expect("observation transition lock poisoned");
            if self.closed.load(Ordering::Acquire) {
                return;
            }
            // After the closed check, so a view closed mid-refilter keeps its last `Some`.
            let _ = self.delivered.set(None);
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
                if let Ok(records) = self.source.query(filters, self.admitted_relays.as_ref()) {
                    backfill = records;
                }
                // Held events the limited read missed come back by ID, so they stay held.
                let missed = selection.missed(&backfill);
                if !missed.is_empty()
                    && let Ok(extra) = self
                        .source
                        .query(&[FilterSnapshot::new().ids(missed)], None)
                {
                    backfill.extend(extra);
                }
            }
            let (next, events) = selection.backfilled(
                generation,
                prepared_filters,
                backfill,
                self.admitted_relays.as_ref(),
                |id| self.source.event(id),
            );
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
        let _ = self.delivered.set(Some(filters.to_vec()));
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
                        && selection::admits(
                            record,
                            &change.intended_relays,
                            self.admitted_relays.as_ref(),
                        )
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
        // A refilter that was mid-delivery cannot write its `Some` once closed, so write it here.
        let _ = self.delivered.set(Some(self.filters.snapshot().to_vec()));
        self.delivered.close();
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
