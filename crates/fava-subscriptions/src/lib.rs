//! One event level over accepted events and retained publications.
//!
//! Results are computed from the current value of every live filter field, so
//! they never mix old and new inputs. A task per subscription keeps the
//! network in step: it routes the current request, holds a REQ for each routed
//! relay and filter, and reports each relay's EOSE and CLOSED. Relays only
//! bring events into the accepted Events owner.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::{Future, poll_fn};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};

#[cfg(test)]
use fava_event_model::deletes;
use fava_event_model::{Clock, SystemClock};
use fava_event_store::EventStoreError;
use fava_events::Source;
use fava_events::{Change, EventRecord, Events, Watch, WatchOptions};
use fava_live::{Input, Live, Value};
use fava_publications::Publications;
use fava_relay::{ReqPhase, ReqState};
use fava_relay_pools::RelayPool;
use fava_routing::{Route, RouteRequest, Routing};
#[cfg(test)]
use fava_scope::Update;
use fava_scope::{ResolvedScope, Scope, Sources};
use imbl::OrdMap;
use nostr::prelude::{EventId, Filter, RelayUrl, Timestamp};
#[cfg(test)]
use nostr::prelude::{Kind, PublicKey};
use tokio::sync::{Notify, watch};
use tokio_util::task::TaskTracker;

mod held;
mod level;
mod reader;
mod request;
mod results;

pub use request::{LiveFilter, Request};
pub use results::{Item, RelayReply, RelayStatus, Results};

use held::{Held, HeldReq, ReqKey, fold_relays, read_held_states, results_eose};
use level::{
    ClockOwner, LevelClock, LevelIndex, PublicationEvents, PublicationLevel, PublicationOwner,
    filters_without_limits, support_filters,
};
use reader::{ReaderQueue, ReaderSlab, ReaderState, wake_all};
use request::{AppliedRequest, RequestKey};

struct Network {
    routing: Option<Routing>,
    relays: RelayPool,
}

/// Opens subscriptions.
#[derive(Clone)]
pub struct Subscriptions {
    store: Events,
    publications: Arc<dyn PublicationEvents>,
    clock: Arc<dyn LevelClock>,
    cores: Arc<Mutex<Vec<Weak<Core>>>>,
    holders: Arc<Mutex<HashMap<RequestKey, Vec<Weak<Holder>>>>>,
    network: Option<Arc<Network>>,
    tasks: TaskTracker,
    stop: watch::Sender<bool>,
    #[cfg(test)]
    test_metrics: Arc<TestOwnerMetrics>,
}

#[cfg(test)]
#[derive(Default)]
struct TestOwnerMetrics {
    watches_opened: AtomicU64,
    reqs_opened: AtomicU64,
}

impl Subscriptions {
    /// Opens the one event level over the accepted Events and Publications owners.
    pub fn new(events: Events, publications: Publications) -> Self {
        Self::with_clock(events, publications, SystemClock)
    }

    fn with_clock<C: Clock>(events: Events, publications: Publications, clock: C) -> Self {
        Self::with_owners(
            events,
            Arc::new(PublicationOwner(publications)),
            Arc::new(ClockOwner(clock)),
        )
    }

    fn with_owners(
        events: Events,
        publications: Arc<dyn PublicationEvents>,
        clock: Arc<dyn LevelClock>,
    ) -> Self {
        Self {
            store: events,
            publications,
            clock,
            cores: Arc::new(Mutex::new(Vec::new())),
            holders: Arc::new(Mutex::new(HashMap::new())),
            network: None,
            tasks: TaskTracker::new(),
            stop: watch::channel(false).0,
            #[cfg(test)]
            test_metrics: Arc::new(TestOwnerMetrics::default()),
        }
    }

    /// Asks `relays` for what subscriptions want, routed by `routing`.
    pub fn with_relays(mut self, routing: Option<Routing>, relays: RelayPool) -> Self {
        self.network = Some(Arc::new(Network { routing, relays }));
        self
    }

    /// Reads the current one event level without retaining relay work.
    pub fn query(
        &self,
        filters: &[Filter],
        mut scope: ResolvedScope,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        scope.apply(&Scope {
            sources: Sources {
                relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        let subscription = self.open(Request::new(filters.iter().cloned()), scope, false)?;
        let mut records: Vec<_> = subscription
            .core()
            .results()
            .events
            .values()
            .cloned()
            .collect();
        records.sort_unstable_by(|left, right| left.event().cmp(right.event()));
        Ok(records)
    }

    /// Counts distinct current records without applying filter limits.
    pub fn count(&self, filters: &[Filter], scope: ResolvedScope) -> Result<u64, EventStoreError> {
        let filters = filters_without_limits(filters);
        Ok(self.query(&filters, scope)?.len() as u64)
    }

    /// Retains a relay-free observation of the same event level as subscribe.
    pub fn watch(
        &self,
        request: impl Into<Request>,
        mut scope: ResolvedScope,
    ) -> Result<Subscription, EventStoreError> {
        scope.apply(&Scope {
            sources: Sources {
                relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        self.open(request.into(), scope, true)
    }

    pub fn subscribe(
        &self,
        request: impl Into<Request>,
        scope: ResolvedScope,
    ) -> Result<Subscription, EventStoreError> {
        self.open(request.into(), scope, true)
    }

    fn open(
        &self,
        mut request: Request,
        scope: ResolvedScope,
        retained: bool,
    ) -> Result<Subscription, EventStoreError> {
        for live_filter in &mut request.filters {
            live_filter.filter.search = None;
        }
        let key = request.key(&scope);
        {
            let mut holders = self.holders.lock().expect("subscription holders poisoned");
            if let Some(bucket) = holders.get_mut(&key) {
                bucket.retain(|holder| holder.strong_count() != 0);
                if let Some(holder) = bucket
                    .iter()
                    .filter_map(Weak::upgrade)
                    .find(|holder| holder.matches(&request))
                {
                    return Ok(Subscription {
                        holder,
                        reader: None,
                    });
                }
            }
        }
        let applied = request.current();
        #[cfg(test)]
        self.test_metrics
            .watches_opened
            .fetch_add(1, Ordering::Relaxed);
        let mut publication_changes = self.publications.changes();
        let first_publications = self.publications.current();
        let (caller_watch, caller_opening) = self.store.watch_with_options(
            filters_without_limits(&applied.filters),
            WatchOptions {
                include_history: scope.cache(),
            },
        )?;
        let (support_watch, support_opening) = self.store.watch_with_options(
            support_filters(&first_publications.records),
            WatchOptions {
                include_history: true,
            },
        )?;
        let mut publications = first_publications;
        if publication_changes.has_changed().unwrap_or(false) {
            // Register the edge before the first owner read. Only an observed
            // edge can require a second read during opening; later edges stay
            // pending for the Core's first sync.
            publication_changes.borrow_and_update();
            publications = self.publications.current();
            support_watch
                .refilter(support_filters(&publications.records))
                .map_err(|error| EventStoreError::new(std::io::Error::other(error)))?;
        }
        let initial_caller_changes = {
            let changes = caller_watch.live().changes();
            (!changes.is_closed()).then_some(changes)
        };
        let initial_support_changes = {
            let changes = support_watch.live().changes();
            (!changes.is_closed()).then_some(changes)
        };
        let initial_request_changes = Some(Live::derived(request.inputs(), || ()).changes())
            .filter(|changes| !changes.is_closed());
        let relay_view = Value::new(0_u64);
        let watch_changes = Value::new(0_u64);
        let mut inputs = request.inputs();
        inputs.push(Input::from(watch_changes.live()));
        inputs.push(Input::from(relay_view.live()));
        drop(caller_opening);
        drop(support_opening);
        let revisions = request.revisions();
        // No relay network, or this subscription resolves no relay work:
        // `Held::request_number` starts equal to `CoreState::request_number`
        // (below), so results read `eose == true` from the first read and
        // `run_network` is never spawned for it.
        let relay_work_resolved = self.network.is_some() && scope.relays();
        let core = Arc::new(Core {
            publications: Mutex::new(Some(Arc::clone(&self.publications))),
            publication_changes: Mutex::new(publication_changes.clone()),
            clock: Arc::clone(&self.clock),
            request: request.clone(),
            scope,
            inputs,
            relay_view,
            watch_changes,
            state: Mutex::new(CoreState {
                held: Held {
                    request_number: if relay_work_resolved { 0 } else { 1 },
                    route: None,
                    reqs: BTreeMap::new(),
                },
                reported: BTreeMap::new(),
                reported_closed: BTreeSet::new(),
                synced_relays: BTreeMap::new(),
                synced_routing_pending: false,
                revisions,
                applied,
                request_number: 1,
                caller_watch,
                support_watch,
                publications,
                publication_changes: Vec::new(),
                level: None,
                expiration: None,
                shown: OrdMap::new(),
                readers: ReaderSlab::default(),
                initialized: false,
                error: None,
                #[cfg(test)]
                level_metrics: LevelMetrics {
                    request_materializations: 1,
                    ..LevelMetrics::default()
                },
            }),
            released: Notify::new(),
            #[cfg(test)]
            test_owner_metrics: Arc::clone(&self.test_metrics),
        });
        core.sync();
        let holder = Arc::new(Holder {
            core: Arc::clone(&core),
            holders: if retained {
                Arc::downgrade(&self.holders)
            } else {
                Weak::new()
            },
            key: key.clone(),
        });
        let holder = if retained {
            let mut holders = self.holders.lock().expect("subscription holders poisoned");
            let bucket = holders.entry(key).or_default();
            bucket.retain(|holder| holder.strong_count() != 0);
            if let Some(shared) = bucket
                .iter()
                .filter_map(Weak::upgrade)
                .find(|shared| shared.matches(&request))
            {
                shared
            } else {
                bucket.push(Arc::downgrade(&holder));
                Arc::clone(&holder)
            }
        } else {
            holder
        };
        if !Arc::ptr_eq(&holder.core, &core) {
            return Ok(Subscription {
                holder,
                reader: None,
            });
        }
        if retained {
            let mut cores = self.cores.lock().expect("subscriptions poisoned");
            cores.retain(|core| core.strong_count() != 0);
            cores.push(Arc::downgrade(&core));
        }
        if retained && !*self.stop.borrow() {
            self.tasks.spawn(run_watch(
                Arc::clone(&core),
                Arc::downgrade(&holder),
                self.stop.subscribe(),
                initial_caller_changes,
                initial_support_changes,
                publication_changes,
                initial_request_changes,
            ));
        }
        if retained
            && relay_work_resolved
            && let Some(network) = &self.network
            && !*self.stop.borrow()
        {
            self.tasks.spawn(run_network(
                core,
                Arc::downgrade(&holder),
                Arc::clone(network),
                self.stop.subscribe(),
            ));
        }
        Ok(Subscription {
            holder,
            reader: None,
        })
    }

    /// Stops every subscription's network work. Awaiting the future proves
    /// their tasks have finished.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.stop.send_replace(true);
        let cores = std::mem::take(&mut *self.cores.lock().expect("subscriptions poisoned"));
        for core in cores.iter().filter_map(Weak::upgrade) {
            // Results stay readable; neither durable owner remains held.
            {
                let state = core.lock();
                state.caller_watch.close();
                state.support_watch.close();
            }
            let publications = core
                .publications
                .lock()
                .expect("subscription publications poisoned")
                .take();
            drop(publications);
        }
        self.tasks.close();
        let tasks = self.tasks.clone();
        async move { tasks.wait().await }
    }

    #[cfg(test)]
    fn holder_count(&self) -> usize {
        self.holders
            .lock()
            .expect("subscription holders poisoned")
            .values()
            .map(Vec::len)
            .sum()
    }
}

struct CoreState {
    held: Held,
    /// The relay view last handed to readers, for `Core::sync`'s diff.
    reported: BTreeMap<RelayUrl, RelayReply>,
    /// `ReqKey`s already reported `Closed`, pruned to the currently held set
    /// each sync so a reacquired REQ is reported again.
    reported_closed: BTreeSet<ReqKey>,
    /// The relay results folded from the REQ states `Core::sync` read before it drained the
    /// events, and whether routing was pending then. `results` and new readers show these
    /// beside `shown`, so an EOSE is never shown ahead of the events that preceded it.
    synced_relays: BTreeMap<RelayUrl, RelayReply>,
    synced_routing_pending: bool,
    revisions: Vec<u64>,
    applied: AppliedRequest,
    request_number: u64,
    caller_watch: Watch,
    support_watch: Watch,
    publications: PublicationLevel,
    publication_changes: Vec<Change>,
    level: Option<LevelIndex>,
    expiration: Option<Timestamp>,
    shown: OrdMap<EventId, EventRecord>,
    readers: ReaderSlab,
    initialized: bool,
    error: Option<String>,
    #[cfg(test)]
    level_metrics: LevelMetrics,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LevelMetrics {
    full_builds: u64,
    full_record_visits: u64,
    drained_added: u64,
    drained_removed: u64,
    incremental_record_visits: u64,
    expired_records: u64,
    support_refilters: u64,
    syncs_with_changes: u64,
    reader_pushes: u64,
    request_materializations: u64,
    derived_wakes: u64,
}

struct Core {
    publications: Mutex<Option<Arc<dyn PublicationEvents>>>,
    publication_changes: Mutex<watch::Receiver<u64>>,
    clock: Arc<dyn LevelClock>,
    request: Request,
    scope: ResolvedScope,
    /// Everything results depend on: live fields, owner watches, and the relay view.
    inputs: Vec<Input>,
    /// Bumped by `sync` whenever the relay view changed, waking `Live<Results>` holders.
    relay_view: Value<u64>,
    watch_changes: Value<u64>,
    state: Mutex<CoreState>,
    released: Notify,
    #[cfg(test)]
    test_owner_metrics: Arc<TestOwnerMetrics>,
}

/// Keeps a subscription's work alive while held.
struct Holder {
    core: Arc<Core>,
    holders: Weak<Mutex<HashMap<RequestKey, Vec<Weak<Holder>>>>>,
    key: RequestKey,
}

impl Holder {
    fn matches(&self, request: &Request) -> bool {
        self.core.request.same_live_inputs(request)
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        // Release relay demand here, synchronously: dropping `route` and
        // every held `Req` now, rather than depending on `run_network`
        // noticing and exiting, is what makes release happen with the last
        // holder and not wait on a background task (spec: "Dropping a
        // subscription releases its work"). A network task pass mid-install
        // sees `holder.strong_count() == 0` under this same lock and drops
        // what it built instead of installing it.
        let released = {
            let mut state = self.core.lock();
            state.held.route = None;
            std::mem::take(&mut state.held.reqs)
        };
        drop(released);
        self.core.released.notify_waiters();
        let Some(holders) = self.holders.upgrade() else {
            return;
        };
        let mut holders = holders.lock().expect("subscription holders poisoned");
        let remove_bucket = if let Some(bucket) = holders.get_mut(&self.key) {
            let this = self as *const Holder;
            bucket.retain(|holder| holder.as_ptr() != this && holder.strong_count() != 0);
            bucket.is_empty()
        } else {
            false
        };
        if remove_bucket {
            holders.remove(&self.key);
        }
    }
}

impl Core {
    fn lock(&self) -> std::sync::MutexGuard<'_, CoreState> {
        self.state.lock().expect("subscription state poisoned")
    }

    /// Brings results up to date with the current inputs, queueing an item
    /// for each change to every reader.
    fn sync(&self) {
        let admitted_sources = self
            .scope
            .admitted_relays()
            .map(|relays| relays.into_iter().map(Source::Relay).collect());
        self.refresh_publications_on_edge();
        // Read live inputs before taking the lock: a derived input may compute
        // from another subscription. Applying their materialized request is
        // still one operation under this Core's lock.
        let revisions = self.request.revisions();
        let applied = (self.lock().revisions != revisions).then(|| self.request.current());
        #[cfg(test)]
        if applied.is_some() {
            self.lock().level_metrics.request_materializations += 1;
        }
        let mut state = self.lock();
        let mut wakers = Vec::with_capacity(state.readers.len());
        // Decision 3 (subscription-demand-composition): read the held REQs'
        // levels before advancing the combined event opening below, so a REQ
        // read as Eosed here is guaranteed to have its preceding Events
        // already drained by this same pass.
        let held_states = read_held_states(&state.held);
        let mut request_applied = false;
        if state.revisions != revisions
            && let Some(applied) = applied
        {
            match state
                .caller_watch
                .refilter(filters_without_limits(&applied.filters))
            {
                Ok(()) => {
                    state.revisions = revisions;
                    if state.applied != applied {
                        state.applied = applied;
                        state.request_number = state.request_number.wrapping_add(1);
                    }
                    state.error = None;
                    request_applied = true;
                }
                // Tried again on the next read; results keep the last good level.
                Err(reason) => state.error = Some(reason),
            }
        }
        let caller = state.caller_watch.drain();
        let support = state.support_watch.drain();
        #[cfg(test)]
        {
            let mut added = 0_u64;
            let mut removed = 0_u64;
            for change in caller.changes.iter().chain(&support.changes) {
                match change {
                    Change::Added(_) => added += 1,
                    Change::Removed(_) => removed += 1,
                }
            }
            state.level_metrics.drained_added += added;
            state.level_metrics.drained_removed += removed;
        }
        let mut ephemeral = Vec::new();
        for change in &caller.changes {
            if let Change::Added(record) = change
                && record.event().kind.is_ephemeral()
                && state.publications.admits(record, admitted_sources.as_ref())
            {
                ephemeral.push(Item::Event(record.clone()));
            }
        }
        let now = self.clock.now();
        let deadline_elapsed = state.expiration.is_some_and(|deadline| deadline <= now);
        let event_changed = !state.initialized
            || request_applied
            || !state.publication_changes.is_empty()
            || !caller.changes.is_empty()
            || !support.changes.is_empty()
            || deadline_elapsed;
        if !event_changed {
            let relay_changed = self.push_relay_items(&mut state, &held_states, &mut wakers);
            drop(state);
            if relay_changed {
                let next = *self.relay_view.snapshot() + 1;
                let _ = self.relay_view.set(next);
            }
            wake_all(wakers);
            return;
        }
        let rebuild = !state.initialized || request_applied;
        let items = if rebuild {
            let before = state.shown.clone();
            #[cfg(test)]
            {
                let record_visits =
                    caller.current.len() + support.current.len() + state.publications.records.len();
                state.level_metrics.full_builds += 1;
                state.level_metrics.full_record_visits += record_visits as u64;
            }
            let level = LevelIndex::new(
                &caller.current,
                &support.current,
                &state.publications,
                &state.applied.filters,
                admitted_sources.as_ref(),
                now,
            );
            state.shown = level.shown.clone();
            state.expiration = level.expiration();
            state.level = Some(level);
            state.publication_changes.clear();
            let affected: BTreeSet<_> = before
                .keys()
                .chain(state.shown.keys())
                .filter(|id| before.get(*id) != state.shown.get(*id))
                .copied()
                .collect();
            let mut items = Vec::with_capacity(affected.len());
            for id in &affected {
                if let Some(current) = state.shown.get(id)
                    && before.get(id) != Some(current)
                {
                    items.push(Item::Event(current.clone()));
                }
            }
            for id in &affected {
                if before.contains_key(id) && !state.shown.contains_key(id) {
                    items.push(Item::Removed(*id));
                }
            }
            items
        } else {
            let mut changes = caller.changes;
            changes.extend(support.changes);
            changes.append(&mut state.publication_changes);
            let mut level = state
                .level
                .take()
                .expect("initialized subscription has a level index");
            let (items, _changed_count, _record_visits, _expired_count) = level.apply(
                &caller.current,
                &support.current,
                &state.publications,
                &changes,
                now,
            );
            state.shown = level.shown.clone();
            state.expiration = level.expiration();
            state.level = Some(level);
            #[cfg(test)]
            {
                state.level_metrics.incremental_record_visits += _record_visits as u64;
                state.level_metrics.expired_records += _expired_count as u64;
            }
            items
        };
        if !items.is_empty() {
            #[cfg(test)]
            {
                state.level_metrics.syncs_with_changes += 1;
                state.level_metrics.reader_pushes +=
                    (state.readers.len().saturating_mul(items.len())) as u64;
            }
            let synced_view = state.shown.clone();
            let advance_view = items.len() != 1;
            for reader in state.readers.values_mut() {
                for item in &items {
                    if let Some(waker) = reader.push(item.clone(), true, advance_view) {
                        wakers.push(waker);
                    }
                }
                reader.queue.view = synced_view.clone();
            }
        }
        if !ephemeral.is_empty() {
            for reader in state
                .readers
                .values_mut()
                .filter(|reader| reader.accepts_ephemeral)
            {
                for item in &ephemeral {
                    if let Some(waker) = reader.push(item.clone(), false, false) {
                        wakers.push(waker);
                    }
                }
            }
        }
        state.initialized = true;
        let relay_changed = self.push_relay_items(&mut state, &held_states, &mut wakers);
        drop(state);
        if relay_changed {
            let next = *self.relay_view.snapshot() + 1;
            let _ = self.relay_view.set(next);
        }
        wake_all(wakers);
    }

    /// Decision 3: queues `RelayAdded`/`RelayRemoved`/`Eose` per relay and
    /// `Closed` per `ReqKey` from the difference between `state.reported`
    /// and the fold of `held_states`, then replaces `state.reported`.
    /// Returns whether the relay view changed.
    fn push_relay_items(
        &self,
        state: &mut CoreState,
        held_states: &BTreeMap<ReqKey, ReqState>,
        wakers: &mut Vec<Waker>,
    ) -> bool {
        let routing_pending = state.held.request_number != state.request_number;
        let current = fold_relays(&state.held, held_states, routing_pending);
        let mut items = Vec::new();
        // Added, then Removed, then Eose: a request change holds every
        // wanted REQ before releasing the unwanted ones, so a relay the new
        // request adds is reported before one it drops or one that settles
        // again once routing has caught up.
        for (relay, reply) in &current {
            if !state.reported.contains_key(relay) {
                items.push(Item::RelayAdded {
                    relay: relay.clone(),
                    filters: reply.filters.clone(),
                });
            }
        }
        for relay in state.reported.keys() {
            if !current.contains_key(relay) {
                items.push(Item::RelayRemoved(relay.clone()));
            }
        }
        for (relay, reply) in &current {
            let was_eosed = state
                .reported
                .get(relay)
                .is_some_and(|reported| reported.eosed);
            if reply.eosed && !was_eosed {
                items.push(Item::Eose(relay.clone()));
            }
        }
        // While routing is pending, a REQ reading Closed answers the
        // previous request; folded as Asked above, and not reported here
        // either, so it is reported once routing catches up.
        let mut reported_closed: BTreeSet<ReqKey> = state
            .reported_closed
            .iter()
            .filter(|key| state.held.reqs.contains_key(*key))
            .cloned()
            .collect();
        if !routing_pending {
            for (key, req_state) in held_states {
                if let ReqPhase::Closed(message) = &req_state.phase
                    && !reported_closed.contains(key)
                    && let Some(held_req) = state.held.reqs.get(key)
                {
                    items.push(Item::Closed {
                        relay: held_req.relay.url().clone(),
                        message: message.clone(),
                    });
                    reported_closed.insert(key.clone());
                }
            }
        }
        let changed = !items.is_empty() || current != state.reported;
        if !items.is_empty() {
            for reader in state.readers.values_mut() {
                for item in &items {
                    if let Some(waker) = reader.push(item.clone(), false, false) {
                        wakers.push(waker);
                    }
                }
            }
        }
        state.synced_relays = current.clone();
        state.synced_routing_pending = routing_pending;
        state.reported = current;
        state.reported_closed = reported_closed;
        changed
    }

    fn refresh_publications(&self) {
        let owner = self
            .publications
            .lock()
            .expect("subscription publications poisoned")
            .as_ref()
            .cloned();
        let Some(owner) = owner else {
            return;
        };
        let publications = owner.current();
        self.apply_publications(publications);
    }

    fn apply_publications(&self, publications: PublicationLevel) {
        let mut state = self.lock();
        if publications.revision <= state.publications.revision {
            return;
        }
        if publications.records == state.publications.records
            && publications.destinations == state.publications.destinations
        {
            state.publications.revision = publications.revision;
            return;
        }
        let filters = support_filters(&publications.records);
        let refilter = filters != support_filters(&state.publications.records);
        if refilter && let Err(reason) = state.support_watch.refilter(filters) {
            state.error = Some(reason);
            return;
        }
        #[cfg(test)]
        if refilter {
            state.level_metrics.support_refilters += 1;
        }
        let ids: BTreeSet<_> = state
            .publications
            .records
            .keys()
            .chain(publications.records.keys())
            .copied()
            .collect();
        for id in ids {
            if state.publications.records.get(&id) != publications.records.get(&id)
                || state.publications.destinations.get(&id) != publications.destinations.get(&id)
            {
                state
                    .publication_changes
                    .push(match publications.records.get(&id) {
                        Some(record) => Change::Added(record.clone()),
                        None => Change::Removed(id),
                    });
            }
        }
        state.publications = publications;
        state.error = None;
    }

    fn refresh_publications_on_edge(&self) {
        let observed = *self
            .publication_changes
            .lock()
            .expect("publication changes poisoned")
            .borrow_and_update();
        let applied = self.lock().publications.revision;
        if observed > applied {
            self.refresh_publications();
        }
    }

    fn expiration(&self) -> Option<Timestamp> {
        self.lock().expiration
    }

    #[cfg(test)]
    fn level_metrics(&self) -> LevelMetrics {
        self.lock().level_metrics
    }

    fn results(&self) -> Results {
        self.sync();
        let state = self.lock();
        // The relay state of the same pass that drained `shown`: a REQ's states read after
        // that drain could show an EOSE whose preceding events `shown` lacks.
        let relays = state.synced_relays.clone();
        let eose = results_eose(state.synced_routing_pending, &relays);
        Results {
            events: state.shown.clone(),
            relays,
            eose,
            error: state.error.clone(),
        }
    }

    /// A reader whose queue starts with every current match.
    fn add_reader(&self, accepts_ephemeral: bool) -> usize {
        self.sync();
        let mut state = self.lock();
        let relays = state.synced_relays.clone();
        let mut queue = ReaderQueue::eager();
        for event in state.shown.values() {
            queue.push(Item::Event(event.clone()), true);
        }
        for (relay, reply) in relays {
            queue.push(
                Item::RelayAdded {
                    relay: relay.clone(),
                    filters: reply.filters,
                },
                false,
            );
            if reply.eosed {
                queue.push(Item::Eose(relay.clone()), false);
            }
            if let Some(message) = reply.closed {
                queue.push(Item::Closed { relay, message }, false);
            }
        }
        queue.view = state.shown.clone();
        state.readers.insert(ReaderState {
            queue,
            accepts_ephemeral,
            direct: None,
            waker: None,
        })
    }

    fn poll_next(&self, reader: usize, context: &mut Context<'_>) -> Poll<Option<Item>> {
        let mut state = self.lock();
        let Some(reader) = state.readers.get_mut(reader) else {
            return Poll::Ready(None);
        };
        if let Some(item) = reader.direct.take() {
            return Poll::Ready(Some(item));
        }
        if let Some(item) = reader.queue.pop() {
            Poll::Ready(Some(item))
        } else {
            if !reader
                .waker
                .as_ref()
                .is_some_and(|waker| waker.will_wake(context.waker()))
            {
                reader.waker = Some(context.waker().clone());
            }
            Poll::Pending
        }
    }

    fn take_all(&self, reader: usize) -> Vec<Item> {
        self.sync();
        self.lock()
            .readers
            .get_mut(reader)
            .map(|reader| reader.queue.take_all())
            .unwrap_or_default()
    }

    fn remove_reader(&self, reader: usize) {
        self.lock().readers.remove(reader);
    }

    fn current_caller_changes(&self) -> Option<fava_live::Changes> {
        let changes = self.lock().caller_watch.live().changes();
        (!changes.is_closed()).then_some(changes)
    }

    fn current_support_changes(&self) -> Option<fava_live::Changes> {
        let changes = self.lock().support_watch.live().changes();
        (!changes.is_closed()).then_some(changes)
    }

    fn notify_watch_change(&self) {
        let next = *self.watch_changes.snapshot() + 1;
        let _ = self.watch_changes.set(next);
    }
}

#[cfg(test)]
fn one_level_reference(
    caller: &OrdMap<EventId, EventRecord>,
    support: &OrdMap<EventId, EventRecord>,
    publications: &OrdMap<EventId, EventRecord>,
    filters: &[Filter],
    sources: Option<&BTreeSet<Source>>,
    now: Timestamp,
) -> OrdMap<EventId, EventRecord> {
    // Deliberately straightforward test oracle: do not call the production
    // reducer or its source/coordinate helpers.
    let mut accepted = BTreeMap::<EventId, Vec<EventRecord>>::new();
    for record in caller.values().chain(support.values()) {
        accepted
            .entry(record.event().id)
            .or_default()
            .push(record.clone());
    }
    let mut level = BTreeMap::<EventId, EventRecord>::new();
    for (id, copies) in accepted {
        let mut all_sources = BTreeSet::new();
        for copy in &copies {
            all_sources.extend(copy.sources().iter().cloned());
        }
        if let Some(publication) = publications.get(&id) {
            all_sources.extend(publication.sources().iter().cloned());
        }
        level.insert(id, EventRecord::new(copies[0].event_arc(), all_sources));
    }
    for (id, publication) in publications {
        level.entry(*id).or_insert_with(|| publication.clone());
    }
    level.retain(|_, record| {
        !record.event().is_expired_at(now)
            && sources.is_none_or(|allowed| {
                record
                    .sources()
                    .iter()
                    .any(|source| allowed.contains(source))
            })
    });

    let deletions: Vec<_> = level
        .values()
        .filter(|record| record.event().kind == Kind::EventDeletion)
        .cloned()
        .collect();
    let deleted: BTreeSet<_> = level
        .values()
        .filter(|record| {
            deletions
                .iter()
                .any(|deletion| deletes(deletion.event(), record.event()))
        })
        .map(|record| record.event().id)
        .collect();
    level.retain(|id, _| !deleted.contains(id));

    let mut by_coordinate = BTreeMap::<(PublicKey, Kind, String), Vec<EventId>>::new();
    for record in level.values() {
        let event = record.event();
        let key = if event.kind.is_replaceable() {
            Some((event.pubkey, event.kind, String::new()))
        } else if event.kind.is_addressable() {
            Some((
                event.pubkey,
                event.kind,
                event.tags.identifier().unwrap_or_default().to_owned(),
            ))
        } else {
            None
        };
        if let Some(key) = key {
            by_coordinate.entry(key).or_default().push(event.id);
        }
    }
    for ids in by_coordinate.values() {
        let winner = ids
            .iter()
            .filter_map(|id| level.get(id))
            .min_by(|left, right| left.event().cmp(right.event()))
            .map(|record| record.event().id);
        for id in ids {
            if Some(*id) != winner {
                level.remove(id);
            }
        }
    }

    let output_ids: BTreeSet<_> = caller.keys().chain(publications.keys()).copied().collect();
    let mut selected = BTreeSet::new();
    for filter in filters {
        let mut matches: Vec<_> = level
            .values()
            .filter(|record| {
                output_ids.contains(&record.event().id)
                    && filter.match_event(record.event(), Default::default())
            })
            .collect();
        matches.sort_unstable_by(|left, right| left.event().cmp(right.event()));
        selected.extend(
            matches
                .into_iter()
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(|record| record.event().id),
        );
    }
    level
        .into_iter()
        .filter(|(id, _)| selected.contains(id))
        .collect()
}

/// A subscription: its results, and a stream of what changes.
///
/// Dropping it, and every value derived from it, releases its REQs and route.
pub struct Subscription {
    holder: Arc<Holder>,
    reader: Option<SubscriptionReader>,
}

struct SubscriptionReader {
    id: usize,
}

impl Subscription {
    fn core(&self) -> &Arc<Core> {
        &self.holder.core
    }

    /// The next change: first each current match, then what happens.
    pub async fn next(&mut self) -> Option<Item> {
        if self.reader.is_none() {
            let id = self.core().add_reader(true);
            #[cfg(test)]
            {
                self.core().lock().level_metrics.derived_wakes += 1;
            }
            self.reader = Some(SubscriptionReader { id });
        }
        let reader = self.reader.as_ref().expect("reader was created").id;
        poll_fn(|context| self.core().poll_next(reader, context)).await
    }

    /// The current results, computed when read.
    pub fn live(&self) -> Live<Results> {
        let core = Arc::clone(self.core());
        let holder = Arc::clone(&self.holder);
        Live::derived(core.inputs.clone(), move || {
            let _held = &holder;
            core.results()
        })
    }

    /// The set of values that `f` gives for the current matches. A value
    /// stays while at least one current match gives it.
    pub fn flat_map<U, I>(
        self,
        f: impl Fn(&EventRecord) -> I + Send + Sync + 'static,
    ) -> Live<BTreeSet<U>>
    where
        U: Ord + Clone + Send + Sync + 'static,
        I: IntoIterator<Item = U>,
    {
        let core = Arc::clone(self.core());
        let id = core.add_reader(false);
        let reader = Arc::new(ReaderGuard {
            core: Arc::clone(&core),
            id,
        });
        let holder = Arc::clone(&self.holder);
        let counted = Mutex::new(Contributions::default());
        Live::derived(core.inputs.clone(), move || {
            let _held = &holder;
            let mut counted = counted.lock().expect("contributions poisoned");
            for item in reader.core.take_all(reader.id) {
                match item {
                    Item::Event(current) => {
                        let values: Vec<U> = f(&current).into_iter().collect();
                        counted.replace(current.event().id, values);
                    }
                    Item::Removed(id) => counted.replace(id, Vec::new()),
                    Item::RelayAdded { .. }
                    | Item::RelayRemoved(_)
                    | Item::Eose(_)
                    | Item::Closed { .. } => {}
                }
            }
            counted.counts.keys().cloned().collect()
        })
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(reader) = &self.reader {
            self.core().remove_reader(reader.id);
        }
    }
}

struct ReaderGuard {
    core: Arc<Core>,
    id: usize,
}

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        self.core.remove_reader(self.id);
    }
}

struct Contributions<U> {
    by_event: BTreeMap<EventId, Vec<U>>,
    counts: BTreeMap<U, usize>,
}

impl<U> Default for Contributions<U> {
    fn default() -> Self {
        Self {
            by_event: BTreeMap::new(),
            counts: BTreeMap::new(),
        }
    }
}

impl<U: Ord + Clone> Contributions<U> {
    fn replace(&mut self, id: EventId, values: Vec<U>) {
        for old in self.by_event.remove(&id).into_iter().flatten() {
            if let Some(count) = self.counts.get_mut(&old) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&old);
                }
            }
        }
        if values.is_empty() {
            return;
        }
        for value in &values {
            *self.counts.entry(value.clone()).or_default() += 1;
        }
        self.by_event.insert(id, values);
    }
}

/// Bridges the currently installed Events watch into the stable subscription
/// input set, replacing that watch whenever a live request field changes.
async fn run_watch(
    core: Arc<Core>,
    holder: Weak<Holder>,
    mut stop: watch::Receiver<bool>,
    mut caller_changes: Option<fava_live::Changes>,
    mut support_changes: Option<fava_live::Changes>,
    mut publication_changes: watch::Receiver<u64>,
    mut request_changes: Option<fava_live::Changes>,
) {
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        let expiration = core.expiration();
        tokio::select! {
            biased;
            _ = stopped(&mut stop) => break,
            _ = core.released.notified() => {}
            closed = changed(&mut request_changes) => {
                if closed {
                    request_changes = None;
                }
                core.sync();
                core.notify_watch_change();
                caller_changes = core.current_caller_changes();
            }
            closed = changed(&mut caller_changes) => {
                core.sync();
                core.notify_watch_change();
                // Keep the same cursor after an ordinary wake. Reattaching at
                // the latest revision here can miss a delivery that lands
                // between `sync` draining the watch and creating the new
                // cursor. Request changes replace the watch and install a new
                // cursor in their own branch above.
                if closed {
                    caller_changes = None;
                }
            }
            closed = changed(&mut support_changes) => {
                core.sync();
                core.notify_watch_change();
                if closed {
                    support_changes = None;
                }
            }
            publication = publication_changes.changed() => {
                if publication.is_ok() {
                    publication_changes.borrow_and_update();
                    core.sync();
                    core.notify_watch_change();
                    support_changes = core.current_support_changes();
                }
            }
            _ = wait_for_expiration(Arc::clone(&core.clock), expiration) => {
                core.sync();
                core.notify_watch_change();
            }
        }
    }
}

async fn wait_for_expiration(clock: Arc<dyn LevelClock>, expiration: Option<Timestamp>) {
    match expiration {
        Some(expiration) => clock.wait_until(expiration).await,
        None => std::future::pending().await,
    }
}

/// design.md Decision 5: reconciles held demand with the applied request
/// each pass - moving still-wanted REQs, taking a new one for each new
/// `ReqKey`, reusing the route when the applied filters did not change - then
/// waits for whatever would change that decision. Release is `Held`'s own
/// drop, driven by `Holder::drop`; this loop never aborts or closes anything
/// itself.
async fn run_network(
    core: Arc<Core>,
    holder: Weak<Holder>,
    network: Arc<Network>,
    mut stop: watch::Receiver<bool>,
) {
    // Filters the currently held route was built from, to decide whether to
    // reuse it (Decision 5 step 3). Holds no demand of its own.
    let mut applied_route_filters: Option<Vec<Filter>> = None;
    // A request with no live field never changes: its cursor is closed.
    let mut wanted_changes = Some(Live::derived(core.request.inputs(), || ()).changes())
        .filter(|changes| !changes.is_closed());
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        core.sync();
        // The filters and number come from one applied request level under
        // the Core lock.
        let (applied, number) = {
            let state = core.lock();
            (state.applied.clone(), state.request_number)
        };
        let filters = applied.filters;
        let mut wanted: BTreeSet<ReqKey> = BTreeSet::new();
        let mut want = |relay: &RelayUrl, filter: &Filter| {
            wanted.insert((relay.clone(), filter.clone()));
        };
        let routed = core.scope.uses_routers();
        let mut previous_route = core.lock().held.route.clone();
        let route: Option<Route> = if routed && !filters.is_empty() {
            network.routing.as_ref().map(|routing| {
                if applied_route_filters.as_ref() == Some(&filters)
                    && let Some(reused) = previous_route.take()
                {
                    reused
                } else {
                    applied_route_filters = Some(filters.clone());
                    routing.route(RouteRequest::read(
                        filters.clone(),
                        core.request.event_references.iter().cloned(),
                    ))
                }
            })
        } else {
            applied_route_filters = None;
            None
        };
        // A clone of a route that was not reused would retain its registration
        // while parked.
        drop(previous_route);
        // Created before the destinations are read, so a route change in
        // between still wakes this pass.
        let mut route_changes = route
            .as_ref()
            .map(|route| route.live().changes())
            .filter(|changes| !changes.is_closed());
        if let Some(current) = &route {
            for destination in current.snapshot().destinations() {
                for filter in destination.filters() {
                    want(destination.relay(), filter);
                }
            }
        }
        if core.scope.relays() {
            for relay in core.scope.work_relays() {
                for filter in &filters {
                    want(relay, filter);
                }
            }
        }

        // Add-before-release, no window: every wanted REQ is held in the
        // next `Held` before the previous one - holding what is no longer
        // wanted - drops outside the lock.
        enum Pass {
            Installed,
            Stale,
            Released,
        }
        let outcome = {
            let mut state = core.lock();
            if holder.strong_count() == 0 {
                Pass::Released
            } else if state.request_number != number {
                Pass::Stale
            } else {
                let mut next_reqs: BTreeMap<ReqKey, HeldReq> = BTreeMap::new();
                for key @ (relay, filter) in &wanted {
                    if let Some(existing) = state.held.reqs.remove(key) {
                        next_reqs.insert(key.clone(), existing);
                    } else {
                        let relay_handle =
                            network.relays.relay(relay.clone(), core.scope.account());
                        let req = relay_handle.req([filter.clone()]);
                        #[cfg(test)]
                        core.test_owner_metrics
                            .reqs_opened
                            .fetch_add(1, Ordering::Relaxed);
                        next_reqs.insert(
                            key.clone(),
                            HeldReq {
                                relay: relay_handle,
                                filters: vec![filter.clone()],
                                req,
                            },
                        );
                    }
                }
                let previous_held = std::mem::replace(
                    &mut state.held,
                    Held {
                        request_number: number,
                        route: route.clone(),
                        reqs: next_reqs,
                    },
                );
                drop(state);
                drop(previous_held);
                Pass::Installed
            }
        };
        // Cursors are created before the post-install sync so a change after
        // this point wakes them and a change before it is seen by the sync.
        match outcome {
            Pass::Released => break,
            Pass::Stale => continue,
            Pass::Installed => {}
        }
        // A wake here is the only thing a REQ state change needs (Decision 5).
        let mut held_changes = {
            let state = core.lock();
            let mut seen_relays = BTreeSet::new();
            let mut states: Vec<Input> = Vec::new();
            for held_req in state.held.reqs.values() {
                states.push(Input::from(held_req.req.state()));
                if seen_relays.insert(held_req.relay.url().clone()) {
                    states.push(Input::from(held_req.relay.invalid_events()));
                }
            }
            (!states.is_empty())
                .then(|| Live::derived(states, || ()).changes())
                .filter(|changes| !changes.is_closed())
        };
        // The pass's own clone would keep the route registration alive past
        // the last holder; only `Held` may hold it while parked.
        drop(route);
        core.sync();
        tokio::select! {
            biased;
            _ = stopped(&mut stop) => break,
            _ = core.released.notified() => {}
            closed = changed(&mut wanted_changes) => if closed { wanted_changes = None },
            // A closed route cursor is not waited on again: the next pass
            // filters it out and keeps the relays already routed.
            _ = changed(&mut route_changes) => {}
            _ = changed(&mut held_changes) => {}
        }
    }
}

/// Resolves once `shutdown` is called. Dropping the owner does not stop a
/// subscription: it lives as long as it is held.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    loop {
        if *stop.borrow_and_update() {
            return;
        }
        if stop.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Waits for a change; a closed cursor never wakes again. Returns whether
/// the cursor closed.
async fn changed(changes: &mut Option<fava_live::Changes>) -> bool {
    match changes {
        Some(changes) => changes.changed().await.is_err(),
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    /// Test shorthand for the default options; the crate has one door per read.
    trait DefaultOptions {
        fn subscribe_default(
            &self,
            request: impl Into<Request>,
        ) -> Result<Subscription, EventStoreError>;
        fn watch_default(
            &self,
            request: impl Into<Request>,
        ) -> Result<Subscription, EventStoreError>;
    }

    impl DefaultOptions for Subscriptions {
        fn subscribe_default(
            &self,
            request: impl Into<Request>,
        ) -> Result<Subscription, EventStoreError> {
            self.subscribe(request, ResolvedScope::default())
        }
        fn watch_default(
            &self,
            request: impl Into<Request>,
        ) -> Result<Subscription, EventStoreError> {
            self.watch(request, ResolvedScope::default())
        }
    }

    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Barrier, Condvar, mpsc as std_mpsc};
    use std::time::Duration;

    use e2e_support::MemoryPublicationStore;
    use fava_accounts::Accounts;
    use fava_event_model::{ManualClock, VerifiedEvent};
    use fava_event_store::{EventStore, EventStoreError};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_publications::Publications;
    use fava_relay::{Relay, channel_transport::ChannelTransport};
    use nostr::nips::nip19::Nip19Event;
    use nostr::prelude::{
        Event, EventBuilder, FinalizeEvent, Keys, Signature, SingleLetterTag, Tag,
    };

    use crate::held::{relay_status, whole_subscription_eose};
    use crate::level::EventRank;

    use super::*;

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    struct TestEvents {
        events: Events,
        path: PathBuf,
    }

    struct TestPublicationEvents {
        level: Mutex<PublicationLevel>,
        changes: watch::Sender<u64>,
        reads: AtomicU64,
        after_read: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl TestPublicationEvents {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                level: Mutex::new(PublicationLevel {
                    revision: 0,
                    records: OrdMap::new(),
                    destinations: OrdMap::new(),
                }),
                changes: watch::channel(0).0,
                reads: AtomicU64::new(0),
                after_read: Mutex::new(None),
            })
        }

        fn after_next_read(&self, action: impl FnOnce() + Send + 'static) {
            *self.after_read.lock().unwrap() = Some(Box::new(action));
        }

        fn replace(&self, records: OrdMap<EventId, EventRecord>, notify: bool) {
            let revision = {
                let mut level = self.level.lock().unwrap();
                level.revision = level.revision.wrapping_add(1);
                level.records = records;
                level.revision
            };
            if notify {
                self.changes.send_replace(revision);
            }
        }

        fn set_destinations(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
            let revision = {
                let mut level = self.level.lock().unwrap();
                level.destinations.insert(id, relays);
                level.revision += 1;
                level.revision
            };
            self.changes.send_replace(revision);
        }
    }

    impl PublicationEvents for TestPublicationEvents {
        fn current(&self) -> PublicationLevel {
            self.reads.fetch_add(1, Ordering::Relaxed);
            let level = self.level.lock().unwrap().clone();
            let action = self.after_read.lock().unwrap().take();
            if let Some(action) = action {
                action();
            }
            level
        }

        fn changes(&self) -> watch::Receiver<u64> {
            self.changes.subscribe()
        }
    }

    #[derive(Default)]
    struct QueryGate {
        state: Mutex<QueryGateState>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct QueryGateState {
        armed: bool,
        entered: bool,
        released: bool,
    }

    impl QueryGate {
        fn arm(&self) {
            let mut state = self.state.lock().unwrap();
            state.armed = true;
            state.entered = false;
            state.released = false;
        }

        fn wait_until_entered(&self) {
            let mut state = self.state.lock().unwrap();
            while !state.entered {
                state = self.changed.wait(state).unwrap();
            }
        }

        fn release(&self) {
            let mut state = self.state.lock().unwrap();
            state.released = true;
            self.changed.notify_all();
        }
    }

    #[derive(Clone)]
    struct GatedStore {
        inner: SqliteEventStore,
        gate: Arc<QueryGate>,
    }

    impl EventStore for GatedStore {
        fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
            self.inner.has_event_id(id)
        }

        fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
            self.inner.save(events, source)
        }

        fn query(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<Vec<EventRecord>, EventStoreError> {
            let mut state = self.gate.state.lock().unwrap();
            if state.armed {
                state.entered = true;
                self.gate.changed.notify_all();
                while !state.released {
                    state = self.gate.changed.wait(state).unwrap();
                }
                state.armed = false;
            }
            drop(state);
            self.inner.query(filters, sources)
        }

        fn count(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<u64, EventStoreError> {
            self.inner.count(filters, sources)
        }
    }

    impl Drop for TestEvents {
        fn drop(&mut self) {
            self.events.shutdown();
            cleanup(&self.path);
        }
    }

    fn cleanup(path: &Path) {
        let _ = fs::remove_file(path);
        for suffix in ["-wal", "-shm"] {
            let mut value = OsString::from(path.as_os_str());
            value.push(suffix);
            let _ = fs::remove_file(PathBuf::from(value));
        }
    }

    fn test_events() -> TestEvents {
        let path = std::env::temp_dir().join(format!(
            "fava-subscriptions-unit-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        TestEvents {
            events: Events::new(
                SqliteEventStore::<fava_event_model::SystemClock>::create(
                    &path,
                    Default::default(),
                )
                .unwrap(),
            ),
            path,
        }
    }

    fn test_publications(events: &Events) -> Publications {
        let (transport, _control) = ChannelTransport::new();
        let relay_events = events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            events.clone(),
            pool,
            Routing::new(),
            fava_publications::default_done_when,
        )
        .unwrap()
    }

    fn subscriptions(events: Events) -> Subscriptions {
        let publications = test_publications(&events);
        Subscriptions::new(events, publications)
    }

    fn subscriptions_with_test_publications(
        events: Events,
        publications: Arc<TestPublicationEvents>,
    ) -> Subscriptions {
        Subscriptions::with_owners(events, publications, Arc::new(ClockOwner(SystemClock)))
    }

    fn subscriptions_with_clock(
        events: Events,
        clock: ManualClock,
    ) -> (Subscriptions, Publications) {
        let publications = test_publications(&events);
        (
            Subscriptions::with_clock(events, publications.clone(), clock),
            publications,
        )
    }

    fn event(keys: &Keys, kind: Kind, created_at: u64, content: &str) -> Event {
        EventBuilder::new(kind, content)
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
    }

    fn record(event: Event) -> EventRecord {
        EventRecord::new(Arc::new(event), [Source::Local])
    }

    fn invalid_signature(event: &Event) -> Event {
        Event::new(
            event.id,
            event.pubkey,
            event.created_at,
            event.kind,
            event.tags.clone(),
            event.content.clone(),
            Signature::from_byte_array([1; 64]),
        )
    }

    fn id(index: u64) -> EventId {
        let mut bytes = [0_u8; 32];
        bytes[24..].copy_from_slice(&index.to_be_bytes());
        EventId::from_byte_array(bytes)
    }

    fn accept(events: &Events, event: Event) {
        assert!(matches!(
            events.accept([event], Source::Local)[..],
            [Ok(())]
        ));
    }

    #[test]
    fn reader_queue_replaces_drops_and_reuses_entries() {
        let relay = RelayUrl::parse("wss://queue.example").unwrap();
        let signed = record(event(&Keys::generate(), Kind::TextNote, 1, "one"));
        let id = signed.event().id;
        let mut queue = ReaderQueue::default();

        queue.push(Item::Eose(relay.clone()), false);
        queue.push(Item::Event(signed.clone()), true);
        assert_eq!(queue.slots.len(), 2);
        queue.push(Item::Removed(id), true);
        assert_eq!(queue.len, 1, "an unread add-and-remove was dropped");
        queue.push(
            Item::Closed {
                relay: relay.clone(),
                message: "done".into(),
            },
            false,
        );
        assert_eq!(queue.slots.len(), 2, "the freed slab entry was reused");
        assert_eq!(queue.pop(), Some(Item::Eose(relay.clone())));
        assert_eq!(
            queue.pop(),
            Some(Item::Closed {
                relay,
                message: "done".into()
            })
        );

        queue.push(Item::Event(signed.clone()), true);
        assert_eq!(queue.pop(), Some(Item::Event(signed.clone())));
        queue.push(Item::Event(signed), true);
        queue.push(Item::Removed(id), true);
        assert_eq!(queue.pop(), Some(Item::Removed(id)));
    }

    #[test]
    fn a_large_stalled_queue_shrinks_after_it_is_read() {
        let relay = RelayUrl::parse("wss://stalled.example").unwrap();
        let mut queue = ReaderQueue::default();
        for _ in 0..100_000 {
            queue.push(Item::Eose(relay.clone()), false);
        }
        assert_eq!(queue.len, 100_000);
        while queue.pop().is_some() {}
        assert!(queue.slots.capacity() <= 4);
        assert!(queue.unread.is_empty());
    }

    #[test]
    fn reader_queue_tracks_a_randomly_popped_view() {
        let records: Vec<_> = (0_u64..50)
            .map(|index| {
                record(event(
                    &Keys::generate(),
                    Kind::TextNote,
                    index.saturating_add(1),
                    "queued",
                ))
            })
            .collect();
        let mut queue = ReaderQueue::default();
        let mut current = OrdMap::new();
        let mut seed = 0x9e37_79b9_u64;
        for step in 0..1_000 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let matched = records[(seed as usize) % records.len()].clone();
            let id = matched.event().id;
            if step % 3 == 0 {
                current.remove(&id);
                queue.push(Item::Removed(id), true);
            } else {
                current.insert(id, matched.clone());
                queue.push(Item::Event(matched), true);
            }
            if seed & 3 == 0 {
                let _ = queue.pop();
            }
            let bound: BTreeSet<_> = queue.view.keys().chain(current.keys()).copied().collect();
            assert!(queue.unread.len() <= bound.len());
        }
        while queue.pop().is_some() {}
        assert_eq!(queue.view, current);
        assert!(queue.unread.is_empty());
    }

    #[test]
    fn stalled_readers_are_never_rebuilt_by_pushes() {
        let records: Vec<_> = (0_u64..100)
            .map(|index| {
                record(event(
                    &Keys::generate(),
                    Kind::TextNote,
                    index.saturating_add(1),
                    "queued",
                ))
            })
            .collect();
        let mut readers: Vec<_> = (0..1_000).map(|_| ReaderQueue::default()).collect();
        for step in 0..5_000 {
            let matched = records[step % records.len()].clone();
            for reader in &mut readers {
                reader.push(Item::Event(matched.clone()), true);
            }
        }
        assert!(
            readers
                .iter()
                .all(|reader| reader.len == 100 && reader.unread.len() == 100)
        );
    }

    #[test]
    fn production_level_uses_nostr_tie_order_for_replacements_and_limits() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let keys = Keys::generate();
        let first = event(&keys, Kind::Metadata, 7, "a");
        let second = event(&keys, Kind::Metadata, 7, "b");
        let (winner, loser) = if first.id < second.id {
            (first, second)
        } else {
            (second, first)
        };
        accept(&owner.events, loser);
        publications.replace(
            [(winner.id, record(winner.clone()))].into_iter().collect(),
            false,
        );
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        assert_eq!(
            subscriptions
                .query(
                    &[Filter::new().kind(Kind::Metadata)],
                    ResolvedScope::default(),
                )
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [winner.id]
        );

        let first = event(&Keys::generate(), Kind::TextNote, 8, "a");
        let second = event(&Keys::generate(), Kind::TextNote, 8, "b");
        let (winner, loser) = if EventRank::of(&first) < EventRank::of(&second) {
            (first, second)
        } else {
            (second, first)
        };
        accept(&owner.events, loser);
        publications.replace(
            [(winner.id, record(winner.clone()))].into_iter().collect(),
            true,
        );
        assert_eq!(
            subscriptions
                .query(
                    &[Filter::new().kind(Kind::TextNote).limit(1)],
                    ResolvedScope::default(),
                )
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [winner.id]
        );
    }

    #[tokio::test]
    async fn query_count_watch_and_subscribe_observe_the_same_level() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "accepted");
        accept(&owner.events, note.clone());
        let publications = test_publications(&owner.events);
        let queued = event(&Keys::generate(), Kind::TextNote, 2, "queued");
        let _queued = publications
            .publish(invalid_signature(&queued), ResolvedScope::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications);
        let filters = [Filter::new().kind(Kind::TextNote)];

        let query = subscriptions
            .query(&filters, ResolvedScope::default())
            .unwrap();
        assert_eq!(
            query
                .iter()
                .map(|record| record.event().id)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([note.id, queued.id])
        );
        assert_eq!(
            subscriptions
                .count(&filters, ResolvedScope::default())
                .unwrap(),
            2
        );
        let watch = subscriptions.watch_default(filters.to_vec()).unwrap();
        let subscribe = subscriptions.subscribe_default(filters.to_vec()).unwrap();
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([note.id, queued.id])
        );
        assert_eq!(
            subscribe
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([note.id, queued.id])
        );
        assert!(watch.live().snapshot().eose);
        assert!(subscribe.live().snapshot().eose);
    }

    #[tokio::test]
    async fn relay_list_replacement_and_older_late_events_agree_across_all_operations() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_old = event(&alice, Kind::RelayList, 1, "accepted old");
        let alice_new = event(&alice, Kind::RelayList, 3, "queued new");
        let bob_old = event(&bob, Kind::RelayList, 1, "queued old");
        let bob_new = event(&bob, Kind::RelayList, 3, "accepted new");
        accept(&owner.events, alice_old.clone());
        let bob_old_handle = publications
            .publish(invalid_signature(&bob_old), ResolvedScope::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let filters = [Filter::new().kind(Kind::RelayList)];
        let watch = subscriptions.watch_default(filters.to_vec()).unwrap();
        let mut subscribe = subscriptions.subscribe_default(filters.to_vec()).unwrap();
        let mut initial = BTreeSet::new();
        for _ in 0..2 {
            let Some(Item::Event(record)) = subscribe.next().await else {
                panic!("opening relay-list entries must be events");
            };
            initial.insert(record.event().id);
        }
        assert_eq!(initial, BTreeSet::from([alice_old.id, bob_old.id]));

        let alice_new_handle = publications
            .publish(invalid_signature(&alice_new), ResolvedScope::default())
            .unwrap();
        let Some(Item::Event(alice_current)) = subscribe.next().await else {
            panic!("new queued relay list must enter the stream");
        };
        assert_eq!(alice_current.event().id, alice_new.id);
        assert_eq!(alice_current.event().content, alice_new.content);
        assert_eq!(alice_current.sources(), &BTreeSet::from([Source::Local]));
        assert_eq!(subscribe.next().await, Some(Item::Removed(alice_old.id)));

        accept(&owner.events, bob_new.clone());
        assert_eq!(
            subscribe.next().await,
            Some(Item::Event(record(bob_new.clone())))
        );
        assert_eq!(subscribe.next().await, Some(Item::Removed(bob_old.id)));
        let expected = BTreeSet::from([alice_new.id, bob_new.id]);

        let assert_level = |expected: &BTreeSet<EventId>| {
            assert_eq!(
                subscriptions
                    .query(&filters, ResolvedScope::default())
                    .unwrap()
                    .iter()
                    .map(|record| record.event().id)
                    .collect::<BTreeSet<_>>(),
                *expected
            );
            assert_eq!(
                subscriptions
                    .count(&filters, ResolvedScope::default())
                    .unwrap(),
                2
            );
            assert_eq!(
                watch
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<BTreeSet<_>>(),
                *expected
            );
            assert_eq!(
                subscribe
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<BTreeSet<_>>(),
                *expected
            );
        };
        assert_level(&expected);

        accept(
            &owner.events,
            event(&alice, Kind::RelayList, 2, "accepted late older"),
        );
        let bob_late = event(&bob, Kind::RelayList, 2, "queued late older");
        let bob_late_handle = publications
            .publish(invalid_signature(&bob_late), ResolvedScope::default())
            .unwrap();
        assert_level(&expected);
        assert!(
            tokio::time::timeout(Duration::from_millis(20), subscribe.next())
                .await
                .is_err(),
            "older late events must not displace either current winner"
        );
        assert_eq!([bob_old_handle, alice_new_handle, bob_late_handle].len(), 3);
    }

    #[tokio::test]
    async fn live_filter_levels_match_query_count_watch_and_subscribe() {
        let owner = test_events();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_note = event(&alice, Kind::TextNote, 1, "alice");
        let bob_note = event(&bob, Kind::TextNote, 2, "bob");
        accept(&owner.events, alice_note.clone());
        accept(&owner.events, bob_note.clone());
        let subscriptions = subscriptions(owner.events.clone());
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let request = LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live());
        let watch = subscriptions.watch_default(request.clone()).unwrap();
        let subscribe = subscriptions.subscribe_default(request).unwrap();

        let assert_level = |author: PublicKey, expected: EventId| {
            let fixed = [Filter::new().kind(Kind::TextNote).author(author)];
            assert_eq!(
                subscriptions
                    .query(&fixed, ResolvedScope::default())
                    .unwrap()
                    .iter()
                    .map(|record| record.event().id)
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(
                subscriptions
                    .count(&fixed, ResolvedScope::default())
                    .unwrap(),
                1
            );
            assert_eq!(
                watch
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(
                subscribe
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<Vec<_>>(),
                [expected]
            );
        };
        assert_level(alice.public_key(), alice_note.id);

        authors.set(BTreeSet::from([bob.public_key()])).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if watch.live().snapshot().events.contains_key(&bob_note.id)
                    && subscribe
                        .live()
                        .snapshot()
                        .events
                        .contains_key(&bob_note.id)
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_level(bob.public_key(), bob_note.id);
    }

    #[tokio::test]
    async fn cache_on_support_affects_a_publication_but_only_caller_matches_enter_output() {
        let owner = test_events();
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, "queued old");
        let newer = event(&keys, Kind::Metadata, 2, "accepted newer");
        accept(&owner.events, newer.clone());
        let publications = test_publications(&owner.events);
        let _old = publications
            .publish(invalid_signature(&old), ResolvedScope::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications);

        assert!(
            subscriptions
                .query(&[Filter::new().id(old.id)], ResolvedScope::default())
                .unwrap()
                .is_empty(),
            "support-only winner must hide the queued loser without entering output"
        );
        let broad = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata)],
                ResolvedScope::default(),
            )
            .unwrap();
        assert_eq!(broad.len(), 1);
        assert_eq!(broad[0].event().id, newer.id);
    }

    #[test]
    fn accepted_equal_id_body_controls_public_filtering_and_unites_sources() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let relay = RelayUrl::parse("wss://accepted-body.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "accepted body");
        let malformed = Event::new(
            accepted.id,
            accepted.pubkey,
            accepted.created_at,
            Kind::Metadata,
            accepted.tags.clone(),
            "queued body",
            Signature::from_byte_array([1; 64]),
        );
        publications.replace(
            [(accepted.id, record(malformed))].into_iter().collect(),
            false,
        );
        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications);

        assert!(
            subscriptions
                .query(
                    &[Filter::new().kind(Kind::Metadata)],
                    ResolvedScope::default(),
                )
                .unwrap()
                .is_empty(),
            "the accepted body, not a malformed retained copy, controls filtering"
        );

        let actual = subscriptions
            .query(
                &[Filter::new().kind(Kind::TextNote)],
                ResolvedScope::default(),
            )
            .unwrap();
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].event(), &accepted);
        assert_eq!(actual[0].event().content, "accepted body");
        assert_eq!(
            actual[0].sources(),
            &BTreeSet::from([Source::Local, Source::Relay(relay)])
        );
    }

    #[tokio::test]
    async fn one_stream_uses_event_record_for_accepted_and_queued_notes() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let relay = RelayUrl::parse("wss://stream-union.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "accepted");
        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let queued = event(&Keys::generate(), Kind::TextNote, 2, "queued");
        let _queued = publications
            .publish(invalid_signature(&queued), ResolvedScope::default())
            .unwrap();
        let mut subscription = Subscriptions::new(owner.events.clone(), publications)
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();

        let mut ids = BTreeSet::new();
        for _ in 0..2 {
            let Some(Item::Event(record)) = subscription.next().await else {
                panic!("both paths must yield Item::Event(EventRecord)");
            };
            ids.insert(record.event().id);
        }
        assert_eq!(ids, BTreeSet::from([accepted.id, queued.id]));
    }

    #[test]
    fn query_and_count_do_not_require_a_tokio_runtime() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "synchronous");
        accept(&owner.events, note.clone());
        // Building the owners needs a runtime; reading does not, so the reads
        // below run after the runtime is left.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let subscriptions = {
            let _entered = runtime.enter();
            subscriptions(owner.events.clone())
        };
        let filters = [Filter::new().kind(Kind::TextNote)];

        assert_eq!(
            subscriptions
                .query(&filters, ResolvedScope::default())
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [note.id]
        );
        assert_eq!(
            subscriptions
                .count(&filters, ResolvedScope::default())
                .unwrap(),
            1
        );
    }

    #[test]
    fn opening_reads_publications_once_when_no_owner_edge_is_raised() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let local = event(&Keys::generate(), Kind::TextNote, 1, "delayed signal");
        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            false,
        );
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());

        let actual = subscriptions
            .query(&[Filter::new().id(local.id)], ResolvedScope::default())
            .unwrap();
        assert_eq!(
            actual
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [local.id]
        );
        assert_eq!(publications.reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn opening_edges_reread_exact_coordinate_and_deletion_support() {
        enum Case {
            Exact,
            Coordinate,
            Deletion,
        }

        for case in [Case::Exact, Case::Coordinate, Case::Deletion] {
            let owner = test_events();
            let publications = TestPublicationEvents::new();
            let keys = Keys::generate();
            let relay = RelayUrl::parse("wss://opening-edge.example").unwrap();
            let (local, support) = match case {
                Case::Exact => {
                    let accepted = event(&keys, Kind::TextNote, 1, "accepted body");
                    let malformed = Event::new(
                        accepted.id,
                        accepted.pubkey,
                        accepted.created_at,
                        Kind::Metadata,
                        accepted.tags.clone(),
                        "retained body",
                        Signature::from_byte_array([1; 64]),
                    );
                    (malformed, accepted)
                }
                Case::Coordinate => (
                    event(&keys, Kind::Metadata, 1, "local old"),
                    event(&keys, Kind::Metadata, 2, "accepted newer"),
                ),
                Case::Deletion => {
                    let local = event(&keys, Kind::TextNote, 1, "local");
                    let support = EventBuilder::new(Kind::EventDeletion, "")
                        .tag(Tag::event(local.id))
                        .custom_created_at(Timestamp::from_secs(2))
                        .finalize(&keys)
                        .unwrap();
                    (local, support)
                }
            };
            let edge_publications = Arc::clone(&publications);
            let edge_events = owner.events.clone();
            let edge_local = local.clone();
            let edge_relay = relay.clone();
            publications.after_next_read(move || {
                edge_publications.replace(
                    [(edge_local.id, record(edge_local))].into_iter().collect(),
                    true,
                );
                assert!(matches!(
                    edge_events.accept([support], Source::Relay(edge_relay))[..],
                    [Ok(())]
                ));
            });
            let subscriptions =
                subscriptions_with_test_publications(owner.events.clone(), publications.clone());
            let actual = subscriptions
                .query(&[Filter::new().id(local.id)], ResolvedScope::default())
                .unwrap();

            match case {
                Case::Exact => {
                    assert_eq!(actual.len(), 1);
                    assert_eq!(actual[0].event().id, local.id);
                    assert_eq!(actual[0].event().content, "accepted body");
                    assert_eq!(
                        actual[0].sources(),
                        &BTreeSet::from([Source::Local, Source::Relay(relay)])
                    );
                }
                Case::Coordinate | Case::Deletion => assert!(actual.is_empty()),
            }
            assert_eq!(publications.reads.load(Ordering::Relaxed), 2);
        }
    }

    #[tokio::test]
    async fn shared_query_refreshes_one_publication_edge_and_never_polls_the_owner() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let filter = Filter::new().kind(Kind::TextNote);
        let watch = subscriptions.watch_default(filter.clone()).unwrap();
        let opening_reads = publications.reads.load(Ordering::Relaxed);

        for _ in 0..20 {
            assert!(watch.live().snapshot().events.is_empty());
            assert!(
                subscriptions
                    .query(std::slice::from_ref(&filter), ResolvedScope::default())
                    .unwrap()
                    .is_empty()
            );
        }
        assert_eq!(publications.reads.load(Ordering::Relaxed), opening_reads);

        let local = event(&Keys::generate(), Kind::TextNote, 2, "edge");
        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            true,
        );
        // No await occurs between the owner edge and this synchronous read, so
        // the retained watch task cannot be what makes the query current.
        let actual = subscriptions
            .query(std::slice::from_ref(&filter), ResolvedScope::default())
            .unwrap();
        assert_eq!(
            actual
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [local.id]
        );
        assert_eq!(
            publications.reads.load(Ordering::Relaxed),
            opening_reads + 1
        );
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [local.id]
        );
        assert_eq!(
            publications.reads.load(Ordering::Relaxed),
            opening_reads + 1
        );
    }

    #[tokio::test]
    async fn publication_progress_only_edge_skips_refilter_and_full_level_scan() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let local = event(&Keys::generate(), Kind::TextNote, 1, "retained");
        let records = [(local.id, record(local.clone()))].into_iter().collect();
        publications.replace(records, false);
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let watch = subscriptions
            .watch_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let live = watch.live();
        assert_eq!(
            live.snapshot().events.keys().copied().collect::<Vec<_>>(),
            [local.id]
        );
        let before = watch.core().level_metrics();
        let reads = publications.reads.load(Ordering::Relaxed);

        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            true,
        );
        watch.core().sync();
        assert_eq!(
            live.snapshot().events.keys().copied().collect::<Vec<_>>(),
            [local.id]
        );
        let after = watch.core().level_metrics();

        assert_eq!(publications.reads.load(Ordering::Relaxed), reads + 1);
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.full_record_visits, before.full_record_visits);
        assert_eq!(after.support_refilters, before.support_refilters);
    }

    #[tokio::test]
    async fn destination_only_edge_reduces_affected_events_without_refilter_or_full_scan() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let keys = Keys::generate();
        let relay = RelayUrl::parse("wss://selected.example").unwrap();
        let older = event(&keys, Kind::Metadata, 1, "relay version");
        let newer = event(&keys, Kind::Metadata, 2, "local version");
        owner
            .events
            .accept([older.clone()], Source::Relay(relay.clone()))[0]
            .as_ref()
            .unwrap();
        publications.replace(
            [(newer.id, record(newer.clone()))].into_iter().collect(),
            false,
        );
        publications.set_destinations(
            newer.id,
            BTreeSet::from([RelayUrl::parse("wss://other.example").unwrap()]),
        );
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let options = ResolvedScope::from(Scope {
            sources: Sources {
                relays: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let mut read = subscriptions
            .watch(Filter::new().kind(Kind::Metadata), options.clone())
            .unwrap();
        assert_eq!(
            read.live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [older.id]
        );
        let before = read.core().level_metrics();

        publications.set_destinations(newer.id, BTreeSet::from([relay]));
        read.core().sync();
        let current = read.live().snapshot();
        assert_eq!(
            current.events.keys().copied().collect::<Vec<_>>(),
            [newer.id]
        );
        assert_eq!(
            current.events[&newer.id].sources(),
            &BTreeSet::from([Source::Local])
        );
        let fresh = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata).author(keys.public_key())],
                options,
            )
            .unwrap();
        assert_eq!(
            fresh
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [newer.id]
        );
        let after = read.core().level_metrics();
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.support_refilters, before.support_refilters);
        assert_eq!(
            after.incremental_record_visits - before.incremental_record_visits,
            2
        );
        assert!(
            matches!(read.next().await, Some(Item::Event(record)) if record.event().id == newer.id)
        );
    }

    #[tokio::test]
    async fn publication_projection_unites_destinations_without_inventing_provenance() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let note = event(
            &Keys::generate(),
            Kind::TextNote,
            1,
            "same event, two intents",
        );
        let relays = [
            RelayUrl::parse("wss://one.example").unwrap(),
            RelayUrl::parse("wss://two.example").unwrap(),
        ];
        for relay in &relays {
            publications
                .publish(
                    note.clone(),
                    ResolvedScope::from(Scope {
                        sources: Sources {
                            exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                )
                .unwrap();
        }
        let level = PublicationOwner(publications.clone()).current();
        assert_eq!(level.records.len(), 1);
        assert_eq!(level.destinations[&note.id], BTreeSet::from(relays.clone()));
        assert_eq!(
            level.records[&note.id].sources(),
            &BTreeSet::from([Source::Local])
        );
        let actual = RelayUrl::parse("wss://three.example").unwrap();
        owner
            .events
            .accept([note.clone()], Source::Relay(actual.clone()))[0]
            .as_ref()
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        for relay in relays.into_iter().chain([actual]) {
            let records = subscriptions
                .query(
                    &[Filter::new().id(note.id)],
                    ResolvedScope::from(Scope {
                        sources: Sources {
                            relays: Some(false),
                            exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                )
                .unwrap();
            assert_eq!(records.len(), 1);
            assert_eq!(records[0].event().id, note.id);
        }
        publications.shutdown().await;
    }

    #[tokio::test]
    async fn an_older_publication_snapshot_cannot_overwrite_a_newer_revision() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications);
        let watch = subscriptions.watch_default(Filter::new()).unwrap();
        let current = event(&Keys::generate(), Kind::TextNote, 2, "newer");
        let stale = event(&Keys::generate(), Kind::TextNote, 1, "older");

        watch.core().apply_publications(PublicationLevel {
            revision: 2,
            destinations: OrdMap::new(),
            records: [(current.id, record(current.clone()))]
                .into_iter()
                .collect(),
        });
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [current.id]
        );

        watch.core().apply_publications(PublicationLevel {
            revision: 1,
            destinations: OrdMap::new(),
            records: [(stale.id, record(stale))].into_iter().collect(),
        });
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [current.id]
        );
    }

    #[tokio::test]
    async fn a_query_only_core_is_never_reused_as_a_retained_watch() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let filter = Filter::new().kind(Kind::TextNote);

        assert!(
            subscriptions
                .query(std::slice::from_ref(&filter), ResolvedScope::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(subscriptions.holder_count(), 0);

        let watch = subscriptions.watch_default(filter).unwrap();
        assert_eq!(subscriptions.holder_count(), 1);
        let local = event(&Keys::generate(), Kind::TextNote, 1, "live");
        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            true,
        );
        let live = watch.live();
        let mut changes = live.changes();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !live.snapshot().events.contains_key(&local.id) {
                changes.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn ephemeral_delivery_obeys_exclusive_sources() {
        let owner = test_events();
        let allowed = RelayUrl::parse("wss://allowed.example").unwrap();
        let rejected = RelayUrl::parse("wss://rejected.example").unwrap();
        let subscriptions = subscriptions(owner.events.clone());
        let mut subscription = subscriptions
            .watch(
                Filter::new().kind(Kind::Custom(20_001)),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        cache: Some(false),
                        exclusive_relays: Update::set(Some(BTreeSet::from([allowed.clone()]))),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();

        let rejected_event = event(&Keys::generate(), Kind::Custom(20_001), 1, "rejected");
        owner
            .events
            .accept([rejected_event], Source::Relay(rejected))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(50), subscription.next())
                .await
                .is_err()
        );

        let allowed_event = event(&Keys::generate(), Kind::Custom(20_001), 2, "allowed");
        owner
            .events
            .accept([allowed_event.clone()], Source::Relay(allowed))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), subscription.next())
                .await
                .unwrap(),
            Some(Item::Event(EventRecord::new(
                Arc::new(allowed_event),
                [Source::Relay(
                    RelayUrl::parse("wss://allowed.example").unwrap()
                )]
            )))
        );
    }

    #[tokio::test]
    async fn cache_free_source_admission_is_uniform_across_operations() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let relay = RelayUrl::parse("wss://exclusive.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "both");
        let malformed = Event::new(
            accepted.id,
            accepted.pubkey,
            accepted.created_at,
            accepted.kind,
            accepted.tags.clone(),
            accepted.content.clone(),
            Signature::from_byte_array([1; 64]),
        );
        let _publication = publications
            .publish(malformed, ResolvedScope::default())
            .unwrap();
        let filters = [Filter::new().kind(Kind::TextNote)];
        let options = ResolvedScope::from(Scope {
            sources: Sources {
                cache: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let watch = subscriptions
            .watch(filters.to_vec(), options.clone())
            .unwrap();
        let subscribe = subscriptions
            .subscribe(filters.to_vec(), options.clone())
            .unwrap();

        assert!(
            subscriptions
                .query(&filters, options.clone())
                .unwrap()
                .is_empty()
        );
        assert_eq!(subscriptions.count(&filters, options.clone()).unwrap(), 0);
        assert!(watch.live().snapshot().events.is_empty());
        assert!(subscribe.live().snapshot().events.is_empty());
        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();

        let query = subscriptions.query(&filters, options.clone()).unwrap();
        assert_eq!(query.len(), 1);
        assert_eq!(
            query[0].sources(),
            &BTreeSet::from([Source::Local, Source::Relay(relay)])
        );
        assert_eq!(subscriptions.count(&filters, options.clone()).unwrap(), 1);
        assert_eq!(watch.live().snapshot().events.len(), 1);
        assert_eq!(subscribe.live().snapshot().events.len(), 1);
    }

    #[tokio::test]
    async fn active_watch_delivers_equal_id_source_enrichment() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let relay = RelayUrl::parse("wss://enrichment.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "enriched");
        let _publication = publications
            .publish(invalid_signature(&accepted), ResolvedScope::default())
            .unwrap();
        let mut watch = subscriptions
            .watch_default(Filter::new().id(accepted.id))
            .unwrap();
        assert!(
            matches!(watch.next().await, Some(Item::Event(record)) if record.sources() == &BTreeSet::from([Source::Local]))
        );

        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();

        let enriched = tokio::time::timeout(Duration::from_secs(1), watch.next())
            .await
            .unwrap();
        assert!(
            matches!(enriched, Some(Item::Event(record)) if record.event().id == accepted.id
                && record.sources() == &BTreeSet::from([Source::Local, Source::Relay(relay)]))
        );
    }

    #[tokio::test]
    async fn retained_expiration_uses_one_deadline_and_emits_one_removal() {
        let owner = test_events();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let (subscriptions, publications) =
            subscriptions_with_clock(owner.events.clone(), clock.clone());
        let expiring = EventBuilder::new(Kind::TextNote, "expires")
            .tags([Tag::expiration(Timestamp::from_secs(101))])
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap();
        let _publication = publications
            .publish(expiring.clone(), ResolvedScope::default())
            .unwrap();
        let filter = Filter::new().id(expiring.id);
        let mut watch = subscriptions.watch_default(filter.clone()).unwrap();
        let mut subscribe = subscriptions.subscribe_default(filter.clone()).unwrap();
        assert!(
            matches!(watch.next().await, Some(Item::Event(record)) if record.event().id == expiring.id)
        );
        assert!(
            matches!(subscribe.next().await, Some(Item::Event(record)) if record.event().id == expiring.id)
        );

        clock.set(Timestamp::from_secs(101));
        tokio::task::yield_now().await;
        assert_eq!(watch.live().snapshot().events.len(), 1);
        clock.set(Timestamp::from_secs(102));
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), watch.next())
                .await
                .unwrap(),
            Some(Item::Removed(expiring.id))
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), subscribe.next())
                .await
                .unwrap(),
            Some(Item::Removed(expiring.id))
        );
        assert!(
            subscriptions
                .query(std::slice::from_ref(&filter), ResolvedScope::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            subscriptions
                .count(std::slice::from_ref(&filter), ResolvedScope::default())
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn cache_free_support_hides_deleted_and_replaced_publications() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let alice = Keys::generate();

        let note = event(&alice, Kind::TextNote, 1, "deleted");
        accept(&owner.events, note.clone());
        let unrelated = event(&Keys::generate(), Kind::TextNote, 1, "caller history");
        accept(&owner.events, unrelated);
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(note.id))
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&alice)
            .unwrap();
        accept(&owner.events, deletion);
        let _note_publication = publications
            .publish(invalid_signature(&note), ResolvedScope::default())
            .unwrap();

        let old = event(&alice, Kind::Metadata, 3, "old");
        let winner = event(&alice, Kind::Metadata, 4, "winner");
        accept(&owner.events, winner);
        let _old_publication = publications
            .publish(invalid_signature(&old), ResolvedScope::default())
            .unwrap();

        let options = ResolvedScope::from(Scope {
            sources: Sources {
                cache: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        assert!(
            subscriptions
                .query(
                    &[
                        Filter::new().kind(Kind::TextNote),
                        Filter::new().kind(Kind::Metadata),
                    ],
                    options,
                )
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn cache_free_query_still_reads_a_retained_publication() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let local = event(&Keys::generate(), Kind::TextNote, 1, "retained local");
        let _local = publications
            .publish(invalid_signature(&local), ResolvedScope::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications);

        let actual = subscriptions
            .query(
                &[Filter::new().id(local.id)],
                ResolvedScope::from(Scope {
                    sources: Sources {
                        cache: Some(false),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].event().id, local.id);
    }

    #[tokio::test]
    async fn cache_free_filter_expansion_skips_caller_history_while_publication_support_grows() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let alice = Keys::generate();
        let bob = Keys::generate();
        let historical_note = event(&bob, Kind::TextNote, 1, "must not backfill");
        let old_profile = event(&bob, Kind::Metadata, 2, "queued loser");
        let winning_profile = event(&bob, Kind::Metadata, 3, "support winner");
        accept(&owner.events, historical_note);
        accept(&owner.events, winning_profile);
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let request = Request::new([
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
            LiveFilter::from(Filter::new().kind(Kind::Metadata).author(bob.public_key())),
        ]);
        let watch = Subscriptions::new(owner.events.clone(), publications.clone())
            .watch(
                request,
                ResolvedScope::from(Scope {
                    sources: Sources {
                        cache: Some(false),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();
        assert!(watch.live().snapshot().events.is_empty());

        let _old_profile = publications
            .publish(invalid_signature(&old_profile), ResolvedScope::default())
            .unwrap();
        assert!(
            watch.live().snapshot().events.is_empty(),
            "accepted support must hide the queued coordinate loser"
        );
        authors.set(BTreeSet::from([bob.public_key()])).unwrap();
        assert!(
            watch.live().snapshot().events.is_empty(),
            "expanding a cache-free caller filter must not backfill accepted history"
        );
        assert!(watch.live().snapshot().error.is_none());

        let future_note = event(&bob, Kind::TextNote, 4, "future live note");
        accept(&owner.events, future_note.clone());
        let snapshot = watch.live().snapshot();
        assert!(snapshot.error.is_none());
        assert_eq!(
            snapshot.events.keys().copied().collect::<Vec<_>>(),
            [future_note.id],
            "the expanded cache-free filter must admit future matches without backfilling history"
        );
    }

    #[tokio::test]
    async fn queued_deletion_and_replacement_reduce_before_limits() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let alice = Keys::generate();
        let older = event(&alice, Kind::TextNote, 1, "older");
        let newer = event(&alice, Kind::TextNote, 2, "newer");
        accept(&owner.events, older.clone());
        accept(&owner.events, newer.clone());
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(newer.id))
            .custom_created_at(Timestamp::from_secs(3))
            .finalize(&alice)
            .unwrap();
        let _deletion = publications
            .publish(invalid_signature(&deletion), ResolvedScope::default())
            .unwrap();

        let notes = subscriptions
            .query(
                &[Filter::new().kind(Kind::TextNote).limit(1)],
                ResolvedScope::default(),
            )
            .unwrap();
        assert_eq!(
            notes
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [older.id]
        );

        let old_profile = event(&alice, Kind::Metadata, 4, "old profile");
        let local_profile = event(&alice, Kind::Metadata, 5, "local profile");
        accept(&owner.events, old_profile);
        let _replacement = publications
            .publish(invalid_signature(&local_profile), ResolvedScope::default())
            .unwrap();
        let profiles = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata).limit(1)],
                ResolvedScope::default(),
            )
            .unwrap();
        assert_eq!(
            profiles
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [local_profile.id]
        );
    }

    #[tokio::test]
    async fn retained_ephemeral_publication_is_current() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let ephemeral = event(&Keys::generate(), Kind::Custom(20_001), 1, "retained");
        assert!(ephemeral.kind.is_ephemeral());
        let _publication = publications
            .publish(ephemeral.clone(), ResolvedScope::default())
            .unwrap();

        let records = subscriptions
            .query(&[Filter::new().id(ephemeral.id)], ResolvedScope::default())
            .unwrap();
        assert_eq!(
            records
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [ephemeral.id]
        );
        assert_eq!(
            subscriptions
                .count(&[Filter::new().id(ephemeral.id)], ResolvedScope::default(),)
                .unwrap(),
            1
        );
        assert!(
            subscriptions
                .watch_default(Filter::new().id(ephemeral.id))
                .unwrap()
                .live()
                .snapshot()
                .events
                .contains_key(&ephemeral.id)
        );
        assert!(
            subscriptions
                .subscribe_default(Filter::new().id(ephemeral.id))
                .unwrap()
                .live()
                .snapshot()
                .events
                .contains_key(&ephemeral.id)
        );
    }

    #[tokio::test]
    async fn duplicate_failed_and_stopped_publications_keep_one_current_winner() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let alice = Keys::generate();
        let old = event(&alice, Kind::Metadata, 1, "old");
        let local = event(&alice, Kind::Metadata, 2, "local");
        accept(&owner.events, old);
        let malformed = invalid_signature(&local);
        let first = publications
            .publish(malformed.clone(), ResolvedScope::default())
            .unwrap();
        let second = publications
            .publish(malformed, ResolvedScope::default())
            .unwrap();
        first.stop().unwrap();
        second.stop().unwrap();

        let records = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata)],
                ResolvedScope::default(),
            )
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].event().id, local.id);
    }

    #[tokio::test]
    async fn sharing_is_scoped_to_the_events_and_publications_owner_pair() {
        let owner = test_events();
        let first_publications = test_publications(&owner.events);
        let first_owner = Subscriptions::new(owner.events.clone(), first_publications);
        let first = first_owner.watch_default(Filter::new()).unwrap();
        let shared = first_owner.watch_default(Filter::new()).unwrap();
        assert!(Arc::ptr_eq(first.core(), shared.core()));

        let second_publications = test_publications(&owner.events);
        let second_owner = Subscriptions::new(owner.events.clone(), second_publications);
        let separate = second_owner.watch_default(Filter::new()).unwrap();
        assert!(!Arc::ptr_eq(first.core(), separate.core()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn forty_gap_free_openings_cover_exact_coordinate_and_deletion_support_races() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let cases: Vec<_> = (0_u64..80)
            .map(|index| {
                let keys = Keys::generate();
                let base = index * 10 + 1;
                let exact = event(&keys, Kind::TextNote, base, "exact collision");
                let coordinate_old = event(&keys, Kind::Metadata, base + 1, "old coordinate");
                let coordinate_new = event(&keys, Kind::Metadata, base + 2, "new coordinate");
                let deleted = event(&keys, Kind::TextNote, base + 3, "deleted publication");
                let deletion = EventBuilder::new(Kind::EventDeletion, "")
                    .tag(Tag::event(deleted.id))
                    .custom_created_at(Timestamp::from_secs(base + 4))
                    .finalize(&keys)
                    .unwrap();
                (exact, coordinate_old, coordinate_new, deleted, deletion)
            })
            .collect();
        let expected: BTreeSet<_> = cases
            .iter()
            .flat_map(|(exact, _, coordinate_new, _, _)| [exact.id, coordinate_new.id])
            .collect();
        let writer_events = owner.events.clone();
        let writer_publications = publications.clone();
        let writer = std::thread::spawn(move || {
            let mut retained = Vec::new();
            for (index, (exact, old, new, deleted, deletion)) in cases.into_iter().enumerate() {
                if index % 2 == 0 {
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&exact), ResolvedScope::default())
                            .unwrap(),
                    );
                    accept(&writer_events, exact);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&old), ResolvedScope::default())
                            .unwrap(),
                    );
                    accept(&writer_events, new);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&deleted), ResolvedScope::default())
                            .unwrap(),
                    );
                    accept(&writer_events, deletion);
                } else {
                    accept(&writer_events, exact.clone());
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&exact), ResolvedScope::default())
                            .unwrap(),
                    );
                    accept(&writer_events, new);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&old), ResolvedScope::default())
                            .unwrap(),
                    );
                    accept(&writer_events, deletion);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&deleted), ResolvedScope::default())
                            .unwrap(),
                    );
                }
                std::thread::yield_now();
            }
            retained
        });

        let observations: Vec<_> = (0..40)
            .map(|_| {
                subscriptions
                    .watch(
                        vec![
                            Filter::new().kind(Kind::TextNote),
                            Filter::new().kind(Kind::Metadata),
                        ],
                        ResolvedScope::from(Scope {
                            account: Update::set(Some(Keys::generate().public_key())),
                            ..Default::default()
                        }),
                    )
                    .unwrap()
            })
            .collect();
        let retained = writer.join().unwrap();

        for observation in observations {
            let live = observation.live();
            let mut changes = live.changes();
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let actual: BTreeSet<_> = live.snapshot().events.keys().copied().collect();
                    if actual == expected {
                        break;
                    }
                    changes.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
        }
        assert_eq!(retained.len(), 240);
    }

    #[tokio::test]
    async fn ten_thousand_results_recompute_one_id_and_clone_in_constant_time() {
        let owner = test_events();
        let publications = test_publications(&owner.events);
        let keys = Keys::generate();
        for base in (0_u64..10_000).step_by(30) {
            for index in base..(base + 30).min(10_000) {
                accept(
                    &owner.events,
                    event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
                );
            }
        }
        let retained = event(&Keys::generate(), Kind::Metadata, 20_000, "retained");
        let _retained = publications
            .publish(invalid_signature(&retained), ResolvedScope::default())
            .unwrap();
        let subscription = Subscriptions::new(owner.events.clone(), publications)
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert_eq!(subscription.live().snapshot().events.len(), 10_000);
        let before = subscription.core().level_metrics();

        accept(
            &owner.events,
            event(&Keys::generate(), Kind::TextNote, 20_000, "one change"),
        );
        assert_eq!(subscription.live().snapshot().events.len(), 10_001);
        let after = subscription.core().level_metrics();
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.full_record_visits, before.full_record_visits);
        assert_eq!(after.drained_added - before.drained_added, 1);
        assert_eq!(after.drained_removed, before.drained_removed);
        assert!(after.incremental_record_visits - before.incremental_record_visits <= 2);

        let first = subscription.live().snapshot();
        let second = subscription.live().snapshot();
        assert!(OrdMap::ptr_eq(&first.events, &second.events));
    }

    #[tokio::test]
    async fn repeated_results_share_the_persistent_event_map() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "cached");
        accept(&owner.events, note);
        let subscription = subscriptions(owner.events.clone())
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let first = subscription.live().snapshot();
        let second = subscription.live().snapshot();
        assert!(OrdMap::ptr_eq(&first.events, &second.events));
    }

    #[tokio::test]
    async fn unchanged_reads_skip_request_materialization() {
        let owner = test_events();
        let subscription = subscriptions(owner.events.clone())
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert_eq!(
            subscription.core().level_metrics().request_materializations,
            1
        );
        for _ in 0..100 {
            let _ = subscription.live().snapshot();
        }
        assert_eq!(
            subscription.core().level_metrics().request_materializations,
            1
        );
    }

    #[tokio::test]
    async fn a_reader_reuses_one_changes_cursor_for_one_thousand_items() {
        let owner = test_events();
        let keys = Keys::generate();
        for index in 0_u64..1_000 {
            accept(
                &owner.events,
                event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
            );
        }
        let mut subscription = subscriptions(owner.events.clone())
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        for _ in 0..1_000 {
            assert!(matches!(subscription.next().await, Some(Item::Event(_))));
        }
        assert_eq!(subscription.core().level_metrics().derived_wakes, 1);
    }

    #[tokio::test]
    async fn flat_map_empties_its_unread_index() {
        let owner = test_events();
        let keys = Keys::generate();
        for index in 0_u64..1_000 {
            accept(
                &owner.events,
                event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
            );
        }
        let subscription = subscriptions(owner.events.clone())
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let core = Arc::clone(subscription.core());
        let mapped = subscription.flat_map(|matched| [matched.event().id]);
        assert_eq!(mapped.snapshot().len(), 1_000);
        let state = core.lock();
        let reader = state.readers.values().next().expect("flat-map reader");
        assert_eq!(reader.queue.len, 0);
        assert!(reader.queue.unread.is_empty());
    }

    #[tokio::test]
    async fn ongoing_production_index_matches_oracle_for_add_remove_limit_source_replace_and_expiry()
     {
        let owner = test_events();
        let allowed = RelayUrl::parse("wss://allowed-index.example").unwrap();
        let rejected = RelayUrl::parse("wss://rejected-index.example").unwrap();
        let allowed_source = Source::Relay(allowed.clone());
        let sources = BTreeSet::from([allowed_source.clone()]);
        let keys = Keys::generate();
        for index in 1..=50 {
            let note = event(&Keys::generate(), Kind::TextNote, index, "seed");
            assert!(matches!(
                owner.events.accept([note], allowed_source.clone())[..],
                [Ok(())]
            ));
        }

        let expiration = Timestamp::now().as_secs().saturating_add(1_000);
        let clock = ManualClock::new(Timestamp::from_secs(expiration - 1));
        let (subscriptions, publications) =
            subscriptions_with_clock(owner.events.clone(), clock.clone());
        let target = event(&keys, Kind::TextNote, 1_000, "deleted after opening");
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(target.id))
            .custom_created_at(Timestamp::from_secs(1_001))
            .finalize(&keys)
            .unwrap();
        let old_profile = event(&keys, Kind::Metadata, 60, "retained old profile");
        let expiring = EventBuilder::new(Kind::TextNote, "expiring")
            .tag(Tag::expiration(Timestamp::from_secs(expiration)))
            .custom_created_at(Timestamp::from_secs(expiration - 10))
            .finalize(&Keys::generate())
            .unwrap();
        let mut retained = Vec::new();
        for local in [&deletion, &old_profile, &expiring] {
            retained.push(
                publications
                    .publish(invalid_signature(local), ResolvedScope::default())
                    .unwrap(),
            );
        }
        for accepted in [&old_profile, &expiring] {
            assert!(matches!(
                owner
                    .events
                    .accept([accepted.clone()], allowed_source.clone())[..],
                [Ok(())]
            ));
        }

        let filters = [
            Filter::new().kind(Kind::TextNote).limit(2),
            Filter::new().kind(Kind::Metadata),
        ];
        let options = ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([allowed.clone()]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let subscription = subscriptions.subscribe(filters.to_vec(), options).unwrap();
        let core = subscription.core();
        let assert_reference = || {
            core.sync();
            let state = core.lock();
            assert_eq!(
                state.shown,
                one_level_reference(
                    &state.caller_watch.drain().current,
                    &state.support_watch.drain().current,
                    &state.publications.records,
                    &state.applied.filters,
                    Some(&sources),
                    clock.now(),
                ),
                "production incremental state diverged from the independent oracle"
            );
        };
        assert_reference();
        let before = core.level_metrics();

        assert!(matches!(
            owner
                .events
                .accept([target.clone()], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();
        assert!(matches!(
            owner.events.accept([deletion], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();

        let new_profile = event(&keys, Kind::Metadata, 70, "accepted new profile");
        assert!(matches!(
            owner
                .events
                .accept([new_profile.clone()], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();
        let older_late = event(&keys, Kind::Metadata, 65, "accepted late old profile");
        assert!(matches!(
            owner.events.accept([older_late], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();

        for timestamp in [1_002, 1_003] {
            let note = event(
                &Keys::generate(),
                Kind::TextNote,
                timestamp,
                "limit displacement",
            );
            assert!(matches!(
                owner.events.accept([note], allowed_source.clone())[..],
                [Ok(())]
            ));
            assert_reference();
        }
        let wrong_source = event(&Keys::generate(), Kind::TextNote, 2_000, "wrong source");
        assert!(matches!(
            owner.events.accept([wrong_source], Source::Relay(rejected))[..],
            [Ok(())]
        ));
        assert_reference();

        clock.set(Timestamp::from_secs(expiration + 1));
        assert_reference();
        let after = core.level_metrics();
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.full_record_visits, before.full_record_visits);
        assert!(after.drained_added > before.drained_added);
        assert!(after.drained_removed >= before.drained_removed + 2);
        assert!(after.expired_records > before.expired_records);
        assert!(
            after.incremental_record_visits - before.incremental_record_visits < 40,
            "incremental work must stay bounded by affected groups, not the 50-record corpus"
        );
        assert_eq!(retained.len(), 3);
    }

    #[tokio::test]
    #[ignore = "release-only secondary benchmark"]
    async fn subscription_bench() {
        fn percentile(mut samples: Vec<Duration>, percent: usize) -> Duration {
            samples.sort_unstable();
            samples[(samples.len() - 1) * percent / 100]
        }

        let owner = test_events();
        let keys = Keys::generate();
        for index in 0_u64..10_000 {
            accept(
                &owner.events,
                event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
            );
        }
        let subscription = subscriptions(owner.events.clone())
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let core = subscription.core();
        assert_eq!(core.results().events.len(), 10_000);

        let (caller, support, publications, filters) = {
            let state = core.lock();
            (
                state.caller_watch.drain().current,
                state.support_watch.drain().current,
                state.publications.records.clone(),
                state.applied.filters.clone(),
            )
        };
        let before: Vec<_> = (0..100)
            .map(|_| {
                let started = std::time::Instant::now();
                assert_eq!(
                    one_level_reference(
                        &caller,
                        &support,
                        &publications,
                        &filters,
                        None,
                        SystemClock.now(),
                    )
                    .len(),
                    10_000
                );
                started.elapsed()
            })
            .collect();

        let mut updates = Vec::new();
        for index in 10_000..10_100 {
            accept(
                &owner.events,
                event(&Keys::generate(), Kind::TextNote, index, "update"),
            );
            let started = std::time::Instant::now();
            let _ = core.results();
            updates.push(started.elapsed());
        }

        let reads: Vec<_> = (0..10_000)
            .map(|_| {
                let started = std::time::Instant::now();
                let _ = core.results();
                started.elapsed()
            })
            .collect();
        let before_p50 = percentile(before, 50);
        let update_p99 = percentile(updates, 99);
        let read_p99 = percentile(reads, 99);
        eprintln!(
            "subscription one_level_reference p50={before_p50:?}, incremental update p99={update_p99:?}, results read p99={read_p99:?}"
        );
        assert!(
            update_p99 <= Duration::from_micros(50),
            "subscription update p99 {update_p99:?} exceeds 50 us"
        );
        assert!(
            read_p99 <= Duration::from_micros(1),
            "results read p99 {read_p99:?} exceeds 1 us"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn request_refilter_holds_only_its_core_lock() {
        let path = std::env::temp_dir().join(format!(
            "fava-subscriptions-gated-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        let gate = Arc::new(QueryGate::default());
        let events = Events::new(GatedStore {
            inner: SqliteEventStore::create(&path, Default::default()).unwrap(),
            gate: Arc::clone(&gate),
        });
        let alice = Keys::generate();
        let bob = Keys::generate();
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let subscriptions = subscriptions(events.clone());
        let subscription = subscriptions
            .subscribe_default(LiveFilter::from(Filter::new()).authors(authors.live()))
            .unwrap();
        let results = subscription.live();

        gate.arm();
        authors.set(BTreeSet::from([bob.public_key()])).unwrap();
        let first_results = results.clone();
        let first = std::thread::spawn(move || first_results.snapshot());
        gate.wait_until_entered();

        let second_results = results.clone();
        let (second_done, second_waiting) = std_mpsc::channel();
        let second = std::thread::spawn(move || {
            let snapshot = second_results.snapshot();
            second_done.send(()).unwrap();
            snapshot
        });
        assert!(
            second_waiting
                .recv_timeout(Duration::from_millis(50))
                .is_err()
        );

        let unrelated = event(&Keys::generate(), Kind::TextNote, 5, "unrelated");
        let accepting = events.clone();
        let (accepted, accepted_waiting) = std_mpsc::channel();
        let accept_thread = std::thread::spawn(move || {
            let result = accepting.accept([unrelated], Source::Local);
            accepted.send(result).unwrap();
        });
        let accepted = accepted_waiting
            .recv_timeout(Duration::from_secs(1))
            .expect("an unrelated accept waited on the Core");
        assert!(matches!(accepted[..], [Ok(())]));

        gate.release();
        first.join().unwrap();
        second.join().unwrap();
        accept_thread.join().unwrap();
        subscriptions.shutdown().await;
        events.shutdown();
        cleanup(&path);
    }

    #[tokio::test]
    async fn identical_requests_share_and_open_live_inputs_do_not() {
        let owner = test_events();
        let subscriptions = subscriptions(owner.events.clone());
        let fixed = Filter::new().kind(Kind::TextNote);
        let first = subscriptions.subscribe_default(fixed.clone()).unwrap();
        let second = subscriptions.subscribe_default(fixed).unwrap();
        assert!(Arc::ptr_eq(first.core(), second.core()));
        assert_eq!(
            subscriptions
                .test_metrics
                .watches_opened
                .load(Ordering::Relaxed),
            1
        );

        let alice = Keys::generate().public_key();
        let left = Value::new(BTreeSet::from([alice]));
        let right = Value::new(BTreeSet::from([alice]));
        let left = subscriptions
            .subscribe_default(LiveFilter::from(Filter::new()).authors(left.live()))
            .unwrap();
        let right = subscriptions
            .subscribe_default(LiveFilter::from(Filter::new()).authors(right.live()))
            .unwrap();
        assert!(!Arc::ptr_eq(left.core(), right.core()));
        assert_eq!(
            subscriptions
                .test_metrics
                .watches_opened
                .load(Ordering::Relaxed),
            3
        );
    }

    #[tokio::test]
    async fn equal_open_values_do_not_share_or_change_each_other() {
        let owner = test_events();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_note = event(&alice, Kind::TextNote, 1, "alice");
        let bob_note = event(&bob, Kind::TextNote, 2, "bob");
        accept(&owner.events, alice_note.clone());
        accept(&owner.events, bob_note.clone());
        let left = Value::new(BTreeSet::from([alice.public_key()]));
        let right = Value::new(BTreeSet::from([alice.public_key()]));
        let subscriptions = subscriptions(owner.events.clone());
        let left_subscription = subscriptions
            .subscribe_default(LiveFilter::from(Filter::new()).authors(left.live()))
            .unwrap();
        let right_subscription = subscriptions
            .subscribe_default(LiveFilter::from(Filter::new()).authors(right.live()))
            .unwrap();
        assert!(!Arc::ptr_eq(
            left_subscription.core(),
            right_subscription.core()
        ));

        left.set(BTreeSet::from([bob.public_key()])).unwrap();
        assert_eq!(
            left_subscription
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [bob_note.id]
        );
        assert_eq!(
            right_subscription
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [alice_note.id]
        );
    }

    #[tokio::test]
    async fn subscription_context_participates_in_sharing() {
        let owner = test_events();
        let base = subscriptions(owner.events.clone());
        let relay = RelayUrl::parse("wss://sharing.example").unwrap();
        let options = ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let clone_a = base
            .subscribe(Request::new([Filter::new()]), options.clone())
            .unwrap();
        let clone_b = base
            .subscribe(Request::new([Filter::new()]), options.clone())
            .unwrap();
        assert!(Arc::ptr_eq(clone_a.core(), clone_b.core()));

        let other_options = {
            let mut scope = options.clone();
            scope.apply(&Scope {
                account: Update::set(Some(Keys::generate().public_key())),
                ..Default::default()
            });
            scope
        };
        let other = base
            .subscribe(Request::new([Filter::new()]), other_options)
            .unwrap();
        assert!(!Arc::ptr_eq(clone_a.core(), other.core()));

        let fixed_a = base
            .subscribe(Request::new([Filter::new()]), options.clone())
            .unwrap();
        let fixed_b = base
            .subscribe(Request::new([Filter::new()]), options)
            .unwrap();
        assert!(Arc::ptr_eq(fixed_a.core(), fixed_b.core()));

        let reference = Nip19Event::new(id(42));
        let referenced = base
            .subscribe_default(Request::new([Filter::new()]).event_references([reference]))
            .unwrap();
        let unreferenced = base.subscribe_default(Filter::new()).unwrap();
        assert!(!Arc::ptr_eq(referenced.core(), unreferenced.core()));
    }

    #[tokio::test]
    async fn sharing_seeds_each_reader_without_changing_an_existing_reader() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "cached");
        accept(&owner.events, note.clone());
        let subscriptions = subscriptions(owner.events.clone());
        let mut first = subscriptions
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert!(matches!(first.next().await, Some(Item::Event(_))));
        let first_reader = first.reader.as_ref().unwrap().id;
        assert_eq!(first.core().lock().readers[&first_reader].queue.len, 0);

        let mut second = subscriptions
            .subscribe_default(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert!(Arc::ptr_eq(first.core(), second.core()));
        assert_eq!(second.next().await, Some(Item::Event(record(note))));
        assert_eq!(first.core().lock().readers[&first_reader].queue.len, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn k_identical_subscriptions_apply_one_change_once() {
        for count in [1_usize, 100, 10_000] {
            let owner = test_events();
            let subscriptions = subscriptions(owner.events.clone());
            let mut opened: Vec<_> = (0..count)
                .map(|_| {
                    subscriptions
                        .subscribe_default(Filter::new().kind(Kind::TextNote))
                        .unwrap()
                })
                .collect();
            let core = Arc::clone(opened[0].core());
            let mut readers = tokio::task::JoinSet::new();
            for mut subscription in opened.drain(..) {
                readers.spawn(async move { subscription.next().await });
            }
            while core.lock().readers.len() != count {
                tokio::task::yield_now().await;
            }
            let before = core.level_metrics();
            let note = event(&Keys::generate(), Kind::TextNote, 1, "shared");
            let id = note.id;
            accept(&owner.events, note);
            while let Some(result) = readers.join_next().await {
                assert_eq!(
                    result.unwrap(),
                    Some(Item::Event(core.results().events[&id].clone()))
                );
            }
            let after = core.level_metrics();
            assert_eq!(
                subscriptions
                    .test_metrics
                    .watches_opened
                    .load(Ordering::Relaxed),
                1,
                "k={count}"
            );
            assert_eq!(
                after.syncs_with_changes - before.syncs_with_changes,
                1,
                "k={count}"
            );
            assert_eq!(
                after.reader_pushes - before.reader_pushes,
                count as u64,
                "k={count}"
            );
        }
    }

    #[test]
    fn equal_contexts_match_but_event_references_do_not() {
        let relay = RelayUrl::parse("wss://same.example").unwrap();
        let left = Request::new([Filter::new()]);
        let right = Request::new([Filter::new()]);
        let options = ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(left.key(&options), right.key(&options));
        assert!(left.same_live_inputs(&right));

        let referenced = right
            .clone()
            .event_references([Nip19Event::new(EventId::from_byte_array([0; 32]))]);
        assert_ne!(right.key(&options), referenced.key(&options));
    }

    fn relay_backed(events: &Events) -> (Subscriptions, fava_relay::channel_transport::Control) {
        let (transport, control) = ChannelTransport::new();
        let relay_events = events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        (
            subscriptions(events.clone()).with_relays(None, pool),
            control,
        )
    }

    fn explicit(relay: &RelayUrl) -> ResolvedScope {
        ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                ..Default::default()
            },
            ..Default::default()
        })
    }

    async fn wait_until(mut check: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while !check() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("condition never held");
    }

    #[tokio::test]
    async fn results_never_read_the_reported_view() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://stale.example").unwrap();
        let (subscriptions, _control) = relay_backed(&owner.events);
        let subscription = subscriptions
            .subscribe(
                Request::new([Filter::new().kind(Kind::TextNote)]),
                explicit(&relay),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| core.results().relays.contains_key(&relay)).await;
        let before = core.results();
        {
            let mut state = core.lock();
            state.reported.clear();
            state.reported.insert(
                RelayUrl::parse("wss://never-asked.example").unwrap(),
                RelayReply::default(),
            );
            state
                .reported_closed
                .insert((relay.clone(), Filter::new().kind(Kind::Metadata)));
        }
        assert_eq!(core.results().relays, before.relays);
        assert_eq!(core.results().eose, before.eose);
    }

    /// A read never shows a relay's EOSE without the events the relay sent before it (A8),
    /// however the network task interleaves with the read.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn results_never_show_eose_ahead_of_the_events_before_it() {
        use fava_relay::{InboundFrame, OutboundFrame};

        let owner = test_events();
        let relay = RelayUrl::parse("wss://eose-order.example").unwrap();
        let (subscriptions, mut control) = relay_backed(&owner.events);
        // Holds the connection open across rounds; its kind is one no round reads.
        let _keeper = subscriptions
            .subscribe(
                Request::new([Filter::new().kind(Kind::Metadata)]),
                explicit(&relay),
            )
            .unwrap();
        let mut connection = None;
        for round in 0_u64..300 {
            let author = Keys::generate();
            let subscription = subscriptions
                .subscribe(
                    Request::new([Filter::new()
                        .kind(Kind::TextNote)
                        .author(author.public_key())]),
                    explicit(&relay),
                )
                .unwrap();
            let core = Arc::clone(subscription.core());
            if connection.is_none() {
                connection = Some(
                    tokio::time::timeout(Duration::from_secs(5), control.connects.recv())
                        .await
                        .expect("no connect")
                        .expect("transport closed")
                        .succeed(),
                );
            }
            let connection = connection.as_mut().unwrap();
            let id = loop {
                let write = tokio::time::timeout(Duration::from_secs(5), connection.writes.recv())
                    .await
                    .expect("no REQ written")
                    .expect("connection closed");
                let frame = write.frame.clone();
                write.complete();
                if let OutboundFrame::Req {
                    subscription_id,
                    filters,
                } = frame
                    && filters.iter().any(|filter| {
                        filter
                            .authors
                            .as_ref()
                            .is_some_and(|authors| authors.contains(&author.public_key()))
                    })
                {
                    break subscription_id;
                }
            };
            let sent: Vec<Event> = (0..5)
                .map(|index| event(&author, Kind::TextNote, round * 10 + index, "note"))
                .collect();
            let reader = {
                let core = Arc::clone(&core);
                let relay = relay.clone();
                let expected = sent.len();
                std::thread::spawn(move || {
                    let deadline = std::time::Instant::now() + Duration::from_secs(5);
                    while std::time::Instant::now() < deadline {
                        let results = core.results();
                        if results.relays.get(&relay).is_some_and(|reply| reply.eosed) {
                            return results.events.len() == expected;
                        }
                    }
                    false
                })
            };
            for event in &sent {
                connection
                    .incoming
                    .send(Ok(InboundFrame::Event {
                        subscription_id: id.clone(),
                        event: event.clone(),
                    }))
                    .await
                    .unwrap();
            }
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: id,
                }))
                .await
                .unwrap();
            assert!(
                reader.join().unwrap(),
                "round {round}: a read showed EOSE before the events sent ahead of it"
            );
            drop(subscription);
        }
    }

    #[tokio::test]
    async fn dropping_the_last_holder_releases_every_req_at_once() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://release.example").unwrap();
        let (subscriptions, _control) = relay_backed(&owner.events);
        let subscription = subscriptions
            .subscribe(
                Request::new([Filter::new().kind(Kind::TextNote)]),
                explicit(&relay),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| !core.lock().held.reqs.is_empty()).await;
        drop(subscription);
        // No await: release must not depend on the network task running again.
        let state = core.lock();
        assert!(state.held.reqs.is_empty());
        assert!(state.held.route.is_none());
    }

    struct FixedRouter(RelayUrl);

    struct FixedWork(RelayUrl, RouteRequest);

    impl fava_routing::Router for FixedRouter {
        fn open(&self, request: &RouteRequest) -> Box<dyn fava_routing::RouterWork> {
            Box::new(FixedWork(self.0.clone(), request.clone()))
        }
    }

    impl fava_routing::RouterWork for FixedWork {
        fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
            let filters = self
                .1
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default();
            fava_routing::RouterObservation {
                destinations: vec![fava_routing::Destination {
                    relay: self.0.clone(),
                    filters,
                    covers: BTreeSet::new(),
                }],
                finished: true,
            }
        }
    }

    #[tokio::test]
    async fn dropping_the_last_holder_releases_the_route_registration_at_once() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://routed-release.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let relay_events = owner.events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        let routing = Routing::new();
        routing.install(fava_routing::Routers::new().with(FixedRouter(relay.clone())));
        let subscriptions = subscriptions(owner.events.clone()).with_relays(Some(routing), pool);
        let subscription = subscriptions
            .subscribe_default(
                Filter::new()
                    .kind(Kind::TextNote)
                    .author(Keys::generate().public_key()),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| !core.lock().held.reqs.is_empty()).await;
        let weak = core.lock().held.route.as_ref().expect("routed").downgrade();
        assert!(weak.upgrade().is_some());
        drop(subscription);
        // No await: the network task must not be what releases the route.
        assert!(
            weak.upgrade().is_none(),
            "the route registration outlived the last holder"
        );
        assert!(core.lock().held.reqs.is_empty());
    }

    #[tokio::test]
    async fn a_route_replaced_by_a_request_change_is_released_with_the_last_holder() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://routed-replace.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let relay_events = owner.events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        let routing = Routing::new();
        routing.install(fava_routing::Routers::new().with(FixedRouter(relay.clone())));
        let subscriptions = subscriptions(owner.events.clone()).with_relays(Some(routing), pool);
        let (alice, bob) = (Keys::generate().public_key(), Keys::generate().public_key());
        let authors = Value::new(BTreeSet::from([alice]));
        let subscription = subscriptions
            .subscribe_default(
                LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| core.lock().held.route.is_some()).await;
        let old = core.lock().held.route.as_ref().unwrap().downgrade();
        authors.set(BTreeSet::from([bob])).unwrap();
        wait_until(|| {
            let state = core.lock();
            state.held.request_number == state.request_number && state.held.request_number > 1
        })
        .await;
        let new = core.lock().held.route.as_ref().unwrap().downgrade();
        drop(subscription);
        assert!(
            old.upgrade().is_none(),
            "the replaced route outlived the last holder"
        );
        assert!(new.upgrade().is_none());
    }

    #[tokio::test]
    async fn relayless_subscriptions_read_complete_and_start_no_relay_task() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://relayless.example").unwrap();
        let filter = Request::new([Filter::new().kind(Kind::TextNote)]);

        let plain = subscriptions(owner.events.clone());
        let none = plain.subscribe_default(filter.clone()).unwrap();
        let results = none.core().results();
        assert!(results.relays.is_empty() && results.eose);

        let (backed, _control) = relay_backed(&owner.events);
        let disabled = backed
            .subscribe(filter.clone(), {
                let mut scope = explicit(&relay);
                scope.apply(&Scope {
                    sources: Sources {
                        relays: Some(false),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                scope
            })
            .unwrap();
        let results = disabled.core().results();
        assert!(results.relays.is_empty() && results.eose);
        tokio::task::yield_now().await;
        assert_eq!(backed.test_metrics.reqs_opened.load(Ordering::Relaxed), 0);

        let enabled = backed.subscribe(filter.clone(), explicit(&relay)).unwrap();
        assert!(
            !enabled.core().results().eose,
            "reads false until the first pass"
        );
        wait_until(|| enabled.core().results().relays.contains_key(&relay)).await;

        let after_shutdown = backed.shutdown();
        after_shutdown.await;
        let late = backed
            .subscribe(filter, {
                let mut scope = explicit(&relay);
                scope.apply(&Scope {
                    sources: Sources {
                        relays: Some(false),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                scope
            })
            .unwrap();
        let results = late.core().results();
        assert!(results.relays.is_empty() && results.eose);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn simultaneous_identical_subscribes_converge_on_one_core() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://race.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let events = owner.events.clone();
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let subscriptions = subscriptions(owner.events.clone()).with_relays(None, pool);
        let barrier = Arc::new(Barrier::new(3));
        let threads: Vec<_> = (0..2)
            .map(|_| {
                let subscriptions = subscriptions.clone();
                let barrier = Arc::clone(&barrier);
                let relay = relay.clone();
                let runtime = tokio::runtime::Handle::current();
                std::thread::spawn(move || {
                    let _entered = runtime.enter();
                    barrier.wait();
                    subscriptions
                        .subscribe(
                            Request::new([Filter::new().kind(Kind::TextNote)]),
                            ResolvedScope::from(Scope {
                                sources: Sources {
                                    exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }),
                        )
                        .unwrap()
                })
            })
            .collect();
        barrier.wait();
        let mut opened: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert!(Arc::ptr_eq(opened[0].core(), opened[1].core()));
        assert!(
            subscriptions
                .test_metrics
                .watches_opened
                .load(Ordering::Relaxed)
                <= 2
        );
        tokio::time::timeout(Duration::from_secs(1), async {
            while subscriptions
                .test_metrics
                .reqs_opened
                .load(Ordering::Relaxed)
                != 1
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the winning Core did not open its REQ");
        assert_eq!(
            subscriptions
                .test_metrics
                .reqs_opened
                .load(Ordering::Relaxed),
            1
        );
        assert_eq!(subscriptions.holder_count(), 1);
        drop(opened.pop());
        assert_eq!(subscriptions.holder_count(), 1);
        drop(opened.pop());
        assert_eq!(subscriptions.holder_count(), 0);
        subscriptions.shutdown().await;
    }

    #[tokio::test]
    async fn dropping_many_distinct_requests_empties_holders() {
        let owner = test_events();
        let subscriptions = subscriptions(owner.events.clone());
        for kind in 1_000..11_000 {
            drop(
                subscriptions
                    .subscribe_default(Filter::new().kind(Kind::Custom(kind)))
                    .unwrap(),
            );
        }
        assert_eq!(subscriptions.holder_count(), 0);
    }

    #[test]
    fn relay_status_is_derived_for_every_request_branch() {
        let req = |phase, eosed| ReqState { phase, eosed };
        let pending = req(ReqPhase::Pending, false);
        let active = req(ReqPhase::Active, false);
        let eosed = req(ReqPhase::Active, true);
        let closed = req(ReqPhase::Closed("restricted".into()), false);
        // Every held REQ Pending -> Pending, not eosed.
        assert_eq!(
            relay_status(std::slice::from_ref(&pending)),
            (RelayStatus::Pending, false)
        );
        // Every held REQ Active -> Active, not eosed.
        assert_eq!(
            relay_status(std::slice::from_ref(&active)),
            (RelayStatus::Active, false)
        );
        // Every held REQ eosed -> Active and eosed.
        assert_eq!(
            relay_status(std::slice::from_ref(&eosed)),
            (RelayStatus::Active, true)
        );
        // A mix of non-Closed states -> Active, not eosed.
        assert_eq!(
            relay_status(&[eosed.clone(), pending]),
            (RelayStatus::Active, false)
        );
        assert_eq!(
            relay_status(&[eosed.clone(), active]),
            (RelayStatus::Active, false)
        );
        // Every held REQ Closed -> Closed with the last message, not eosed.
        assert_eq!(
            relay_status(std::slice::from_ref(&closed)),
            (RelayStatus::Closed("restricted".into()), false)
        );
        // A Closed REQ beside an open one is ignored for the fold.
        assert_eq!(relay_status(&[eosed, closed]), (RelayStatus::Active, true));
    }

    #[test]
    fn whole_subscription_eose_is_derived_from_all_current_relay_statuses() {
        let reply = |status, eosed| RelayReply {
            status,
            eosed,
            ..RelayReply::default()
        };
        let eosed = reply(RelayStatus::Active, true);
        let closed = reply(RelayStatus::Closed("done".into()), false);
        let active = reply(RelayStatus::Active, false);
        assert!(whole_subscription_eose(false, [&eosed, &closed]));
        assert!(!whole_subscription_eose(false, [&eosed, &active]));
        assert!(!whole_subscription_eose(false, [&active]));
        assert!(!whole_subscription_eose(true, std::iter::empty()));
    }

    #[test]
    fn event_records_match_filters_through_their_event() {
        let alice = Keys::generate();
        let bob = Keys::generate().public_key();
        let signed = EventBuilder::new(Kind::TextNote, "Hello Nostr")
            .tags([Tag::public_key(bob), Tag::hashtag("fava")])
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&alice)
            .unwrap();
        let record = record(signed.clone());
        let filters = [
            Filter::new(),
            Filter::new().id(signed.id),
            Filter::new().author(alice.public_key()),
            Filter::new().author(bob),
            Filter::new().kind(Kind::TextNote),
            Filter::new().kind(Kind::Metadata),
            Filter::new().since(Timestamp::from_secs(100)),
            Filter::new().since(Timestamp::from_secs(101)),
            Filter::new().until(Timestamp::from_secs(99)),
            Filter::new().pubkey(bob),
            Filter::new().hashtag("fava"),
            Filter::new().custom_tag(SingleLetterTag::from_char('t').unwrap(), "other"),
        ];
        for filter in filters {
            assert_eq!(
                filter.match_event(record.event(), Default::default()),
                filter.match_event(&signed, Default::default()),
                "{filter:?}"
            );
        }
    }
}
