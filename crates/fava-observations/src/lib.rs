//! Incremental filtered event delivery.
#![doc = include_str!("../README.md")]

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::EventChange;
pub use fava_events::CacheError;
use fava_events::FavaEvents;
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, PreparedEvent, RelayUrl};
use tokio::sync::Notify;

mod items;
mod mapped;
mod routing;
mod selection;
pub use items::Items;
pub use mapped::{By, Mapped, Seen, Witnesses, mapped, seen_from_witnesses};
use routing::Routing;
use selection::{Generation, Selection};

/// Maximum number of distinct pending event changes buffered in memory per view while its
/// consumer is backpressured before dropping pending changes and surfacing
/// [`ObservationState::Incomplete`].
pub const MAX_PENDING_CHANGES: usize = 512;

/// Maximum number of pending event mutations drained in one slice per consumer wakeup.
const DRAIN_SLICE_LIMIT: usize = 16;

/// Maximum number of held event IDs removed from the shared holder index per teardown slice.
const TEARDOWN_HOLDER_SLICE: usize = 64;

/// Result of attempting to admit an [`ObservationChange`] into a consumer.
#[derive(Clone, Debug)]
pub enum ObservationAdmission {
    /// The consumer accepted the change.
    Accepted,
    /// The consumer cannot accept more changes right now; retry when the notifier fires.
    Backpressured(Arc<Notify>),
    /// The consumer has closed and will accept no further changes.
    Closed,
}

/// Whether an observation's stream is complete or has dropped changes under backpressure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ObservationState {
    /// No changes have been dropped; delivery reflects the full selection.
    #[default]
    Complete,
    /// Bounded in-memory backpressure overflowed and dropped pending changes;
    /// the consumer must resync.
    Incomplete {
        /// Why the observation became incomplete.
        reason: IncompleteReason,
    },
}

/// Why an observation transitioned to [`ObservationState::Incomplete`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncompleteReason {
    /// The consumer stayed backpressured until the view's bounded in-memory pending buffer filled.
    BackpressureOverflow,
}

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
/// Receives changes for one observation, starting with its backfill, and reports admission.
pub type ObservationChangeCallback =
    Arc<dyn Fn(ObservationChange) -> ObservationAdmission + Send + Sync>;

/// Shared observation registry and its retained query source.
#[derive(Clone)]
pub struct FavaObservations {
    inner: Arc<Mutex<Registry>>,
    open_views: Arc<AtomicUsize>,
    teardown: Arc<TeardownQueue>,
    events: FavaEvents,
}
#[derive(Default)]
struct Registry {
    next: usize,
    views: BTreeMap<usize, Weak<View>>,
    holders: BTreeMap<EventId, BTreeSet<usize>>,
    routing: Routing,
}

struct TeardownQueue {
    tx: Mutex<Option<std::sync::mpsc::Sender<Arc<View>>>>,
}

impl TeardownQueue {
    fn new() -> Self {
        Self {
            tx: Mutex::new(None),
        }
    }

    fn enqueue(&self, view: Arc<View>) {
        let mut guard = self.tx.lock().expect("teardown queue lock poisoned");
        if let Some(tx) = guard.as_ref()
            && tx.send(Arc::clone(&view)).is_ok()
        {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<Arc<View>>();
        let _ = tx.send(view);
        *guard = Some(tx);
        drop(guard);
        let _ = std::thread::Builder::new()
            .name("fava-observations-teardown".into())
            .spawn(move || {
                while let Ok(view) = rx.recv() {
                    teardown_view(view);
                }
            });
    }
}

fn teardown_view(view: Arc<View>) {
    {
        let Ok(mut registry) = view.registry.lock() else {
            return;
        };
        registry.views.remove(&view.id);
        registry.routing.remove(view.id);
    }
    let held = {
        let Ok(mut selection) = view.selection.lock() else {
            return;
        };
        selection.take_memberships()
    };
    for chunk in held.chunks(TEARDOWN_HOLDER_SLICE) {
        let Ok(mut registry) = view.registry.lock() else {
            return;
        };
        for id in chunk {
            unregister(&mut registry.holders, id, view.id);
        }
    }
    if let Ok(mut bp) = view.backpressure.lock() {
        bp.pending.clear();
        bp.wait_notify = None;
    }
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
        Self {
            inner,
            open_views: Arc::new(AtomicUsize::new(0)),
            teardown: Arc::new(TeardownQueue::new()),
            events,
        }
    }
    /// Registers a callback before backfilling from the cache, which applies each filter's
    /// limit. Backfill delivery completes before this returns unless the consumer signals
    /// backpressure. Later matching events join beyond the backfill limits.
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
        self.observe_with_capacity(
            filters,
            admitted_relays,
            backfill,
            MAX_PENDING_CHANGES,
            on_change,
        )
    }

    pub(crate) fn observe_with_capacity(
        &self,
        filters: Live<Vec<FilterSnapshot>>,
        admitted_relays: Option<BTreeSet<RelayUrl>>,
        backfill: bool,
        pending_capacity: usize,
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
            open_views: Arc::clone(&self.open_views),
            teardown: Arc::clone(&self.teardown),
            selection: Mutex::new(Selection::default()),
            delivery: Mutex::new(()),
            backpressure: Mutex::new(BackpressureState::new(pending_capacity)),
            cancel: Arc::new(Notify::new()),
            runtime: tokio::runtime::Handle::try_current().ok(),
            on_change,
            filters: Value::new(filters.clone()),
            delivered: Value::new(None),
            state: Value::new(ObservationState::Complete),
            source: self.events.clone(),
            admitted_relays,
            backfill,
            task: Mutex::new(None),
            closed: AtomicBool::new(false),
        });
        self.open_views.fetch_add(1, Ordering::AcqRel);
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
        self.open_views.load(Ordering::Acquire)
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
                let tag_mask = registry.routing.tag_mask(&contexts);
                let event =
                    prepared.get_or_init(|| PreparedEvent::new_for_mask(&record.event, tag_mask));
                affected = registry.routing.matching(
                    event,
                    &contexts,
                    registry.holders.get(&record.event.id),
                );
                // Completion precedes user callbacks. Later inserts bump only their context epoch.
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
                let view = registry.views.get(&id)?.upgrade()?;
                if view.closed.load(Ordering::Acquire) {
                    return None;
                }
                Some((view, slots, registry.routing.generation(id)))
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
    /// Whether this observation's delivery stream is complete or dropped changes under
    /// backpressure.
    pub fn state(&self) -> Live<ObservationState> {
        self.inner.state.live()
    }
    /// Stops delivery and live refiltering in O(1), closes `filters()`, and drains registration
    /// cleanup asynchronously. Dropping the observation performs the same operation.
    pub fn close(&self) {
        self.inner.close();
    }
}
impl Drop for Observation {
    fn drop(&mut self) {
        self.inner.close();
    }
}

enum PendingEntry {
    AddedOrUpdated(Arc<Event>),
    Removed(EventId),
}

impl PendingEntry {
    fn id(&self) -> EventId {
        match self {
            Self::AddedOrUpdated(event) => event.id,
            Self::Removed(id) => *id,
        }
    }
}

struct PendingBuffer {
    next_seq: u64,
    entries: BTreeMap<u64, PendingEntry>,
    by_id: BTreeMap<EventId, u64>,
    capacity: usize,
}

impl PendingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            next_seq: 0,
            entries: BTreeMap::new(),
            by_id: BTreeMap::new(),
            capacity,
        }
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.by_id.clear();
    }

    fn push_change(&mut self, change: ObservationChange) -> Result<(), ()> {
        let mut new_ids = 0usize;
        for id in &change.removed {
            if !self.by_id.contains_key(id) {
                new_ids += 1;
            }
        }
        for event in &change.added_or_updated {
            if !self.by_id.contains_key(&event.id) {
                new_ids += 1;
            }
        }
        if self.entries.len() + new_ids > self.capacity {
            self.clear();
            return Err(());
        }
        for id in change.removed {
            self.upsert(id, PendingEntry::Removed(id));
        }
        for event in change.added_or_updated {
            let id = event.id;
            self.upsert(id, PendingEntry::AddedOrUpdated(event));
        }
        Ok(())
    }

    fn upsert(&mut self, id: EventId, entry: PendingEntry) {
        if let Some(&seq) = self.by_id.get(&id) {
            self.entries.insert(seq, entry);
        } else {
            let seq = self.next_seq;
            self.next_seq += 1;
            self.entries.insert(seq, entry);
            self.by_id.insert(id, seq);
        }
    }

    fn take_slice(&mut self, max_entries: usize) -> Vec<(u64, PendingEntry)> {
        let mut taken = Vec::with_capacity(max_entries.min(self.entries.len()));
        for _ in 0..max_entries {
            let Some((seq, entry)) = self.entries.pop_first() else {
                break;
            };
            self.by_id.remove(&entry.id());
            taken.push((seq, entry));
        }
        taken
    }

    fn restore_front(&mut self, entries: Vec<(u64, PendingEntry)>) -> Result<(), ()> {
        let mut needed = 0usize;
        for (_, entry) in &entries {
            if !self.by_id.contains_key(&entry.id()) {
                needed += 1;
            }
        }
        if self.entries.len() + needed > self.capacity {
            self.clear();
            return Err(());
        }
        for (seq, entry) in entries {
            let id = entry.id();
            if self.by_id.contains_key(&id) {
                // A newer mutation for this ID arrived while `on_change` ran.
                continue;
            }
            self.entries.insert(seq, entry);
            self.by_id.insert(id, seq);
        }
        Ok(())
    }
}

fn slice_to_change(slice: &[(u64, PendingEntry)]) -> ObservationChange {
    let mut change = ObservationChange::default();
    for (_, entry) in slice {
        match entry {
            PendingEntry::AddedOrUpdated(event) => change.added_or_updated.push(Arc::clone(event)),
            PendingEntry::Removed(id) => change.removed.push(*id),
        }
    }
    change
}

struct BackpressureState {
    pending: PendingBuffer,
    drain_active: bool,
    wait_notify: Option<Arc<Notify>>,
}

impl BackpressureState {
    fn new(capacity: usize) -> Self {
        Self {
            pending: PendingBuffer::new(capacity),
            drain_active: false,
            wait_notify: None,
        }
    }
}

struct View {
    id: usize,
    registry: Arc<Mutex<Registry>>,
    open_views: Arc<AtomicUsize>,
    teardown: Arc<TeardownQueue>,
    selection: Mutex<Selection>,
    delivery: Mutex<()>,
    backpressure: Mutex<BackpressureState>,
    cancel: Arc<Notify>,
    runtime: Option<tokio::runtime::Handle>,
    on_change: ObservationChangeCallback,
    filters: Value<Vec<FilterSnapshot>>,
    delivered: Value<Option<Vec<FilterSnapshot>>>,
    state: Value<ObservationState>,
    source: FavaEvents,
    admitted_relays: Option<BTreeSet<RelayUrl>>,
    backfill: bool,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
}
impl View {
    fn refilter(self: &Arc<Self>, filters: &[FilterSnapshot]) {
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
            if self.closed.load(Ordering::Acquire) {
                return;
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
        self: &Arc<Self>,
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
                        && record.admitted_by(self.admitted_relays.as_ref(), || {
                            Some(&change.intended_relays)
                        })
                }) {
                let event = &change.event.as_ref().unwrap().event;
                let needed_mask = selection.tag_mask();
                let local_prepared;
                let prepared_ref = match prepared.get() {
                    Some(existing) if existing.mask().contains_all(needed_mask) => existing,
                    _ => {
                        local_prepared = PreparedEvent::new_for_mask(event, needed_mask);
                        &local_prepared
                    }
                };
                rematched = selection.matching(prepared_ref);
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
    fn emit(self: &Arc<Self>, change: ObservationChange) {
        if change.is_empty() || self.closed.load(Ordering::Acquire) {
            return;
        }
        let parked = {
            let mut bp = self
                .backpressure
                .lock()
                .expect("backpressure lock poisoned");
            if !bp.pending.is_empty() || bp.drain_active {
                let overflowed = bp.pending.push_change(change).is_err();
                drop(bp);
                if overflowed {
                    self.mark_incomplete(IncompleteReason::BackpressureOverflow);
                }
                return;
            }
            change
        };
        match (self.on_change)(parked.clone()) {
            ObservationAdmission::Accepted => {}
            ObservationAdmission::Closed => {
                self.close();
            }
            ObservationAdmission::Backpressured(notify) => {
                let (overflowed, should_spawn) = {
                    let mut bp = self
                        .backpressure
                        .lock()
                        .expect("backpressure lock poisoned");
                    if self.closed.load(Ordering::Acquire) {
                        return;
                    }
                    let overflowed = bp.pending.push_change(parked).is_err();
                    if overflowed {
                        bp.wait_notify = None;
                        (true, false)
                    } else {
                        bp.wait_notify = Some(notify);
                        let should_spawn = !bp.drain_active && self.runtime.is_some();
                        if should_spawn {
                            bp.drain_active = true;
                        }
                        (false, should_spawn)
                    }
                };
                if overflowed {
                    self.mark_incomplete(IncompleteReason::BackpressureOverflow);
                } else if should_spawn && let Some(handle) = &self.runtime {
                    handle.spawn(drain_pending(Arc::clone(self)));
                }
            }
        }
    }
    fn mark_incomplete(&self, reason: IncompleteReason) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let next = ObservationState::Incomplete { reason };
        if *self.state.snapshot() != next {
            let _ = self.state.set(next);
        }
    }
    fn close(self: &Arc<Self>) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.open_views.fetch_sub(1, Ordering::AcqRel);
        self.cancel.notify_waiters();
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
        self.state.close();
        self.teardown.enqueue(Arc::clone(self));
    }
}

async fn drain_pending(view: Arc<View>) {
    loop {
        let notify = {
            let mut bp = view
                .backpressure
                .lock()
                .expect("backpressure lock poisoned");
            if view.closed.load(Ordering::Acquire) || bp.pending.is_empty() {
                bp.pending.clear();
                bp.wait_notify = None;
                bp.drain_active = false;
                return;
            }
            bp.wait_notify.take()
        };
        if let Some(notify) = notify {
            let cancelled = view.cancel.notified();
            tokio::pin!(cancelled);
            cancelled.as_mut().enable();
            if view.closed.load(Ordering::Acquire) {
                let mut bp = view
                    .backpressure
                    .lock()
                    .expect("backpressure lock poisoned");
                bp.pending.clear();
                bp.wait_notify = None;
                bp.drain_active = false;
                return;
            }
            tokio::select! {
                biased;
                _ = &mut cancelled => {
                    let mut bp = view
                        .backpressure
                        .lock()
                        .expect("backpressure lock poisoned");
                    bp.pending.clear();
                    bp.wait_notify = None;
                    bp.drain_active = false;
                    return;
                }
                _ = notify.notified() => {}
            }
        }
        let _delivery = view
            .delivery
            .lock()
            .expect("observation delivery lock poisoned");
        let popped = {
            let mut bp = view
                .backpressure
                .lock()
                .expect("backpressure lock poisoned");
            if view.closed.load(Ordering::Acquire) {
                bp.pending.clear();
                bp.wait_notify = None;
                bp.drain_active = false;
                return;
            }
            bp.pending.take_slice(DRAIN_SLICE_LIMIT)
        };
        if popped.is_empty() {
            let mut bp = view
                .backpressure
                .lock()
                .expect("backpressure lock poisoned");
            bp.drain_active = false;
            return;
        }
        let change = slice_to_change(&popped);
        let admission = (view.on_change)(change);
        drop(_delivery);
        match admission {
            ObservationAdmission::Accepted => {
                tokio::task::yield_now().await;
            }
            ObservationAdmission::Backpressured(next_notify) => {
                let overflowed = {
                    let mut bp = view
                        .backpressure
                        .lock()
                        .expect("backpressure lock poisoned");
                    if view.closed.load(Ordering::Acquire) {
                        bp.pending.clear();
                        bp.wait_notify = None;
                        bp.drain_active = false;
                        return;
                    }
                    bp.wait_notify = Some(next_notify);
                    bp.pending.restore_front(popped).is_err()
                };
                if overflowed {
                    view.mark_incomplete(IncompleteReason::BackpressureOverflow);
                }
            }
            ObservationAdmission::Closed => {
                view.close();
                return;
            }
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
