//! Ordered route composition. The app's routers pick relays; consumers retain selections.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};

use fava_live::{Changes, Live, Value};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::RelayUrl;
use nostr::prelude::{Filter, Kind, PublicKey, Tags};
use tokio_util::task::TaskTracker;

/// What a read offers routers besides its filters: NIP-19 event references
/// whose relay hints a router may use.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoutedRead {
    event_references: BTreeSet<Nip19Event>,
}

impl RoutedRead {
    /// Captures event references whose relay hints are available to routers.
    pub fn with_event_references(event_references: impl IntoIterator<Item = Nip19Event>) -> Self {
        Self {
            event_references: event_references.into_iter().collect(),
        }
    }

    /// Returns the captured NIP-19 event references.
    pub fn event_references(&self) -> &BTreeSet<Nip19Event> {
        &self.event_references
    }
}

/// Immutable input for one retained route, passed to every router untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteRequest {
    Read(ReadRouteRequest),
    Publication(PublicationRouteRequest),
}

impl RouteRequest {
    pub fn read(filters: impl IntoIterator<Item = Filter>, routed: &RoutedRead) -> Self {
        Self::Read(ReadRouteRequest {
            filters: filters.into_iter().collect(),
            event_references: routed.event_references().iter().cloned().collect(),
        })
    }

    pub fn publication(
        author: PublicKey,
        kind: Kind,
        tags: Tags,
        content: impl Into<String>,
    ) -> Self {
        Self::Publication(PublicationRouteRequest {
            author,
            kind,
            tags,
            content: content.into(),
        })
    }

    pub fn as_read(&self) -> Option<&ReadRouteRequest> {
        match self {
            Self::Read(read) => Some(read),
            Self::Publication(_) => None,
        }
    }

    pub fn as_publication(&self) -> Option<&PublicationRouteRequest> {
        match self {
            Self::Publication(publication) => Some(publication),
            Self::Read(_) => None,
        }
    }
}

/// The complete filters and event references of one routed read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRouteRequest {
    filters: Arc<[Filter]>,
    event_references: Arc<[Nip19Event]>,
}
impl ReadRouteRequest {
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }
    pub fn event_references(&self) -> &[Nip19Event] {
        &self.event_references
    }
}

/// The event of one routed publication, before or after signing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationRouteRequest {
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    content: String,
}
impl PublicationRouteRequest {
    pub fn author(&self) -> PublicKey {
        self.author
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn tags(&self) -> &Tags {
        &self.tags
    }
    pub fn content(&self) -> &str {
        &self.content
    }
    /// The event's `p`-tagged public keys.
    pub fn recipients(&self) -> BTreeSet<PublicKey> {
        self.tags
            .iter()
            .filter_map(|tag| {
                let values = tag.as_slice();
                (values.first().is_some_and(|name| name == "p"))
                    .then(|| values.get(1))
                    .flatten()
                    .and_then(|value| PublicKey::parse(value).ok())
            })
            .collect()
    }
}

/// One relay a router picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub relay: RelayUrl,
    /// Reads: the filters to send on this relay.
    pub filters: Vec<Filter>,
    /// The pubkeys this relay covers for the request: authors on reads, the
    /// author or `p`-tagged recipients on publications. Empty covers no one
    /// specific; the relay is still included.
    pub covers: BTreeSet<PublicKey>,
}

/// An app-chosen router. Routers run in the order the app lists them.
pub trait Router: Send + Sync + 'static {
    /// Starts work for one whole request. Dropping the result stops it.
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;

    /// Synchronously stops admission and work; completion includes task destructors.
    /// The default is appropriate only for routers that start no work.
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(async {})
    }
}

/// A router's work for one request.
pub trait RouterWork: Send + Sync {
    /// Picks relays given what the routers before it picked in this pass.
    /// Answers from memory only: no network, no disk, no waiting.
    fn routes(&self, earlier: &[Destination]) -> Vec<Destination>;

    /// Wakes when `routes` may answer differently. `None` never changes.
    fn changes(&self) -> Option<Changes> {
        None
    }
}

/// The app's routers, in the order they run.
#[derive(Clone, Default)]
pub struct Routers(Vec<Arc<dyn Router>>);
impl Routers {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with<R: Router>(mut self, router: R) -> Self {
        self.0.push(Arc::new(router));
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteId(u64);
impl RouteId {
    pub const fn get(self) -> u64 {
        self.0
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteRevision(u64);
impl RouteRevision {
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A selected relay and, for reads, the filters to send there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectedDestination {
    relay: RelayUrl,
    filters: Arc<[Filter]>,
}
impl SelectedDestination {
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteState {
    id: RouteId,
    revision: RouteRevision,
    destinations: Arc<[SelectedDestination]>,
}
impl RouteState {
    pub fn id(&self) -> RouteId {
        self.id
    }
    pub fn revision(&self) -> RouteRevision {
        self.revision
    }
    pub fn destinations(&self) -> &[SelectedDestination] {
        &self.destinations
    }
}

#[derive(Clone)]
pub struct Route {
    view: Live<RouteState>,
    registration: Weak<Registration>,
}
impl Route {
    pub fn snapshot(&self) -> Arc<RouteState> {
        self.view.snapshot()
    }
    pub fn live(&self) -> Live<RouteState> {
        self.view.clone()
    }
    /// Non-retaining reference suitable for immutable query source observations.
    pub fn downgrade(&self) -> WeakRoute {
        WeakRoute(self.registration.clone())
    }
}
#[derive(Clone)]
pub struct WeakRoute(Weak<Registration>);
impl WeakRoute {
    pub fn upgrade(&self) -> Option<Route> {
        self.0.upgrade().map(|registration| registration.handle())
    }
}

struct Work {
    works: Vec<Box<dyn RouterWork>>,
}
struct RouteTransition {
    closed: bool,
    starting: bool,
    refresh_epoch: u64,
    work: Option<Arc<Work>>,
    selected: BTreeMap<RelayUrl, BTreeSet<Filter>>,
    tasks: Vec<tokio::task::AbortHandle>,
}
struct Registration {
    owner: Weak<Owner>,
    request: RouteRequest,
    value: Value<RouteState>,
    transition: Mutex<RouteTransition>,
}

impl Registration {
    fn handle(self: &Arc<Self>) -> Route {
        Route {
            view: self.value.live().retain_registration(Arc::clone(self)),
            registration: Arc::downgrade(self),
        }
    }
    fn start(self: &Arc<Self>, routers: &Routers) {
        {
            let mut state = self.transition.lock().expect("route transition poisoned");
            if state.closed || state.starting {
                return;
            }
            state.starting = true;
        }
        // Every router call is outside both engine and route transition locks.
        let work = Arc::new(Work {
            works: routers
                .0
                .iter()
                .map(|router| router.open(&self.request))
                .collect(),
        });
        // Establish cursors before the first pass so a coalesced update cannot
        // vanish between opening and subscription.
        let cursors: Vec<_> = work
            .works
            .iter()
            .filter_map(|work| work.changes())
            .collect();
        let mut prepared = Some(work);
        let installed = {
            let mut state = self.transition.lock().expect("route transition poisoned");
            if state.closed {
                false
            } else {
                state.work = prepared.take();
                true
            }
        };
        drop(prepared);
        if !installed {
            return;
        }
        self.refresh();
        for mut changes in cursors {
            if changes.is_closed() {
                continue;
            }
            let weak = Arc::downgrade(self);
            let future = async move {
                loop {
                    let changed = changes.changed().await;
                    let Some(route) = weak.upgrade() else {
                        return;
                    };
                    route.refresh();
                    if changed.is_err() {
                        return;
                    }
                }
            };
            let Some(owner) = self.owner.upgrade() else {
                self.close();
                return;
            };
            let tracked = {
                let state = owner.state.lock().expect("routing owner poisoned");
                if state.closed {
                    None
                } else {
                    Some(owner.tasks.track_future(future))
                }
            };
            let Some(tracked) = tracked else {
                self.close();
                return;
            };
            let task = tokio::spawn(tracked).abort_handle();
            let rejected = {
                let mut state = self.transition.lock().expect("route transition poisoned");
                if state.closed {
                    Some(task)
                } else {
                    state.tasks.push(task);
                    None
                }
            };
            if let Some(task) = rejected {
                task.abort();
            }
        }
    }
    /// One ordered pass: each router sees what the routers before it picked;
    /// every pick is added and nothing already selected is removed.
    fn refresh(&self) {
        let (work, epoch) = {
            let mut state = self.transition.lock().expect("route transition poisoned");
            state.refresh_epoch += 1;
            (state.work.clone(), state.refresh_epoch)
        };
        let Some(work) = work else {
            return;
        };
        let mut earlier: Vec<Destination> = Vec::new();
        for router in &work.works {
            let picked = router.routes(&earlier);
            earlier.extend(picked);
        }
        let notification = {
            let mut state = self.transition.lock().expect("route transition poisoned");
            if state.closed
                || state.refresh_epoch != epoch
                || !state
                    .work
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &work))
            {
                return;
            }
            let mut changed = false;
            for destination in earlier {
                let filters = state.selected.entry(destination.relay).or_insert_with(|| {
                    changed = true;
                    BTreeSet::new()
                });
                for filter in destination.filters {
                    changed |= filters.insert(filter);
                }
            }
            if !changed {
                None
            } else {
                let destinations: Arc<[_]> = state
                    .selected
                    .iter()
                    .map(|(relay, filters)| SelectedDestination {
                        relay: relay.clone(),
                        filters: filters.iter().cloned().collect(),
                    })
                    .collect();
                let previous = self.value.snapshot();
                self.value
                    .replace(RouteState {
                        id: previous.id,
                        revision: RouteRevision(previous.revision.0 + 1),
                        destinations,
                    })
                    .ok()
            }
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }
    fn close(&self) {
        let (work, tasks) = {
            let mut state = self.transition.lock().expect("route transition poisoned");
            if state.closed {
                return;
            }
            state.closed = true;
            (state.work.take(), std::mem::take(&mut state.tasks))
        };
        for task in tasks {
            task.abort();
        }
        drop(work);
        self.value.close();
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.close();
    }
}

struct OwnerState {
    closed: bool,
    routers: Option<Routers>,
    routes: Vec<Weak<Registration>>,
    next: u64,
}
struct Owner {
    state: Mutex<OwnerState>,
    tasks: TaskTracker,
}
impl Owner {
    /// Closes every route and drops the routers, so a router holding an owner
    /// that holds this engine cannot keep that owner alive.
    fn stop(&self) -> Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>> {
        let (routes, routers) = {
            let mut state = self.state.lock().expect("routing owner poisoned");
            state.closed = true;
            (std::mem::take(&mut state.routes), state.routers.take())
        };
        self.tasks.close();
        for route in routes.into_iter().filter_map(|route| route.upgrade()) {
            route.close();
        }
        routers
            .into_iter()
            .flat_map(|routers| routers.0)
            .map(|router| router.shutdown())
            .collect()
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        drop(self.stop());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallError {
    AlreadyInstalled,
    Closed,
}

/// One shared routing owner. Routes opened before installation stay empty
/// until the app's routers arrive.
#[derive(Clone)]
pub struct Routing {
    owner: Arc<Owner>,
}
impl Default for Routing {
    fn default() -> Self {
        Self::new()
    }
}
impl Routing {
    pub fn new() -> Self {
        Self {
            owner: Arc::new(Owner {
                state: Mutex::new(OwnerState {
                    closed: false,
                    routers: None,
                    routes: Vec::new(),
                    next: 0,
                }),
                tasks: TaskTracker::new(),
            }),
        }
    }
    pub fn install(&self, routers: Routers) -> Result<(), InstallError> {
        let (routes, reservation) = {
            let mut state = self.owner.state.lock().expect("routing owner poisoned");
            if state.closed {
                return Err(InstallError::Closed);
            }
            if state.routers.is_some() {
                return Err(InstallError::AlreadyInstalled);
            }
            state.routers = Some(routers.clone());
            (
                state
                    .routes
                    .iter()
                    .filter_map(Weak::upgrade)
                    .collect::<Vec<_>>(),
                self.owner.tasks.token(),
            )
        };
        for route in routes {
            route.start(&routers);
        }
        drop(reservation);
        Ok(())
    }
    pub fn route(&self, request: RouteRequest) -> Route {
        let (registration, routers, reservation, closed) = {
            let mut state = self.owner.state.lock().expect("routing owner poisoned");
            let id = RouteId(state.next);
            state.next += 1;
            let registration = Arc::new(Registration {
                owner: Arc::downgrade(&self.owner),
                request,
                value: Value::new(RouteState {
                    id,
                    revision: RouteRevision::default(),
                    destinations: Arc::from([]),
                }),
                transition: Mutex::new(RouteTransition {
                    closed: false,
                    starting: false,
                    refresh_epoch: 0,
                    work: None,
                    selected: BTreeMap::new(),
                    tasks: Vec::new(),
                }),
            });
            state.routes.retain(|route| route.strong_count() != 0);
            if !state.closed {
                state.routes.push(Arc::downgrade(&registration));
            }
            (
                registration,
                state.routers.clone(),
                (!state.closed).then(|| self.owner.tasks.token()),
                state.closed,
            )
        };
        let route = registration.handle();
        if closed {
            registration.close();
        } else if let Some(routers) = routers {
            registration.start(&routers);
        }
        drop(reservation);
        route
    }
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        let completions = self.owner.stop();
        let tasks = self.owner.tasks.clone();
        async move {
            for completion in completions {
                completion.await;
            }
            tasks.wait().await;
        }
    }
}

#[cfg(test)]
mod tests;
