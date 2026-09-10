//! Ordinary retained execution for [`fava_queries::Query`].

use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock, Weak};

use fava_accounts::Accounts;
use fava_events::{
    Clock, EventRecord, EventStore, Events, EventsSnapshot, RelayUrl, Revision, SystemClock,
};
use fava_live::{Changes, Live, Value};
use fava_publications::{PendingProjection, PublicationId, PublicationStore, Publications};
use fava_queries::{
    ErasedValue, Evaluation, EvaluationEnvironment, EventRequest, EventSource, InitialResponse,
    InitialResponseOutcome, InputDependency, Query, QueryId, QueryResult, QueryValue,
    RelayDocument as QueryRelayDocument, SourceFailure, SourceInterruption, SourceKind,
    SourceRecord,
};
use fava_relays::{
    RelayDocumentRead, RelayDocumentState, RelayEventAcceptanceFailure,
    RelayInitialResponseOutcome, RelayRead, RelayReadEnd, RelayReadPhase, RelayReadState, Relays,
};
use fava_routing::{
    DestinationReason, MAX_SELECTED_RELAYS_PER_READ_PORTION, Route, RouteFailure, RouteId,
    RouteRequest, RouteState, RouterDeclaration, Routers, SelectedDestination, SupportingWork,
    compose,
};
use nostr::prelude::{Event, EventId, Filter};
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

struct OwnedTasks {
    tracker: TaskTracker,
    open: Mutex<bool>,
}

impl OwnedTasks {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            tracker: TaskTracker::new(),
            open: Mutex::new(true),
        })
    }

    fn spawn<F>(&self, future: F) -> Result<tokio::task::AbortHandle, F>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let tracked = {
            let open = self.open.lock().expect("subscription task gate poisoned");
            if !*open {
                return Err(future);
            }
            self.tracker.track_future(future)
        };
        Ok(tokio::spawn(tracked).abort_handle())
    }

    fn close(&self) {
        let changed = {
            let mut open = self.open.lock().expect("subscription task gate poisoned");
            if !*open {
                false
            } else {
                *open = false;
                true
            }
        };
        if changed {
            self.tracker.close();
        }
    }

    async fn completion(self: Arc<Self>) {
        self.tracker.wait().await;
    }
}

struct RetainedRead {
    handle: RelayRead,
    relay: RelayUrl,
    filter: Filter,
    watcher: tokio::task::AbortHandle,
}
impl Drop for RetainedRead {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}
struct RetainedDocument {
    handle: RelayDocumentRead,
    watcher: tokio::task::AbortHandle,
}
impl Drop for RetainedDocument {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

/// Subscription-owned concrete relay operations. It retains public operation
/// handles and reads their complete snapshots; it is not another relay owner.
struct RelayLevels {
    relays: Option<Relays>,
    tasks: Arc<OwnedTasks>,
    closed: AtomicBool,
    reconcile_epoch: AtomicU64,
    reads: Mutex<BTreeMap<u64, RetainedRead>>,
    documents: Mutex<BTreeMap<RelayUrl, RetainedDocument>>,
    signal: watch::Sender<u64>,
}

impl RelayLevels {
    fn new(relays: Option<Relays>, tasks: Arc<OwnedTasks>) -> Arc<Self> {
        let (signal, _) = watch::channel(0);
        Arc::new(Self {
            relays,
            tasks,
            closed: AtomicBool::new(false),
            reconcile_epoch: AtomicU64::new(0),
            reads: Mutex::new(BTreeMap::new()),
            documents: Mutex::new(BTreeMap::new()),
            signal,
        })
    }
    fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.signal.subscribe()
    }
    fn revision(&self) -> u64 {
        *self.signal.borrow()
    }
    fn wake(signal: &watch::Sender<u64>) {
        let next = (*signal.borrow()).saturating_add(1);
        signal.send_replace(next);
    }
    fn reconcile(self: &Arc<Self>, demand: Vec<ReadDemand>) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let Some(relays) = &self.relays else { return };
        let epoch = self.reconcile_epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let wanted: BTreeMap<_, _> = demand
            .into_iter()
            .map(|demand| (demand.id, demand))
            .collect();
        let (retired, existing, active) = {
            let mut reads = self.reads.lock().expect("relay read handles poisoned");
            if self.closed.load(Ordering::Acquire)
                || self.reconcile_epoch.load(Ordering::Acquire) != epoch
            {
                (Vec::new(), BTreeSet::new(), false)
            } else {
                let retired_ids: Vec<_> = reads
                    .iter()
                    .filter_map(|(id, retained)| {
                        (!wanted.get(id).is_some_and(|demand| {
                            retained.relay == demand.relay && retained.filter == demand.filter
                        }))
                        .then_some(*id)
                    })
                    .collect();
                let retired = retired_ids
                    .into_iter()
                    .filter_map(|id| reads.remove(&id))
                    .collect::<Vec<_>>();
                let existing = reads.keys().copied().collect::<BTreeSet<_>>();
                (retired, existing, true)
            }
        };
        if !active {
            return;
        }
        let mut changed = !retired.is_empty();
        drop(retired);
        for (id, demand) in wanted {
            if existing.contains(&id)
                || self.closed.load(Ordering::Acquire)
                || self.reconcile_epoch.load(Ordering::Acquire) != epoch
            {
                continue;
            }
            let handle = relays.read(demand.relay.clone(), [demand.filter.clone()]);
            let mut live = handle.live();
            let signal = self.signal.clone();
            let watcher = async move {
                while live.changed().await.is_ok() {
                    Self::wake(&signal);
                }
                Self::wake(&signal);
            };
            let retained = match self.tasks.spawn(watcher) {
                Ok(watcher) => RetainedRead {
                    handle,
                    relay: demand.relay,
                    filter: demand.filter,
                    watcher,
                },
                Err(rejected) => {
                    drop(rejected);
                    drop(handle);
                    continue;
                }
            };
            let mut retained = Some(retained);
            let inserted = {
                let mut reads = self.reads.lock().expect("relay read handles poisoned");
                if self.closed.load(Ordering::Acquire)
                    || self.reconcile_epoch.load(Ordering::Acquire) != epoch
                    || reads.contains_key(&id)
                {
                    false
                } else {
                    reads.insert(id, retained.take().expect("retained relay read"));
                    true
                }
            };
            drop(retained);
            changed |= inserted;
        }
        if changed {
            Self::wake(&self.signal);
        }
    }
    fn read_state(&self, relay: &RelayUrl, id: u64) -> Option<Arc<RelayReadState>> {
        let read = self
            .reads
            .lock()
            .expect("relay read handles poisoned")
            .get(&id)
            .map(|read| read.handle.clone());
        read.map(|read| read.snapshot())
            .filter(|state| state.relay == *relay)
    }
    fn document_state(self: &Arc<Self>, relay: &RelayUrl) -> Option<Arc<RelayDocumentState>> {
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        let relays = self.relays.as_ref()?;
        let existing = self
            .documents
            .lock()
            .expect("relay document handles poisoned")
            .get(relay)
            .map(|document| document.handle.clone());
        if let Some(existing) = existing {
            return Some(existing.snapshot());
        }
        let handle = relays.document(relay.clone());
        let mut live = handle.live();
        let signal = self.signal.clone();
        let watcher = async move {
            while live.changed().await.is_ok() {
                Self::wake(&signal);
            }
            Self::wake(&signal);
        };
        let watcher = match self.tasks.spawn(watcher) {
            Ok(watcher) => watcher,
            Err(rejected) => {
                drop(rejected);
                drop(handle);
                return None;
            }
        };
        let mut candidate = Some(RetainedDocument { handle, watcher });
        let selected = {
            let mut documents = self
                .documents
                .lock()
                .expect("relay document handles poisoned");
            if self.closed.load(Ordering::Acquire) {
                None
            } else if let Some(existing) = documents.get(relay) {
                Some(existing.handle.clone())
            } else {
                let retained = candidate.take().expect("retained relay document");
                let selected = retained.handle.clone();
                documents.insert(relay.clone(), retained);
                Some(selected)
            }
        };
        drop(candidate);
        selected.map(|document| document.snapshot())
    }
    fn refresh_document(&self, relay: &RelayUrl) {
        let document = self
            .documents
            .lock()
            .expect("relay document handles poisoned")
            .get(relay)
            .map(|document| document.handle.clone());
        if let Some(document) = document {
            document.refresh();
        }
    }

    fn shutdown(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.reconcile_epoch.fetch_add(1, Ordering::AcqRel);
        let reads = {
            let mut reads = self.reads.lock().expect("relay read handles poisoned");
            std::mem::take(&mut *reads)
        };
        let documents = {
            let mut documents = self
                .documents
                .lock()
                .expect("relay document handles poisoned");
            std::mem::take(&mut *documents)
        };
        drop(reads);
        drop(documents);
    }
}

trait PendingProjectionSource: Send + Sync {
    fn pending_level(&self) -> PendingProjectionLevel;
    fn subscribe_changes(&self) -> watch::Receiver<u64>;
}
struct PendingProjectionLevel {
    revision: u64,
    projections: Vec<PendingProjection>,
}
struct NoPendingProjections {
    signal: watch::Sender<u64>,
}
impl NoPendingProjections {
    fn new() -> Self {
        let (signal, _) = watch::channel(0);
        Self { signal }
    }
}
impl PendingProjectionSource for NoPendingProjections {
    fn pending_level(&self) -> PendingProjectionLevel {
        PendingProjectionLevel {
            revision: 0,
            projections: Vec::new(),
        }
    }
    fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.signal.subscribe()
    }
}
impl<P: PublicationStore, S: EventStore, C: Clock> PendingProjectionSource
    for Publications<P, S, C>
{
    fn pending_level(&self) -> PendingProjectionLevel {
        let snapshot = self.current();
        PendingProjectionLevel {
            revision: snapshot.revision(),
            projections: snapshot
                .publications()
                .filter_map(|publication| publication.pending_projection_data())
                .collect(),
        }
    }
    fn subscribe_changes(&self) -> watch::Receiver<u64> {
        Publications::subscribe_changes(self)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SubscriptionRevision(u64);
impl SubscriptionRevision {
    pub const fn get(self) -> u64 {
        self.0
    }
    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadDemand {
    pub id: u64,
    pub relay: RelayUrl,
    pub filter: Filter,
    pub contributors: BTreeSet<u64>,
    pub relay_author_qualified: bool,
    pub reasons: BTreeSet<DestinationReason>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelaySetState {
    Unsettled,
    Settled,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionRelayState {
    Pending,
    Live,
    Failed {
        failures: Arc<[RelayEventAcceptanceFailure]>,
    },
    Stopped {
        endings: Arc<[RelayReadEnd]>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionRelay {
    relay: RelayUrl,
    state: SubscriptionRelayState,
}
impl SubscriptionRelay {
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    pub fn state(&self) -> &SubscriptionRelayState {
        &self.state
    }
}
trait RetainedRouteView: Send + Sync {
    fn acquired_destinations(&self) -> Vec<SelectedDestination>;
    fn handle(self: Arc<Self>) -> Route;
    fn replace(self: Arc<Self>, request: RouteRequest) -> Result<(), RouteFailure>;
    fn close(&self);
}

#[derive(Clone)]
pub struct SubscriptionSource {
    request: EventRequest,
    route: Option<Weak<dyn RetainedRouteView>>,
    relay_set: RelaySetState,
    relays: Arc<[SubscriptionRelay]>,
}
impl SubscriptionSource {
    pub fn request(&self) -> &EventRequest {
        &self.request
    }
    /// Returns a retained public view of this exact route registration.
    pub fn route(&self) -> Option<Route> {
        self.route
            .as_ref()
            .and_then(Weak::upgrade)
            .map(|route| route.handle())
    }
    pub fn relay_set(&self) -> RelaySetState {
        self.relay_set
    }
    pub fn relays(&self) -> &[SubscriptionRelay] {
        &self.relays
    }
}

/// Existing subscription snapshot: its accepted portion is the shared query
/// result, while its pending-publication portion remains an execution seam.
pub struct SubscriptionState<T> {
    revision: SubscriptionRevision,
    events_revision: Revision,
    publications_revision: u64,
    accepted: QueryResult<T>,
    evaluated_sources: Arc<[SourceRecord]>,
    accepted_records: Arc<[EventRecord]>,
    pending: Arc<[PendingProjection]>,
    accepted_publications: Arc<BTreeMap<EventId, BTreeSet<PublicationId>>>,
    sources: Arc<[SubscriptionSource]>,
    requests: Arc<[EventRequest]>,
}
impl<T> Clone for SubscriptionState<T> {
    fn clone(&self) -> Self {
        Self {
            revision: self.revision,
            events_revision: self.events_revision,
            publications_revision: self.publications_revision,
            accepted: self.accepted.clone(),
            evaluated_sources: Arc::clone(&self.evaluated_sources),
            accepted_records: Arc::clone(&self.accepted_records),
            pending: Arc::clone(&self.pending),
            accepted_publications: Arc::clone(&self.accepted_publications),
            sources: Arc::clone(&self.sources),
            requests: Arc::clone(&self.requests),
        }
    }
}
impl<T> SubscriptionState<T> {
    fn empty() -> Self {
        Self {
            revision: SubscriptionRevision::default(),
            events_revision: Revision::INITIAL,
            publications_revision: 0,
            accepted: QueryResult::default(),
            evaluated_sources: Arc::from([]),
            accepted_records: Arc::from([]),
            pending: Arc::from([]),
            accepted_publications: Arc::new(BTreeMap::new()),
            sources: Arc::from([]),
            requests: Arc::from([]),
        }
    }
    pub fn revision(&self) -> SubscriptionRevision {
        self.revision
    }
    pub fn events_revision(&self) -> Revision {
        self.events_revision
    }
    pub fn accepted(&self) -> &QueryResult<T> {
        &self.accepted
    }
    /// Returns the existing unsigned-publication projection for this query.
    ///
    /// Pending values remain separate from [`Self::accepted`] and never enter
    /// typed transformations or router inputs.
    pub fn pending(&self) -> &[PendingProjection] {
        &self.pending
    }
    pub fn sources(&self) -> &[SubscriptionSource] {
        &self.sources
    }
}

impl SubscriptionState<ErasedValue> {
    fn downcast<T: Send + Sync + 'static>(&self) -> Option<SubscriptionState<T>> {
        Some(SubscriptionState {
            revision: self.revision,
            events_revision: self.events_revision,
            publications_revision: self.publications_revision,
            accepted: self.accepted.downcast()?,
            evaluated_sources: Arc::clone(&self.evaluated_sources),
            accepted_records: Arc::clone(&self.accepted_records),
            pending: Arc::clone(&self.pending),
            accepted_publications: Arc::clone(&self.accepted_publications),
            sources: Arc::clone(&self.sources),
            requests: Arc::clone(&self.requests),
        })
    }
}

#[derive(Clone)]
struct DemandEntry {
    request: EventRequest,
    route: Option<Arc<dyn RetainedRouteView>>,
}
trait ErasedNode: Send + Sync {
    fn read_demand(&self) -> Vec<ReadDemand>;
    fn capture(&self) -> SupportCapture;
    fn is_current(&self, revision: u64, closed: bool) -> bool;
    fn changes(&self) -> Changes;
    fn close(&self);
}

trait ErasedProjection: Send + Sync {
    fn close(&self);
}

struct SupportCapture {
    result: QueryResult<ErasedValue>,
    revision: u64,
    closed: bool,
    has_routed_request: bool,
}
struct RegistryEntry {
    any: Weak<dyn Any + Send + Sync>,
    demand: Weak<dyn ErasedNode>,
}
struct Owner<S: EventStore, C: Clock> {
    events: Events<S, C>,
    relay_levels: Arc<RelayLevels>,
    tasks: Arc<OwnedTasks>,
    pending_source: Arc<dyn PendingProjectionSource>,
    registry: Mutex<BTreeMap<QueryId, RegistryEntry>>,
    routing: Mutex<Option<Routers>>,
    routes: Mutex<Vec<Weak<dyn RetainedRouteView>>>,
    next_route: AtomicU64,
    shutdown: AtomicBool,
}
impl<S: EventStore, C: Clock> Owner<S, C> {
    fn route(
        self: &Arc<Self>,
        routers: Routers,
        request: RouteRequest,
    ) -> Arc<dyn RetainedRouteView> {
        let id = RouteId::new(self.next_route.fetch_add(1, Ordering::Relaxed));
        let route = RouteRegistration::new(self, routers, request, id);
        let erased: Arc<dyn RetainedRouteView> = route;
        let registered = {
            let mut routes = self.routes.lock().expect("routes lock poisoned");
            if self.shutdown.load(Ordering::Acquire) {
                false
            } else {
                routes.retain(|route| route.strong_count() > 0);
                routes.push(Arc::downgrade(&erased));
                true
            }
        };
        if !registered {
            erased.close();
        }
        erased
    }

    fn cleanup(&self) {
        self.registry
            .lock()
            .expect("subscriptions registry poisoned")
            .retain(|_, entry| entry.any.strong_count() > 0);
    }
    fn reconcile(&self) {
        if self.shutdown.load(Ordering::Acquire) {
            return;
        }
        let nodes: Vec<_> = {
            let mut registry = self
                .registry
                .lock()
                .expect("subscriptions registry poisoned");
            registry.retain(|_, entry| entry.any.strong_count() > 0);
            registry
                .values()
                .filter_map(|entry| entry.demand.upgrade())
                .collect()
        };
        let demands = nodes.iter().flat_map(|node| node.read_demand()).collect();
        self.relay_levels.reconcile(demands);
    }

    fn shutdown(&self) {
        if self.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        self.tasks.close();
        let nodes: Vec<_> = {
            let mut registry = self
                .registry
                .lock()
                .expect("subscriptions registry poisoned");
            let nodes = registry
                .values()
                .filter_map(|entry| entry.demand.upgrade())
                .collect();
            registry.clear();
            nodes
        };
        let routing = {
            let mut routing = self.routing.lock().expect("routing lock poisoned");
            routing.take()
        };
        drop(routing);
        let routes = {
            let mut routes = self.routes.lock().expect("routes lock poisoned");
            std::mem::take(&mut *routes)
        };
        for route in routes.into_iter().filter_map(|route| route.upgrade()) {
            route.close();
        }
        for node in nodes {
            node.close();
        }
        self.relay_levels.shutdown();
    }
}

struct OwnerLifetime<S: EventStore, C: Clock> {
    owner: Arc<Owner<S, C>>,
}

impl<S: EventStore, C: Clock> Drop for OwnerLifetime<S, C> {
    fn drop(&mut self) {
        self.owner.shutdown();
    }
}

struct RouteSupport {
    declaration: RouterDeclaration,
    handles: Arc<[SupportingSubscription]>,
}

struct SupportingSubscription {
    node: Arc<dyn ErasedNode>,
}

impl SupportingSubscription {
    fn capture(&self) -> SupportCapture {
        self.node.capture()
    }

    fn changes(&self) -> Changes {
        self.node.changes()
    }

    fn is_current(&self, capture: &SupportCapture) -> bool {
        self.node.is_current(capture.revision, capture.closed)
    }
}

struct RouteWork {
    generation: u64,
    supports: Arc<[RouteSupport]>,
}

struct PreparedRoute {
    work: Arc<RouteWork>,
    observers: Vec<Changes>,
}

struct RouteCalculation {
    state: RouteState,
    captures: Vec<Vec<SupportCapture>>,
}

impl RouteCalculation {
    fn is_current(&self, work: &RouteWork) -> bool {
        work.supports
            .iter()
            .zip(self.captures.iter())
            .all(|(support, captures)| {
                support
                    .handles
                    .iter()
                    .zip(captures.iter())
                    .all(|(handle, capture)| handle.is_current(capture))
            })
    }
}

struct RouteRegistration<S: EventStore, C: Clock> {
    id: RouteId,
    owner: Weak<Owner<S, C>>,
    routers: Routers,
    value: Value<RouteState>,
    transition: Mutex<RouteTransition>,
}

/// One authority for route reservations, installations and closure. Foreign
/// preparation and calculation never run while this transition is held.
struct RouteTransition {
    epoch: u64,
    pending: Option<u64>,
    work: Option<Arc<RouteWork>>,
    acquired: Vec<SelectedDestination>,
    observers: Vec<tokio::task::AbortHandle>,
    closed: bool,
}

#[cfg(test)]
mod route_transition_tests;

impl<S: EventStore, C: Clock> RouteRegistration<S, C> {
    fn prepare(
        owner: &Arc<Owner<S, C>>,
        routers: &Routers,
        request: RouteRequest,
        generation: u64,
    ) -> Result<PreparedRoute, RouteFailure> {
        let declarations = routers.declare(&request);
        if let Some((router, query)) = declarations.iter().find_map(|declaration| {
            declaration
                .queries()
                .iter()
                .find(|query| query.declares_routed_source())
                .map(|query| (declaration.id(), query.id()))
        }) {
            return Err(RouteFailure::RoutedSupport { router, query });
        }
        let subscriptions = Subscriptions {
            owner: Arc::downgrade(owner),
            lifetime: None,
        };
        let mut supports = Vec::with_capacity(declarations.len());
        let mut observers = Vec::new();
        for declaration in declarations {
            let mut handles = Vec::with_capacity(declaration.queries().len());
            for query in declaration.queries() {
                let handle = subscriptions
                    .subscribe_support(query.query().clone())
                    .map_err(|_| RouteFailure::SupportRead {
                        router: declaration.id(),
                        query: query.id(),
                    })?
                    .ok_or(RouteFailure::OwnerClosed)?;
                observers.push(handle.changes());
                handles.push(handle);
            }
            supports.push(RouteSupport {
                declaration,
                handles: handles.into(),
            });
        }
        Ok(PreparedRoute {
            work: Arc::new(RouteWork {
                generation,
                supports: supports.into(),
            }),
            observers,
        })
    }

    fn calculate(id: RouteId, work: &RouteWork) -> Option<RouteCalculation> {
        let captures = work
            .supports
            .iter()
            .map(|support| {
                support
                    .handles
                    .iter()
                    .map(SupportingSubscription::capture)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let routed_support =
            work.supports
                .iter()
                .zip(captures.iter())
                .find_map(|(support, captures)| {
                    support
                        .declaration
                        .queries()
                        .iter()
                        .zip(captures.iter())
                        .find(|(_, capture)| capture.has_routed_request)
                        .map(|(query, _)| (support.declaration.id(), query.id()))
                });
        let candidate = if let Some((router, query)) = routed_support {
            RouteState::failed(id, RouteFailure::RoutedSupport { router, query })
        } else {
            let mut any_pending = false;
            let mut routers = Vec::with_capacity(work.supports.len());
            for (support, captures) in work.supports.iter().zip(captures.iter()) {
                let results = captures
                    .iter()
                    .map(|capture| capture.result.clone())
                    .collect::<Vec<_>>();
                any_pending |= results.iter().any(|result| {
                    result.sources().iter().any(|source| {
                        source.is_unfinished()
                            && !source.is_closed()
                            && source.interruption().is_none()
                    })
                });
                routers.push(support.declaration.calculate(&results));
            }
            RouteState::new(
                id,
                compose(routers),
                if any_pending {
                    SupportingWork::Pending
                } else {
                    SupportingWork::Observed
                },
            )
        };
        let calculated = RouteCalculation {
            state: candidate,
            captures,
        };
        calculated.is_current(work).then_some(calculated)
    }

    fn new(
        owner: &Arc<Owner<S, C>>,
        routers: Routers,
        request: RouteRequest,
        id: RouteId,
    ) -> Arc<Self> {
        let prepared = Self::prepare(owner, &routers, request, 0);
        let (work, state, observers) = match prepared {
            Ok(prepared) => {
                let state = loop {
                    if let Some(calculated) = Self::calculate(id, &prepared.work) {
                        break calculated.state;
                    }
                };
                (Some(prepared.work), state, prepared.observers)
            }
            Err(failure) => (None, RouteState::failed(id, failure), Vec::new()),
        };
        let mut acquired = Vec::new();
        Self::merge_acquisitions(&mut acquired, state.destinations());
        let route = Arc::new(Self {
            id,
            owner: Arc::downgrade(owner),
            routers,
            value: Value::new(state),
            transition: Mutex::new(RouteTransition {
                epoch: 0,
                pending: None,
                work,
                acquired,
                observers: Vec::new(),
                closed: false,
            }),
        });
        route.observe(0, observers);
        route
    }

    fn merge_acquisitions(
        acquired: &mut Vec<SelectedDestination>,
        selected: &[SelectedDestination],
    ) {
        for destination in selected
            .iter()
            .filter(|destination| !destination.filters().is_empty())
        {
            if let Some(existing) = acquired.iter_mut().find(|existing| {
                existing.relay() == destination.relay()
                    && existing.filters() == destination.filters()
            }) {
                existing.merge_attributions(destination);
                continue;
            }
            let within_every_mode_budget = destination.modes().iter().all(|mode| {
                acquired
                    .iter()
                    .filter(|existing| {
                        existing.filters() == destination.filters()
                            && existing.modes().contains(mode)
                    })
                    .count()
                    < MAX_SELECTED_RELAYS_PER_READ_PORTION
            });
            if within_every_mode_budget {
                acquired.push(destination.clone());
            }
        }
    }

    fn observe(self: &Arc<Self>, generation: u64, observers: Vec<Changes>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let mut spawned = Vec::new();
        for mut observer in observers {
            let route = Arc::downgrade(self);
            let future = async move {
                loop {
                    let changed = observer.changed().await;
                    let Some(route) = route.upgrade() else { return };
                    route.recompute(generation);
                    if changed.is_err() {
                        return;
                    }
                }
            };
            match owner.tasks.spawn(future) {
                Ok(task) => spawned.push(task),
                Err(rejected) => drop(rejected),
            }
        }
        {
            let mut transition = self.transition.lock().expect("route transition poisoned");
            if !transition.closed
                && transition
                    .work
                    .as_ref()
                    .is_some_and(|work| work.generation == generation)
            {
                transition.observers.append(&mut spawned);
            }
        }
        for task in spawned {
            task.abort();
        }
    }

    fn recompute(&self, generation: u64) {
        let (epoch, work) = {
            let mut transition = self.transition.lock().expect("route transition poisoned");
            if transition.closed || transition.pending.is_some() {
                return;
            }
            let Some(work) = transition.work.as_ref() else {
                return;
            };
            if work.generation != generation {
                return;
            }
            let work = Arc::clone(work);
            transition.epoch += 1;
            (transition.epoch, work)
        };
        let Some(calculated) = Self::calculate(self.id, &work) else {
            return;
        };
        // Calculation includes support validation outside this transition. A
        // later calculation or replacement reservation supersedes its result.
        let mut transition = self.transition.lock().expect("route transition poisoned");
        if transition.closed || transition.epoch != epoch || transition.pending.is_some() {
            return;
        }
        let current = self.value.snapshot();
        let next = calculated.state.with_revision(current.revision());
        if *current == next {
            return;
        }
        let next = next.with_revision(current.revision().next());
        let selected = next.destinations().to_vec();
        let notification = match self.value.replace(next) {
            Ok(notification) => notification,
            Err(rejected) => {
                drop(transition);
                drop(rejected);
                return;
            }
        };
        Self::merge_acquisitions(&mut transition.acquired, &selected);
        let owner = self.owner.upgrade();
        drop(transition);
        notification.notify();
        if let Some(owner) = owner {
            owner.reconcile();
            RelayLevels::wake(&owner.relay_levels.signal);
        }
    }

    fn replace_request(self: &Arc<Self>, request: RouteRequest) -> Result<(), RouteFailure> {
        let Some(owner) = self.owner.upgrade() else {
            return Err(RouteFailure::OwnerClosed);
        };
        let generation = {
            let mut transition = self.transition.lock().expect("route transition poisoned");
            if transition.closed || owner.shutdown.load(Ordering::Acquire) {
                return Err(RouteFailure::OwnerClosed);
            }
            transition.epoch += 1;
            let generation = transition.epoch;
            transition.pending = Some(generation);
            generation
        };
        let prepared = match Self::prepare(&owner, &self.routers, request, generation) {
            Ok(prepared) => prepared,
            Err(failure) => {
                let surviving = {
                    let mut transition = self.transition.lock().expect("route transition poisoned");
                    if transition.closed || transition.pending != Some(generation) {
                        None
                    } else {
                        transition.pending = None;
                        transition.work.as_ref().map(|work| work.generation)
                    }
                };
                // Supporting wakes may have arrived while preparation reserved
                // the route. Resume from a complete level, not a missed delta.
                if let Some(surviving) = surviving {
                    self.recompute(surviving);
                }
                return Err(failure);
            }
        };
        loop {
            {
                let transition = self.transition.lock().expect("route transition poisoned");
                if transition.closed
                    || transition.pending != Some(generation)
                    || owner.shutdown.load(Ordering::Acquire)
                {
                    return Err(RouteFailure::OwnerClosed);
                }
            }
            let Some(calculated) = Self::calculate(self.id, &prepared.work) else {
                continue;
            };
            let mut transition = self.transition.lock().expect("route transition poisoned");
            if transition.closed
                || transition.pending != Some(generation)
                || owner.shutdown.load(Ordering::Acquire)
            {
                return Err(RouteFailure::OwnerClosed);
            }
            let current = self.value.snapshot();
            let next = calculated.state.with_revision(current.revision());
            let selected = next.destinations().to_vec();
            let notification = if *current == next {
                None
            } else {
                match self
                    .value
                    .replace(next.with_revision(current.revision().next()))
                {
                    Ok(notification) => Some(notification),
                    Err(rejected) => {
                        drop(transition);
                        drop(rejected);
                        return Err(RouteFailure::OwnerClosed);
                    }
                }
            };
            let retired_observers = std::mem::take(&mut transition.observers);
            let retired_work = transition.work.replace(Arc::clone(&prepared.work));
            let retired_acquired = std::mem::take(&mut transition.acquired);
            transition.pending = None;
            Self::merge_acquisitions(&mut transition.acquired, &selected);
            drop(transition);
            if let Some(notification) = notification {
                notification.notify();
            }
            drop(retired_acquired);
            drop(retired_work);
            for task in retired_observers {
                task.abort();
            }
            self.observe(generation, prepared.observers);
            owner.reconcile();
            return Ok(());
        }
    }

    fn close_route(&self) {
        let (observers, work, acquired) = {
            let mut transition = self.transition.lock().expect("route transition poisoned");
            if transition.closed {
                return;
            }
            transition.closed = true;
            transition.epoch += 1;
            transition.pending = None;
            (
                std::mem::take(&mut transition.observers),
                transition.work.take(),
                std::mem::take(&mut transition.acquired),
            )
        };
        for task in observers {
            task.abort();
        }
        drop(work);
        drop(acquired);
        self.value.close();
    }
}

impl<S: EventStore, C: Clock> RetainedRouteView for RouteRegistration<S, C> {
    fn acquired_destinations(&self) -> Vec<SelectedDestination> {
        self.transition
            .lock()
            .expect("route transition poisoned")
            .acquired
            .clone()
    }

    fn handle(self: Arc<Self>) -> Route {
        Route::from_live(self.value.live().retain_registration(self))
    }

    fn replace(self: Arc<Self>, request: RouteRequest) -> Result<(), RouteFailure> {
        self.replace_request(request)
    }

    fn close(&self) {
        self.close_route();
    }
}

impl<S: EventStore, C: Clock> Drop for RouteRegistration<S, C> {
    fn drop(&mut self) {
        self.close_route();
    }
}

struct Initialization {
    ready: Mutex<bool>,
    signal: Condvar,
}

struct NodeEvaluation {
    snapshot: Option<EventsSnapshot>,
    relay_revision: u64,
    pending_revision: u64,
    evaluated: Evaluation<ErasedValue>,
    evaluated_sources: Arc<[SourceRecord]>,
    inputs: Vec<InputDependency>,
    records: Vec<EventRecord>,
    pending: Vec<PendingProjection>,
    accepted_publications: BTreeMap<EventId, BTreeSet<PublicationId>>,
    requests: Vec<EventRequest>,
    demand: Vec<EventRequest>,
    app_active: bool,
}

struct DemandRefresh {
    previous: Arc<SubscriptionState<ErasedValue>>,
    app_active: bool,
    demand: Vec<EventRequest>,
}

enum NodeWork {
    Evaluation(Box<NodeEvaluation>),
    DemandRefresh(DemandRefresh),
}

struct AdmittedWork {
    epoch: u64,
    work: NodeWork,
}

#[derive(Default)]
struct NodeTransition {
    epoch: u64,
    running: bool,
    pending: Option<AdmittedWork>,
}

struct Node<S: EventStore, C: Clock> {
    query: Query<ErasedValue>,
    owner: Arc<Owner<S, C>>,
    value: Value<SubscriptionState<ErasedValue>>,
    demand: RwLock<BTreeMap<EventRequest, DemandEntry>>,
    app_retainers: AtomicUsize,
    transition: Mutex<NodeTransition>,
    initialization: Initialization,
    registered: AtomicBool,
    closed: AtomicBool,
    main_task: Mutex<Option<tokio::task::AbortHandle>>,
    input_tasks: Mutex<BTreeMap<QueryId, tokio::task::AbortHandle>>,
    projections: Mutex<Vec<Weak<dyn ErasedProjection>>>,
}
impl<S: EventStore, C: Clock> Drop for Node<S, C> {
    fn drop(&mut self) {
        let main_task = self
            .main_task
            .get_mut()
            .expect("subscription task poisoned")
            .take();
        if let Some(task) = main_task {
            task.abort();
        }
        let input_tasks = std::mem::take(self.input_tasks.get_mut().expect("input tasks poisoned"));
        for (_, task) in input_tasks {
            task.abort();
        }
        if self.registered.load(Ordering::Acquire) && !self.owner.shutdown.load(Ordering::Acquire) {
            self.owner.reconcile();
        }
    }
}
fn read_id(owner: QueryId, query: QueryId, relay: &RelayUrl, filter: &Filter) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    owner.hash(&mut hasher);
    query.hash(&mut hasher);
    relay.hash(&mut hasher);
    filter.hash(&mut hasher);
    hasher.finish()
}
impl<S: EventStore, C: Clock> ErasedNode for Node<S, C> {
    fn read_demand(&self) -> Vec<ReadDemand> {
        let demand: Vec<_> = self
            .demand
            .read()
            .expect("subscription demand poisoned")
            .values()
            .cloned()
            .collect();
        demand
            .iter()
            .flat_map(Self::assignments)
            .map(|(query, relay, filter, reasons)| ReadDemand {
                id: read_id(self.query.id(), query, &relay, &filter),
                relay,
                filter,
                contributors: BTreeSet::from([query.get()]),
                relay_author_qualified: reasons.contains(&DestinationReason::Outbox),
                reasons,
            })
            .collect()
    }

    fn capture(&self) -> SupportCapture {
        let level = self.value.level();
        SupportCapture {
            result: level.value().accepted().clone(),
            revision: level.revision(),
            closed: level.is_closed(),
            has_routed_request: level
                .value()
                .requests
                .iter()
                .any(|request| matches!(request.source(), EventSource::Routed(_))),
        }
    }

    fn is_current(&self, revision: u64, closed: bool) -> bool {
        let level = self.value.level();
        level.revision() == revision && level.is_closed() == closed
    }

    fn changes(&self) -> Changes {
        self.value.live().changes()
    }

    fn close(&self) {
        self.close();
    }
}

struct Environment<'a> {
    snapshot: Option<&'a EventsSnapshot>,
    relay_levels: &'a Arc<RelayLevels>,
    requests: RefCell<BTreeMap<EventRequest, EventRequest>>,
    records: RefCell<BTreeMap<EventId, EventRecord>>,
}
impl EvaluationEnvironment for Environment<'_> {
    fn events(&self, request: &EventRequest) -> Evaluation<Event> {
        if request
            .filters()
            .iter()
            .any(|filter| filter.search.is_some())
        {
            return Evaluation {
                values: Vec::new(),
                sources: vec![SourceRecord::new(
                    request.query(),
                    self.snapshot
                        .map_or(0, |snapshot| snapshot.revision().get()),
                    SourceKind::Store,
                    InitialResponse::NotApplicable,
                    None,
                    Some(SourceFailure::UnsupportedNativeConstraint { field: "search" }),
                    false,
                )],
                inputs: Vec::new(),
            };
        }
        self.requests
            .borrow_mut()
            .insert(request.clone(), request.clone());
        let Some(snapshot) = self.snapshot else {
            return Evaluation {
                values: Vec::new(),
                sources: vec![SourceRecord::new(
                    request.query(),
                    0,
                    SourceKind::Store,
                    InitialResponse::NotApplicable,
                    None,
                    Some(SourceFailure::Store {
                        reason: "event store read failed".into(),
                    }),
                    false,
                )],
                inputs: Vec::new(),
            };
        };
        let required = match request.source() {
            EventSource::OnlyFrom(relays) => Some(relays),
            EventSource::Routed(_) | EventSource::From(_) => None,
        };
        let records = snapshot.query(request.filters(), required);
        self.records.borrow_mut().extend(
            records
                .iter()
                .map(|record| (record.event().id, record.clone())),
        );
        Evaluation {
            values: records
                .iter()
                .map(|record| {
                    QueryValue::accepted(record.event_arc(), request.query(), record.clone())
                })
                .collect(),
            sources: vec![SourceRecord::new(
                request.query(),
                snapshot.revision().get(),
                SourceKind::Store,
                InitialResponse::NotApplicable,
                None,
                None,
                false,
            )],
            inputs: Vec::new(),
        }
    }
    fn document(&self, input: QueryId, relay: &RelayUrl) -> Evaluation<QueryRelayDocument> {
        let Some(state) = self.relay_levels.document_state(relay) else {
            return Evaluation {
                values: Vec::new(),
                sources: vec![SourceRecord::new(
                    input,
                    0,
                    SourceKind::Document {
                        relay: relay.clone(),
                    },
                    InitialResponse::Pending,
                    None,
                    None,
                    false,
                )],
                inputs: Vec::new(),
            };
        };
        match state.as_ref() {
            RelayDocumentState::Present(document) => Evaluation {
                values: vec![QueryValue::document(
                    QueryRelayDocument::new(
                        relay.clone(),
                        document.fields.clone(),
                        document.self_key,
                    ),
                    input,
                    relay.clone(),
                )],
                sources: vec![SourceRecord::new(
                    input,
                    0,
                    SourceKind::Document {
                        relay: relay.clone(),
                    },
                    InitialResponse::NotApplicable,
                    None,
                    None,
                    false,
                )],
                inputs: Vec::new(),
            },
            RelayDocumentState::Loading => Evaluation {
                values: Vec::new(),
                sources: vec![SourceRecord::new(
                    input,
                    0,
                    SourceKind::Document {
                        relay: relay.clone(),
                    },
                    InitialResponse::Pending,
                    None,
                    None,
                    false,
                )],
                inputs: Vec::new(),
            },
            RelayDocumentState::Missing => Evaluation {
                values: Vec::new(),
                sources: vec![SourceRecord::new(
                    input,
                    0,
                    SourceKind::Document {
                        relay: relay.clone(),
                    },
                    InitialResponse::NotApplicable,
                    None,
                    None,
                    false,
                )],
                inputs: Vec::new(),
            },
            RelayDocumentState::Failed { reason } => Evaluation {
                values: Vec::new(),
                sources: vec![SourceRecord::new(
                    input,
                    0,
                    SourceKind::Document {
                        relay: relay.clone(),
                    },
                    InitialResponse::NotApplicable,
                    None,
                    Some(SourceFailure::Document {
                        reason: reason.clone(),
                    }),
                    false,
                )],
                inputs: Vec::new(),
            },
        }
    }
}

fn relay_state(states: &[Arc<RelayReadState>]) -> SubscriptionRelayState {
    let endings: Vec<_> = states
        .iter()
        .filter_map(|state| match &state.phase {
            RelayReadPhase::Ended(end) => Some(end.clone()),
            _ => None,
        })
        .collect();
    if !endings.is_empty() {
        return SubscriptionRelayState::Stopped {
            endings: endings.into(),
        };
    }
    let failures: Vec<_> = states
        .iter()
        .filter_map(|state| {
            state
                .processed_initial_response
                .as_ref()
                .and_then(|response| match &response.outcome {
                    RelayInitialResponseOutcome::Succeeded => None,
                    RelayInitialResponseOutcome::AcceptanceFailed(failure) => Some(failure.clone()),
                })
        })
        .collect();
    if !failures.is_empty() {
        return SubscriptionRelayState::Failed {
            failures: failures.into(),
        };
    }
    if !states.is_empty()
        && states.iter().all(|state| {
            matches!(state.phase, RelayReadPhase::Receiving)
                && state
                    .processed_initial_response
                    .as_ref()
                    .is_some_and(|response| {
                        response.attempt == state.attempt
                            && matches!(response.outcome, RelayInitialResponseOutcome::Succeeded)
                    })
        })
    {
        SubscriptionRelayState::Live
    } else {
        SubscriptionRelayState::Pending
    }
}
fn failure_reason(failure: &RelayEventAcceptanceFailure) -> String {
    match failure {
        RelayEventAcceptanceFailure::Failed { reason }
        | RelayEventAcceptanceFailure::Indeterminate { reason } => reason.clone(),
    }
}
fn source_record(input: QueryId, relay: RelayUrl, state: Option<&RelayReadState>) -> SourceRecord {
    let Some(state) = state else {
        return SourceRecord::new(
            input,
            0,
            SourceKind::Relay { relay },
            InitialResponse::Pending,
            None,
            None,
            false,
        );
    };
    let initial_response =
        state
            .processed_initial_response
            .as_ref()
            .map_or(InitialResponse::Pending, |processed| {
                InitialResponse::Processed {
                    provider: state.provider.get(),
                    filters: Arc::clone(&state.provider_filters),
                    attempt: processed.attempt,
                    accepted_events: processed.response.accepted_events,
                    invalid_events: processed.response.invalid_events,
                    outcome: match &processed.outcome {
                        RelayInitialResponseOutcome::Succeeded => InitialResponseOutcome::Succeeded,
                        RelayInitialResponseOutcome::AcceptanceFailed(
                            RelayEventAcceptanceFailure::Failed { reason },
                        ) => InitialResponseOutcome::AcceptanceFailed {
                            reason: reason.clone(),
                        },
                        RelayInitialResponseOutcome::AcceptanceFailed(
                            RelayEventAcceptanceFailure::Indeterminate { reason },
                        ) => InitialResponseOutcome::AcceptanceIndeterminate {
                            reason: reason.clone(),
                        },
                    },
                }
            });
    let interruption = state
        .last_interruption
        .as_ref()
        .map(|interruption| SourceInterruption {
            attempt: interruption.attempt,
            reason: interruption.reason.clone(),
        });
    let failure = state
        .current_response
        .acceptance_failure
        .as_ref()
        .map(|failure| SourceFailure::LocalAcceptance {
            reason: failure_reason(failure),
        })
        .or_else(|| {
            state
                .processed_initial_response
                .as_ref()
                .and_then(|processed| match &processed.outcome {
                    RelayInitialResponseOutcome::Succeeded => None,
                    RelayInitialResponseOutcome::AcceptanceFailed(failure) => {
                        Some(SourceFailure::LocalAcceptance {
                            reason: failure_reason(failure),
                        })
                    }
                })
        })
        .or_else(|| match &state.phase {
            RelayReadPhase::Ended(RelayReadEnd::Closed { message }) => {
                Some(SourceFailure::Refused {
                    reason: message.clone(),
                })
            }
            RelayReadPhase::Ended(RelayReadEnd::Authentication { reason }) => {
                Some(SourceFailure::Refused {
                    reason: reason.clone(),
                })
            }
            RelayReadPhase::Ended(RelayReadEnd::AuthenticationRefused { message }) => {
                Some(SourceFailure::Refused {
                    reason: message
                        .clone()
                        .unwrap_or_else(|| "authentication refused".into()),
                })
            }
            RelayReadPhase::Pending
            | RelayReadPhase::Connecting
            | RelayReadPhase::Writing
            | RelayReadPhase::Receiving
            | RelayReadPhase::Authenticating
            | RelayReadPhase::Interrupted(_)
            | RelayReadPhase::Ended(RelayReadEnd::Transport { .. })
            | RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
            | RelayReadPhase::Ended(RelayReadEnd::Released) => None,
        });
    SourceRecord::new(
        input,
        state.attempt,
        SourceKind::Relay { relay },
        initial_response,
        interruption,
        failure,
        matches!(state.phase, RelayReadPhase::Ended(_)),
    )
}

impl<S: EventStore, C: Clock> Node<S, C> {
    fn refresh_demand_from_published_level(self: &Arc<Self>) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let previous = self.value.snapshot();
        if !previous
            .requests
            .iter()
            .any(|request| matches!(request.source(), EventSource::Routed(_)))
        {
            return;
        }
        let app_active = self.app_retainers.load(Ordering::Acquire) != 0;
        let demand = if app_active {
            previous.requests.iter().cloned().collect()
        } else {
            previous
                .requests
                .iter()
                .filter(|request| !matches!(request.source(), EventSource::Routed(_)))
                .cloned()
                .collect()
        };
        self.enqueue(NodeWork::DemandRefresh(DemandRefresh {
            previous,
            app_active,
            demand,
        }));
    }

    fn register_projection(&self, projection: &Arc<dyn ErasedProjection>) -> bool {
        let mut projections = self
            .projections
            .lock()
            .expect("subscription projections poisoned");
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        projections.retain(|projection| projection.strong_count() > 0);
        projections.push(Arc::downgrade(projection));
        true
    }

    fn remove_app(self: &Arc<Self>) {
        let previous = self.app_retainers.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous > 0);
        if previous == 1 {
            self.refresh_demand_from_published_level();
        }
    }

    fn assignments(
        demand: &DemandEntry,
    ) -> Vec<(QueryId, RelayUrl, Filter, BTreeSet<DestinationReason>)> {
        let query = demand.request.query();
        match demand.request.source() {
            EventSource::From(relays) | EventSource::OnlyFrom(relays) => relays
                .iter()
                .cloned()
                .flat_map(|relay| {
                    demand.request.filters().iter().cloned().map(move |filter| {
                        (
                            query,
                            relay.clone(),
                            filter,
                            BTreeSet::from([DestinationReason::Explicit]),
                        )
                    })
                })
                .collect(),
            EventSource::Routed(_) => demand
                .route
                .iter()
                .flat_map(|route| route.acquired_destinations())
                .flat_map(|destination| {
                    let relay = destination.relay().clone();
                    let reasons = destination.reasons();
                    destination
                        .filters()
                        .iter()
                        .cloned()
                        .map(move |filter| (query, relay.clone(), filter, reasons.clone()))
                        .collect::<Vec<_>>()
                })
                .collect(),
        }
    }
    fn source_levels(&self) -> Arc<[SubscriptionSource]> {
        let demand: Vec<_> = self
            .demand
            .read()
            .expect("subscription demand poisoned")
            .values()
            .cloned()
            .collect();
        demand
            .iter()
            .map(|demand| {
                let mut assignments = BTreeMap::<RelayUrl, Vec<(QueryId, Filter)>>::new();
                for (query, relay, filter, _) in Self::assignments(demand) {
                    assignments.entry(relay).or_default().push((query, filter));
                }
                let relays: Vec<_> = assignments
                    .into_iter()
                    .map(|(relay, assignments)| {
                        let states: Vec<_> = assignments
                            .into_iter()
                            .filter_map(|(query, filter)| {
                                self.owner.relay_levels.read_state(
                                    &relay,
                                    read_id(self.query.id(), query, &relay, &filter),
                                )
                            })
                            .collect();
                        SubscriptionRelay {
                            relay,
                            state: relay_state(&states),
                        }
                    })
                    .collect();
                let relay_set = match demand.request.source() {
                    EventSource::Routed(_) if relays.is_empty() => RelaySetState::Unsettled,
                    EventSource::From(configured) | EventSource::OnlyFrom(configured)
                        if configured.is_empty() =>
                    {
                        RelaySetState::Settled
                    }
                    _ if relays
                        .iter()
                        .all(|relay| !matches!(relay.state, SubscriptionRelayState::Pending)) =>
                    {
                        RelaySetState::Settled
                    }
                    _ => RelaySetState::Unsettled,
                };
                SubscriptionSource {
                    request: demand.request.clone(),
                    route: demand.route.as_ref().map(Arc::downgrade),
                    relay_set,
                    relays: relays.into(),
                }
            })
            .collect()
    }
    fn relay_source_records(&self) -> Vec<SourceRecord> {
        let demand: Vec<_> = self
            .demand
            .read()
            .expect("subscription demand poisoned")
            .values()
            .cloned()
            .collect();
        demand
            .iter()
            .flat_map(|demand| {
                Self::assignments(demand)
                    .into_iter()
                    .map(|(query, relay, filter, _)| {
                        let state = self
                            .owner
                            .relay_levels
                            .read_state(&relay, read_id(self.query.id(), query, &relay, &filter));
                        source_record(query, relay, state.as_deref())
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }
    fn prepare_demand(&self, requests: Vec<EventRequest>) -> BTreeMap<EventRequest, DemandEntry> {
        let wanted: BTreeMap<_, _> = requests
            .into_iter()
            .map(|request| (request.clone(), request))
            .collect();
        let routing = self
            .owner
            .routing
            .lock()
            .expect("routing lock poisoned")
            .clone();
        let mut current = self
            .demand
            .read()
            .expect("subscription demand poisoned")
            .clone();
        let mut next = BTreeMap::new();
        for request in wanted.into_values() {
            if let Some(existing) = current.remove(&request) {
                next.insert(request, existing);
                continue;
            }
            let replacement = current
                .keys()
                .find(|old| old.query() == request.query())
                .cloned();
            let route = replacement
                .as_ref()
                .and_then(|old| current.remove(old))
                .and_then(|entry| match (request.source(), entry.route) {
                    (EventSource::Routed(routed), Some(route))
                        if route
                            .clone()
                            .replace(RouteRequest::read(
                                request.filters().iter().cloned(),
                                routed,
                            ))
                            .is_ok() =>
                    {
                        Some(route)
                    }
                    _ => None,
                })
                .or_else(|| match (request.source(), routing.as_ref()) {
                    (EventSource::Routed(routed), Some(routers)) => Some(self.owner.route(
                        routers.clone(),
                        RouteRequest::read(request.filters().iter().cloned(), routed),
                    )),
                    _ => None,
                });
            next.insert(request.clone(), DemandEntry { request, route });
        }
        next
    }

    fn install_demand(&self, epoch: u64, mut next: BTreeMap<EventRequest, DemandEntry>) -> bool {
        let installed = {
            let transition = self.transition.lock().expect("query transition poisoned");
            if self.closed.load(Ordering::Acquire) || transition.epoch != epoch {
                Err(next)
            } else {
                let mut retained = self.demand.write().expect("subscription demand poisoned");
                std::mem::swap(&mut *retained, &mut next);
                Ok(next)
            }
        };
        match installed {
            Ok(retired) => {
                drop(retired);
                self.owner.reconcile();
                true
            }
            Err(rejected) => {
                drop(rejected);
                false
            }
        }
    }
    fn sync_inputs(self: &Arc<Self>, inputs: &[InputDependency]) {
        let wanted: BTreeMap<_, _> = inputs
            .iter()
            .cloned()
            .map(|input| (input.id(), input))
            .collect();
        let existing: BTreeSet<_> = self
            .input_tasks
            .lock()
            .expect("input tasks poisoned")
            .keys()
            .copied()
            .collect();
        let mut spawned = Vec::new();
        if !self.closed.load(Ordering::Acquire) {
            for (id, input) in &wanted {
                if existing.contains(id) {
                    continue;
                }
                let mut changes = input.changes();
                let weak = Arc::downgrade(self);
                let future = async move {
                    loop {
                        let changed = changes.changed().await;
                        let Some(node) = weak.upgrade() else { return };
                        node.recompute();
                        if changed.is_err() {
                            return;
                        }
                    }
                };
                match self.owner.tasks.spawn(future) {
                    Ok(task) => spawned.push((*id, task)),
                    Err(rejected) => drop(rejected),
                }
            }
        }
        let (removed, rejected) = {
            let mut tasks = self.input_tasks.lock().expect("input tasks poisoned");
            let current = std::mem::take(&mut *tasks);
            let mut removed = Vec::new();
            for (id, task) in current {
                if wanted.contains_key(&id) && !self.closed.load(Ordering::Acquire) {
                    tasks.insert(id, task);
                } else {
                    removed.push(task);
                }
            }
            let mut rejected = Vec::new();
            if !self.closed.load(Ordering::Acquire) {
                for (id, task) in spawned {
                    match tasks.entry(id) {
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            entry.insert(task);
                        }
                        std::collections::btree_map::Entry::Occupied(_) => rejected.push(task),
                    }
                }
            } else {
                rejected.extend(spawned.into_iter().map(|(_, task)| task));
            }
            (removed, rejected)
        };
        for task in removed {
            task.abort();
        }
        for task in rejected {
            task.abort();
        }
    }

    fn register_main_task(&self, task: tokio::task::AbortHandle) {
        let mut task = Some(task);
        {
            let mut retained = self.main_task.lock().expect("subscription task poisoned");
            if !self.closed.load(Ordering::Acquire) {
                debug_assert!(retained.is_none());
                *retained = task.take();
            }
        }
        if let Some(task) = task {
            task.abort();
        }
    }
    fn close(&self) {
        let pending = {
            let mut transition = self.transition.lock().expect("query transition poisoned");
            if self.closed.swap(true, Ordering::AcqRel) {
                return;
            }
            transition.epoch += 1;
            transition.pending.take()
        };
        drop(pending);
        let main_task = {
            let mut main_task = self.main_task.lock().expect("subscription task poisoned");
            main_task.take()
        };
        if let Some(task) = main_task {
            task.abort();
        }
        let input_tasks = {
            let mut input_tasks = self.input_tasks.lock().expect("input tasks poisoned");
            std::mem::take(&mut *input_tasks)
        };
        for (_, task) in input_tasks {
            task.abort();
        }
        let demand = {
            let mut demand = self.demand.write().expect("subscription demand poisoned");
            std::mem::take(&mut *demand)
        };
        drop(demand);
        self.value.close();
        let projections = {
            let mut projections = self
                .projections
                .lock()
                .expect("subscription projections poisoned");
            std::mem::take(&mut *projections)
        };
        for projection in projections
            .into_iter()
            .filter_map(|projection| projection.upgrade())
        {
            projection.close();
        }
        let mut ready = self
            .initialization
            .ready
            .lock()
            .expect("subscription initialization poisoned");
        *ready = true;
        self.initialization.signal.notify_all();
    }
    fn wait_until_ready(&self) {
        let mut ready = self
            .initialization
            .ready
            .lock()
            .expect("subscription initialization poisoned");
        while !*ready {
            ready = self
                .initialization
                .signal
                .wait(ready)
                .expect("subscription initialization poisoned");
        }
    }
    fn mark_ready(&self) {
        let mut ready = self
            .initialization
            .ready
            .lock()
            .expect("subscription initialization poisoned");
        *ready = true;
        self.initialization.signal.notify_all();
    }
    fn derive(&self) -> NodeEvaluation {
        let relay_revision = self.owner.relay_levels.revision();
        let snapshot = self.owner.events.current().ok();
        let environment = Environment {
            snapshot: snapshot.as_ref(),
            relay_levels: &self.owner.relay_levels,
            requests: RefCell::new(BTreeMap::new()),
            records: RefCell::new(BTreeMap::new()),
        };
        let evaluated = self.query.evaluate(&environment);
        let requests: Vec<_> = environment.requests.into_inner().into_values().collect();
        let evaluated_sources: Arc<[SourceRecord]> = evaluated.sources.clone().into();
        let inputs = evaluated.inputs.clone();
        let records: Vec<_> = environment.records.into_inner().into_values().collect();
        let pending_level = self.owner.pending_source.pending_level();
        let (pending, accepted_publications) =
            pending_level_for_requests(&requests, &pending_level.projections, &records);
        let app_active = self.app_retainers.load(Ordering::Acquire) != 0;
        let demand = if app_active {
            requests.clone()
        } else {
            requests
                .iter()
                .filter(|request| !matches!(request.source(), EventSource::Routed(_)))
                .cloned()
                .collect()
        };
        NodeEvaluation {
            snapshot,
            relay_revision,
            pending_revision: pending_level.revision,
            evaluated,
            evaluated_sources,
            inputs,
            records,
            pending,
            accepted_publications,
            requests,
            demand,
            app_active,
        }
    }

    fn evaluation_is_current(
        &self,
        evaluation: &NodeEvaluation,
        relay_revision: Option<u64>,
    ) -> bool {
        let events_current = evaluation.snapshot.as_ref().is_none_or(|captured| {
            self.owner
                .events
                .current()
                .is_ok_and(|current| current.revision() == captured.revision())
        });
        let pending_current =
            self.owner.pending_source.pending_level().revision == evaluation.pending_revision;
        let inputs_current = evaluation.inputs.iter().all(InputDependency::is_current);
        events_current
            && pending_current
            && inputs_current
            && relay_revision.is_none_or(|revision| self.owner.relay_levels.revision() == revision)
            && !self.closed.load(Ordering::Acquire)
            && (self.app_retainers.load(Ordering::Acquire) != 0) == evaluation.app_active
    }

    fn work_is_current(&self, work: &NodeWork, projected_relay_revision: Option<u64>) -> bool {
        match work {
            NodeWork::Evaluation(evaluation) => {
                self.evaluation_is_current(evaluation, projected_relay_revision)
            }
            NodeWork::DemandRefresh(refresh) => {
                let current_revision = self.value.revision();
                current_revision == refresh.previous.revision.get()
                    && !self.closed.load(Ordering::Acquire)
                    && (self.app_retainers.load(Ordering::Acquire) != 0) == refresh.app_active
            }
        }
    }

    fn enqueue(self: &Arc<Self>, work: NodeWork) -> bool {
        let captured_relay_revision = match &work {
            NodeWork::Evaluation(evaluation) => Some(evaluation.relay_revision),
            NodeWork::DemandRefresh(_) => None,
        };
        if !self.work_is_current(&work, captured_relay_revision) {
            return false;
        }
        let app_active = match &work {
            NodeWork::Evaluation(evaluation) => evaluation.app_active,
            NodeWork::DemandRefresh(refresh) => refresh.app_active,
        };
        let mut work = Some(work);
        let admitted = {
            let mut transition = self.transition.lock().expect("query transition poisoned");
            if self.closed.load(Ordering::Acquire)
                || (self.app_retainers.load(Ordering::Acquire) != 0) != app_active
            {
                None
            } else {
                transition.epoch += 1;
                let epoch = transition.epoch;
                let retired = transition.pending.replace(AdmittedWork {
                    epoch,
                    work: work.take().expect("admitted query work"),
                });
                let run = !transition.running;
                transition.running = true;
                Some((epoch, run, retired))
            }
        };
        let Some((epoch, run, retired)) = admitted else {
            drop(work);
            return false;
        };
        drop(retired);
        if run { self.run_admitted(epoch) } else { true }
    }

    fn run_admitted(self: &Arc<Self>, requested_epoch: u64) -> bool {
        let mut published_requested = false;
        loop {
            let admitted = {
                let mut transition = self.transition.lock().expect("query transition poisoned");
                match transition.pending.take() {
                    Some(admitted) => admitted,
                    None => {
                        transition.running = false;
                        return published_requested;
                    }
                }
            };
            if !self.work_is_current(&admitted.work, None) {
                continue;
            }
            let demand = match &admitted.work {
                NodeWork::Evaluation(evaluation) => evaluation.demand.clone(),
                NodeWork::DemandRefresh(refresh) => refresh.demand.clone(),
            };
            let prepared = self.prepare_demand(demand);
            if !self.work_is_current(&admitted.work, None) {
                drop(prepared);
                continue;
            }
            if !self.install_demand(admitted.epoch, prepared) {
                continue;
            }

            let (state, work_current) = match admitted.work {
                NodeWork::Evaluation(evaluation) => {
                    let mut evaluation = *evaluation;
                    self.sync_inputs(&evaluation.inputs);
                    let projected_relay_revision = self.owner.relay_levels.revision();
                    let relay_records = self.relay_source_records();
                    let sources = self.source_levels();
                    let work_current =
                        self.evaluation_is_current(&evaluation, Some(projected_relay_revision));
                    evaluation.evaluated.sources.extend(relay_records);
                    let previous = self.value.snapshot();
                    (
                        SubscriptionState {
                            revision: previous.revision.next(),
                            events_revision: evaluation
                                .snapshot
                                .as_ref()
                                .map_or(previous.events_revision, EventsSnapshot::revision),
                            publications_revision: evaluation.pending_revision,
                            accepted: QueryResult::new(
                                evaluation.evaluated.values,
                                evaluation.evaluated.sources,
                            ),
                            evaluated_sources: evaluation.evaluated_sources,
                            accepted_records: evaluation.records.into(),
                            pending: evaluation.pending.into(),
                            accepted_publications: Arc::new(evaluation.accepted_publications),
                            sources,
                            requests: evaluation.requests.into(),
                        },
                        work_current,
                    )
                }
                NodeWork::DemandRefresh(refresh) => {
                    let projected_relay_revision = self.owner.relay_levels.revision();
                    let mut accepted_sources = refresh.previous.evaluated_sources.to_vec();
                    accepted_sources.extend(self.relay_source_records());
                    let sources = self.source_levels();
                    let work_current = self.value.revision() == refresh.previous.revision.get()
                        && self.owner.relay_levels.revision() == projected_relay_revision
                        && !self.closed.load(Ordering::Acquire)
                        && (self.app_retainers.load(Ordering::Acquire) != 0) == refresh.app_active;
                    (
                        SubscriptionState {
                            revision: refresh.previous.revision.next(),
                            events_revision: refresh.previous.events_revision,
                            publications_revision: refresh.previous.publications_revision,
                            accepted: QueryResult::new(
                                refresh.previous.accepted.values().to_vec(),
                                accepted_sources,
                            ),
                            evaluated_sources: Arc::clone(&refresh.previous.evaluated_sources),
                            accepted_records: Arc::clone(&refresh.previous.accepted_records),
                            pending: Arc::clone(&refresh.previous.pending),
                            accepted_publications: Arc::clone(
                                &refresh.previous.accepted_publications,
                            ),
                            sources,
                            requests: Arc::clone(&refresh.previous.requests),
                        },
                        work_current,
                    )
                }
            };
            // All external version and payload-bearing checks finish before
            // the short owner-local transition below.
            let result = {
                let transition = self.transition.lock().expect("query transition poisoned");
                if !work_current
                    || self.closed.load(Ordering::Acquire)
                    || transition.epoch != admitted.epoch
                {
                    Err(state)
                } else {
                    self.value.replace(state)
                }
            };
            match result {
                Ok(notification) => {
                    published_requested |= admitted.epoch == requested_epoch;
                    notification.notify();
                }
                Err(rejected) => drop(rejected),
            }
        }
    }

    fn recompute(self: &Arc<Self>) -> bool {
        while !self.closed.load(Ordering::Acquire) {
            let evaluation = self.derive();
            if self.enqueue(NodeWork::Evaluation(Box::new(evaluation))) {
                return true;
            }
        }
        false
    }
}

struct AppRegistration<S: EventStore, C: Clock> {
    node: Arc<Node<S, C>>,
}

impl<S: EventStore, C: Clock> Drop for AppRegistration<S, C> {
    fn drop(&mut self) {
        self.node.remove_app();
    }
}

struct Projection<S: EventStore, C: Clock, T: Send + Sync + 'static> {
    source: Arc<Node<S, C>>,
    value: Value<SubscriptionState<T>>,
    _app: AppRegistration<S, C>,
    task: Mutex<Option<tokio::task::AbortHandle>>,
}

impl<S: EventStore, C: Clock, T: Send + Sync + 'static> Projection<S, C, T> {
    fn publish(&self) {
        let state = self
            .source
            .value
            .snapshot()
            .downcast()
            .expect("one query identity changed its output type");
        let _ = self.value.set(state);
    }

    fn start(self: &Arc<Self>, mut changes: Live<SubscriptionState<ErasedValue>>) {
        if self.value.is_closed() {
            return;
        }
        let weak = Arc::downgrade(self);
        let future = async move {
            loop {
                let changed = changes.changed().await;
                let Some(projection) = weak.upgrade() else {
                    return;
                };
                if changed.is_err() {
                    projection.close_projection();
                    return;
                }
                projection.publish();
            }
        };
        let Ok(spawned) = self.source.owner.tasks.spawn(future) else {
            return;
        };
        let mut task = self.task.lock().expect("projection task poisoned");
        if self.value.is_closed() {
            drop(task);
            spawned.abort();
        } else {
            *task = Some(spawned);
        }
    }

    fn close_projection(&self) {
        let task = {
            let mut task = self.task.lock().expect("projection task poisoned");
            task.take()
        };
        if let Some(task) = task {
            task.abort();
        }
        self.value.close();
    }

    fn create(node: Arc<Node<S, C>>) -> Live<SubscriptionState<T>> {
        let changes = node.value.live();
        let initial = changes
            .snapshot()
            .downcast()
            .expect("one query identity changed its output type");
        let projection = Arc::new(Self {
            source: Arc::clone(&node),
            value: Value::new(initial),
            _app: AppRegistration { node },
            task: Mutex::new(None),
        });
        let erased: Arc<dyn ErasedProjection> = projection.clone();
        if projection.source.register_projection(&erased) {
            projection.start(changes);
        } else {
            erased.close();
        }
        projection
            .value
            .live()
            .retain_registration(Arc::clone(&projection))
    }
}

impl<S: EventStore, C: Clock, T: Send + Sync + 'static> ErasedProjection for Projection<S, C, T> {
    fn close(&self) {
        self.close_projection();
    }
}

impl<S: EventStore, C: Clock, T: Send + Sync + 'static> Drop for Projection<S, C, T> {
    fn drop(&mut self) {
        self.close_projection();
    }
}

pub struct Subscription<T> {
    query: Query<T>,
    view: Live<SubscriptionState<T>>,
}
impl<T> Subscription<T> {
    pub fn query(&self) -> &Query<T> {
        &self.query
    }
    pub fn snapshot(&self) -> Arc<SubscriptionState<T>> {
        self.view.snapshot()
    }
    pub fn live(&self) -> Live<SubscriptionState<T>> {
        self.view.clone()
    }
}
pub struct Subscriptions<S: EventStore, C: Clock = SystemClock> {
    owner: Weak<Owner<S, C>>,
    lifetime: Option<Arc<OwnerLifetime<S, C>>>,
}
impl<S: EventStore, C: Clock> Clone for Subscriptions<S, C> {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
            lifetime: self.lifetime.clone(),
        }
    }
}
impl<S: EventStore, C: Clock> Subscriptions<S, C> {
    pub fn new(events: Events<S, C>) -> Self {
        Self::assemble(events, None, Arc::new(NoPendingProjections::new()))
    }
    pub fn with_accounts(events: Events<S, C>, _accounts: Accounts) -> Self {
        Self::new(events)
    }
    pub fn with_accounts_and_publications<P: PublicationStore>(
        events: Events<S, C>,
        _accounts: Accounts,
        publications: Publications<P, S, C>,
    ) -> Self {
        Self::assemble(events, None, Arc::new(publications))
    }
    pub fn with_accounts_and_relays(
        events: Events<S, C>,
        _accounts: Accounts,
        relays: Relays,
    ) -> Self {
        Self::assemble(events, Some(relays), Arc::new(NoPendingProjections::new()))
    }
    pub fn with_accounts_publications_and_relays<P: PublicationStore>(
        events: Events<S, C>,
        _accounts: Accounts,
        publications: Publications<P, S, C>,
        relays: Relays,
    ) -> Self {
        Self::assemble(events, Some(relays), Arc::new(publications))
    }
    fn assemble(
        events: Events<S, C>,
        relays: Option<Relays>,
        pending_source: Arc<dyn PendingProjectionSource>,
    ) -> Self {
        let tasks = OwnedTasks::new();
        let relay_levels = RelayLevels::new(relays, Arc::clone(&tasks));
        let owner = Arc::new(Owner {
            events,
            relay_levels,
            tasks,
            pending_source,
            registry: Mutex::new(BTreeMap::new()),
            routing: Mutex::new(None),
            routes: Mutex::new(Vec::new()),
            next_route: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
        });
        let lifetime = Arc::new(OwnerLifetime {
            owner: Arc::clone(&owner),
        });
        Self {
            owner: Arc::downgrade(&owner),
            lifetime: Some(lifetime),
        }
    }

    /// Clones access for owner-internal routing work without extending the
    /// public execution lifetime.
    #[doc(hidden)]
    pub fn execution_clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
            lifetime: None,
        }
    }

    /// Stops admission and closes every retained subscription resource before
    /// returning. Awaiting the returned future proves every owned task future
    /// and its captured values have been dropped.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<S, C> {
        let tasks = self.owner.upgrade().map(|owner| {
            owner.shutdown();
            Arc::clone(&owner.tasks)
        });
        async move {
            if let Some(tasks) = tasks {
                tasks.completion().await;
            }
        }
    }

    fn shared_node(
        &self,
        query: Query<ErasedValue>,
        app: bool,
    ) -> Result<Option<Arc<Node<S, C>>>, S::Error> {
        let Some(owner) = self.owner.upgrade() else {
            return Ok(None);
        };
        if owner.shutdown.load(Ordering::Acquire) {
            return Ok(None);
        }
        let mut event_changes = owner.events.subscribe_changes();
        let mut relay_changes = owner.relay_levels.subscribe_changes();
        let mut pending_changes = owner.pending_source.subscribe_changes();
        event_changes.borrow_and_update();
        relay_changes.borrow_and_update();
        pending_changes.borrow_and_update();
        let node = Arc::new(Node {
            query: query.clone(),
            owner: Arc::clone(&owner),
            value: Value::new(SubscriptionState::empty()),
            demand: RwLock::new(BTreeMap::new()),
            app_retainers: AtomicUsize::new(0),
            transition: Mutex::new(NodeTransition::default()),
            initialization: Initialization {
                ready: Mutex::new(false),
                signal: Condvar::new(),
            },
            registered: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            main_task: Mutex::new(None),
            input_tasks: Mutex::new(BTreeMap::new()),
            projections: Mutex::new(Vec::new()),
        });
        let (node, initialize) = {
            let mut registry = owner
                .registry
                .lock()
                .expect("subscriptions registry poisoned");
            if owner.shutdown.load(Ordering::Acquire) {
                drop(registry);
                node.close();
                return Ok(None);
            }
            registry.retain(|_, entry| entry.any.strong_count() > 0);
            if let Some(existing) = registry
                .get(&query.id())
                .and_then(|entry| entry.any.upgrade())
                .and_then(|node| node.downcast::<Node<S, C>>().ok())
            {
                (existing, false)
            } else {
                let any: Arc<dyn Any + Send + Sync> = node.clone();
                let demand: Arc<dyn ErasedNode> = node.clone();
                registry.insert(
                    query.id(),
                    RegistryEntry {
                        any: Arc::downgrade(&any),
                        demand: Arc::downgrade(&demand),
                    },
                );
                node.registered.store(true, Ordering::Release);
                (node, true)
            }
        };
        let activated_app = app && node.app_retainers.fetch_add(1, Ordering::AcqRel) == 0;
        if initialize {
            while !node.recompute() {
                if node.closed.load(Ordering::Acquire) {
                    break;
                }
            }
            if !node.closed.load(Ordering::Acquire) {
                let weak = Arc::downgrade(&node);
                let future = async move {
                    loop {
                        tokio::select! {
                            changed = event_changes.changed() => if changed.is_err() { return },
                            changed = relay_changes.changed() => if changed.is_err() { return },
                            changed = pending_changes.changed() => if changed.is_err() { return },
                        }
                        let Some(node) = weak.upgrade() else { return };
                        node.recompute();
                    }
                };
                if let Ok(task) = owner.tasks.spawn(future) {
                    node.register_main_task(task);
                }
            }
            node.mark_ready();
        } else {
            node.wait_until_ready();
            if activated_app {
                node.refresh_demand_from_published_level();
            }
        }
        Ok(Some(node))
    }

    fn subscribe_support(
        &self,
        query: Query<ErasedValue>,
    ) -> Result<Option<SupportingSubscription>, S::Error> {
        Ok(self
            .shared_node(query, false)?
            .map(|node| SupportingSubscription { node }))
    }

    pub fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, S::Error>
    where
        T: Send + Sync + 'static,
    {
        let Some(node) = self.shared_node(query.clone().erase(), true)? else {
            let value = Value::new(SubscriptionState::empty());
            let view = value.live();
            value.close();
            return Ok(Subscription { query, view });
        };
        let view = Projection::create(node);
        Ok(Subscription { query, view })
    }
    pub fn refresh_relay_document(&self, relay: &RelayUrl) {
        if let Some(owner) = self.owner.upgrade() {
            owner.relay_levels.refresh_document(relay);
        }
    }
    pub fn read_demand(&self) -> Vec<ReadDemand> {
        let Some(owner) = self.owner.upgrade() else {
            return Vec::new();
        };
        let mut registry = owner
            .registry
            .lock()
            .expect("subscriptions registry poisoned");
        registry.retain(|_, entry| entry.any.strong_count() > 0);
        registry
            .values()
            .filter_map(|entry| entry.demand.upgrade())
            .flat_map(|node| node.read_demand())
            .collect()
    }
    pub fn subscribe_demand_changes(&self) -> watch::Receiver<u64> {
        self.owner.upgrade().map_or_else(
            || {
                let (signal, _) = watch::channel(0);
                signal.subscribe()
            },
            |owner| owner.relay_levels.subscribe_changes(),
        )
    }
    /// Installs the ordered pure router configuration executed by this owner.
    pub fn install_routing(&self, routers: impl Into<Routers>) {
        if let Some(owner) = self.owner.upgrade() {
            let next = routers.into();
            let (previous, rejected) = {
                let mut routing = owner.routing.lock().expect("routing lock poisoned");
                if owner.shutdown.load(Ordering::Acquire) {
                    (None, Some(next))
                } else {
                    (routing.replace(next), None)
                }
            };
            drop(previous);
            drop(rejected);
        }
    }

    /// Retains and executes one route through ordinary supporting queries.
    pub fn route(&self, request: RouteRequest) -> Route {
        let Some(owner) = self.owner.upgrade() else {
            let value = Value::new(RouteState::failed(
                RouteId::new(0),
                RouteFailure::OwnerClosed,
            ));
            let view = value.live();
            value.close();
            return Route::from_live(view);
        };
        if owner.shutdown.load(Ordering::Acquire) {
            let value = Value::new(RouteState::failed(
                RouteId::new(0),
                RouteFailure::OwnerClosed,
            ));
            let view = value.live();
            value.close();
            return Route::from_live(view);
        }
        let routers = owner
            .routing
            .lock()
            .expect("routing lock poisoned")
            .clone()
            .unwrap_or_default();
        owner.route(routers, request).handle()
    }

    pub fn active_nodes(&self) -> usize {
        let Some(owner) = self.owner.upgrade() else {
            return 0;
        };
        owner.cleanup();
        owner
            .registry
            .lock()
            .expect("subscriptions registry poisoned")
            .len()
    }
}

fn pending_level_for_requests(
    requests: &[EventRequest],
    projections: &[PendingProjection],
    accepted: &[EventRecord],
) -> (
    Vec<PendingProjection>,
    BTreeMap<EventId, BTreeSet<PublicationId>>,
) {
    let accepted_ids: BTreeSet<_> = accepted.iter().map(|record| record.event().id).collect();
    let mut pending = Vec::new();
    let mut accepted_publications = BTreeMap::new();
    for projection in projections.iter().filter(|projection| {
        requests
            .iter()
            .any(|request| pending_matches_request(request, projection))
    }) {
        if let Some(event_id) = projection.event_id().filter(|id| accepted_ids.contains(id)) {
            accepted_publications
                .entry(event_id)
                .or_insert_with(BTreeSet::new)
                .insert(projection.publication_id());
        } else {
            pending.push(projection.clone());
        }
    }
    pending.sort_by_key(PendingProjection::publication_id);
    (pending, accepted_publications)
}
fn pending_matches_request(request: &EventRequest, projection: &PendingProjection) -> bool {
    !matches!(request.source(), EventSource::OnlyFrom(_))
        && request
            .filters()
            .iter()
            .any(|filter| pending_matches_filter(filter, projection))
}
fn pending_matches_filter(filter: &Filter, projection: &PendingProjection) -> bool {
    if filter
        .ids
        .as_ref()
        .is_some_and(|ids| !projection.event_id().is_some_and(|id| ids.contains(&id)))
    {
        return false;
    }
    if filter
        .authors
        .as_ref()
        .is_some_and(|authors| !authors.contains(&projection.author()))
    {
        return false;
    }
    if filter
        .kinds
        .as_ref()
        .is_some_and(|kinds| !kinds.contains(&projection.kind()))
    {
        return false;
    }
    if filter.since.is_some_and(|since| {
        projection
            .created_at()
            .is_none_or(|created| created < since)
    }) {
        return false;
    }
    if filter.until.is_some_and(|until| {
        projection
            .created_at()
            .is_none_or(|created| created > until)
    }) {
        return false;
    }
    filter.generic_tags.iter().all(|(name, values)| {
        projection.tags().iter().any(|tag| {
            tag.kind() == name.as_char().to_string()
                && (values.is_empty()
                    || tag
                        .as_slice()
                        .iter()
                        .skip(1)
                        .any(|value| values.contains(value)))
        })
    })
}
impl<T> fmt::Debug for SubscriptionState<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SubscriptionState")
            .field("revision", &self.revision)
            .field("events_revision", &self.events_revision)
            .field("values", &self.accepted.values().len())
            .field("pending", &self.pending.len())
            .field("sources", &self.accepted.sources())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_store_memory::MemoryEventStore;

    struct CloseTasksOnDrop {
        tasks: Arc<OwnedTasks>,
        dropped: std::sync::mpsc::SyncSender<()>,
    }

    impl Future for CloseTasksOnDrop {
        type Output = ();

        fn poll(
            self: std::pin::Pin<&mut Self>,
            _context: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Self::Output> {
            std::task::Poll::Pending
        }
    }

    impl Drop for CloseTasksOnDrop {
        fn drop(&mut self) {
            self.tasks.close();
            self.dropped.send(()).unwrap();
        }
    }

    #[test]
    fn rejected_task_destructor_can_reenter_the_owner_gate() {
        let tasks = OwnedTasks::new();
        let worker_tasks = Arc::clone(&tasks);
        let (dropped, observed_drop) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            let future = CloseTasksOnDrop {
                tasks: Arc::clone(&worker_tasks),
                dropped,
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = worker_tasks.spawn(future);
            }));
            assert!(
                result.is_err(),
                "spawning without a Tokio runtime must fail"
            );
        });

        observed_drop
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("reentrant task destructor was not blocked by the admission gate");
        worker.join().unwrap();
    }

    #[test]
    fn closing_owner_during_initial_evaluation_installs_no_late_tasks() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let subscriptions = Subscriptions::new(events);
        let executor = subscriptions.execution_clone();
        let final_owner = Arc::new(Mutex::new(Some(subscriptions)));
        let captured_owner = Arc::clone(&final_owner);
        let evaluations = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&evaluations);
        let input = Value::new(0_u64);
        let query = Query::live(input.live()).filter_map(move |value| {
            counted.fetch_add(1, Ordering::SeqCst);
            let owner = captured_owner.lock().unwrap().take();
            drop(owner);
            Some(*value)
        });

        let node = executor.shared_node(query.erase(), true).unwrap().unwrap();

        assert!(node.closed.load(Ordering::Acquire));
        assert!(node.main_task.lock().unwrap().is_none());
        assert!(node.input_tasks.lock().unwrap().is_empty());
        input.set(1).unwrap();
        assert_eq!(evaluations.load(Ordering::SeqCst), 1);
    }
}
