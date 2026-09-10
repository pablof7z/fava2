//! Retained route composition. Routers own discovery; consumers retain selections.

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};

use fava_events::RelayUrl;
use fava_live::{Live, Value};
use fava_queries::RoutedRead;
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{Filter, Kind, PublicKey, Tags};
use tokio_util::task::TaskTracker;

/// Immutable input for one retained route.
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
        recipients: impl IntoIterator<Item = PublicKey>,
    ) -> Self {
        Self::Publication(PublicationRouteRequest {
            author,
            kind,
            tags,
            recipients: recipients.into_iter().collect(),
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

    fn portions(&self) -> Vec<RoutePortion> {
        match self {
            Self::Publication(publication) => {
                std::iter::once((publication.author, PublicationRole::Author))
                    .chain(
                        publication
                            .recipients
                            .iter()
                            .map(|person| (*person, PublicationRole::Recipient)),
                    )
                    .map(|(person, role)| RoutePortion::Publication {
                        request: publication.clone(),
                        person,
                        role,
                    })
                    .collect()
            }
            Self::Read(read) if read.filters.is_empty() => vec![RoutePortion::Read(read.clone())],
            Self::Read(read) => read
                .filters
                .iter()
                .flat_map(|filter| {
                    let filters = if filter.limit.is_none()
                        && filter
                            .authors
                            .as_ref()
                            .is_some_and(|authors| authors.len() > 1)
                    {
                        filter
                            .authors
                            .iter()
                            .flatten()
                            .map(|author| {
                                let mut narrow = filter.clone();
                                narrow.authors = Some(BTreeSet::from([*author]));
                                narrow
                            })
                            .collect::<Vec<_>>()
                    } else {
                        vec![filter.clone()]
                    };
                    filters
                        .into_iter()
                        .map(|filter| {
                            RoutePortion::Read(ReadRouteRequest {
                                filters: Arc::from([filter]),
                                event_references: Arc::clone(&read.event_references),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        }
    }
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationRouteRequest {
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    recipients: BTreeSet<PublicKey>,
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
    pub fn recipients(&self) -> &BTreeSet<PublicKey> {
        &self.recipients
    }
}

/// A person's publication role is not the authentication identity of a read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationRole {
    Author,
    Recipient,
}

/// One exact filter, or publication person/role, checked independently.
/// Limited multi-author filters remain indivisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutePortion {
    Read(ReadRouteRequest),
    Publication {
        request: PublicationRouteRequest,
        person: PublicKey,
        role: PublicationRole,
    },
}
impl RoutePortion {
    pub fn as_read(&self) -> Option<&ReadRouteRequest> {
        match self {
            Self::Read(read) => Some(read),
            Self::Publication { .. } => None,
        }
    }
    pub fn as_publication(&self) -> Option<&PublicationRouteRequest> {
        match self {
            Self::Publication { request, .. } => Some(request),
            Self::Read(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitialCheck {
    Checking,
    Succeeded,
    Failed,
}

/// Complete router-owned output for the supplied portion. Candidates accumulate
/// while the request is live; a failed check may later recover successfully.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterOutput {
    pub candidates: BTreeSet<RelayUrl>,
    pub check: InitialCheck,
}
impl RouterOutput {
    pub fn new(candidates: impl IntoIterator<Item = RelayUrl>, check: InitialCheck) -> Self {
        Self {
            candidates: candidates.into_iter().collect(),
            check,
        }
    }
    /// An immutable result with no active work (including non-applicability).
    pub fn fixed(candidates: impl IntoIterator<Item = RelayUrl>) -> Live<Self> {
        Value::new(Self::new(candidates, InitialCheck::Succeeded)).live()
    }
}

/// Routers own their lookups, result producer and request lifetime. Returned Live
/// clones must retain that request, never the public Subscriptions owner lifetime.
pub trait Router: Send + Sync + 'static {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput>;

    /// Synchronously stop admission/work; completion includes task destructors.
    /// Repeated calls must return completion of the same ended owner work.
    /// The default is appropriate only for implementations that start no work.
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(async {})
    }
}

#[derive(Clone)]
struct RouterEntry {
    router: Arc<dyn Router>,
    fallback: bool,
}

/// Installation explicitly assigns ordinary/fallback roles, independent of type.
#[derive(Clone, Default)]
pub struct Routers(Vec<RouterEntry>);
impl Routers {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with<R: Router>(mut self, router: R) -> Self {
        self.0.push(RouterEntry {
            router: Arc::new(router),
            fallback: false,
        });
        self
    }
    pub fn fallback<R: Router>(mut self, router: R) -> Self {
        self.0.push(RouterEntry {
            router: Arc::new(router),
            fallback: true,
        });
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

/// Exact selected relay/filter assignment, without router-policy metadata.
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

/// At most two ordinary and two fallback assignments per read portion over its
/// lifetime. Already acquired fallback does not consume ordinary capacity.
pub const MAX_SELECTED_RELAYS_PER_READ_PORTION: usize = 2;

struct PortionWork {
    portion: RoutePortion,
    outputs: Vec<(bool, Live<RouterOutput>)>,
}
struct Work {
    portions: Vec<PortionWork>,
}
struct RouteTransition {
    closed: bool,
    starting: bool,
    refresh_epoch: u64,
    work: Option<Arc<Work>>,
    selected: Vec<(BTreeSet<RelayUrl>, BTreeSet<RelayUrl>)>,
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
            portions: self
                .request
                .portions()
                .into_iter()
                .map(|portion| {
                    let outputs = routers
                        .0
                        .iter()
                        .map(|entry| (entry.fallback, entry.router.request(&portion)))
                        .collect();
                    PortionWork { portion, outputs }
                })
                .collect(),
        });
        // Establish cursors before the first reread so a coalesced update cannot
        // vanish between initialization and subscription.
        let cursors: Vec<_> = work
            .portions
            .iter()
            .flat_map(|portion| portion.outputs.iter().map(|(_, output)| output.changes()))
            .collect();
        let mut prepared = Some(work);
        let installed = {
            let mut state = self.transition.lock().expect("route transition poisoned");
            if state.closed {
                false
            } else {
                state.selected = vec![
                    (BTreeSet::new(), BTreeSet::new());
                    prepared.as_ref().expect("prepared work").portions.len()
                ];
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
    fn refresh(&self) {
        let (work, epoch) = {
            let mut state = self.transition.lock().expect("route transition poisoned");
            state.refresh_epoch += 1;
            (state.work.clone(), state.refresh_epoch)
        };
        let Some(work) = work else {
            return;
        };
        let levels: Vec<_> = work
            .portions
            .iter()
            .map(|portion| {
                portion
                    .outputs
                    .iter()
                    .map(|(fallback, output)| (*fallback, output.level()))
                    .collect::<Vec<_>>()
            })
            .collect();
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
            for ((portion, outputs), (ordinary, fallback)) in
                work.portions.iter().zip(&levels).zip(&mut state.selected)
            {
                let candidates: BTreeSet<_> = outputs
                    .iter()
                    .filter(|(fallback, _)| !fallback)
                    .flat_map(|(_, level)| level.value().candidates.iter().cloned())
                    .collect();
                let limit = if matches!(portion.portion, RoutePortion::Read(_)) {
                    MAX_SELECTED_RELAYS_PER_READ_PORTION
                } else {
                    usize::MAX
                };
                let available = limit.saturating_sub(ordinary.len());
                let additions: Vec<_> = candidates
                    .iter()
                    .filter(|relay| !ordinary.contains(*relay))
                    .take(available)
                    .cloned()
                    .collect();
                ordinary.extend(additions);
                if ordinary.is_empty()
                    && candidates.is_empty()
                    && outputs
                        .iter()
                        .filter(|(fallback, _)| !fallback)
                        .all(|(_, level)| level.value().check == InitialCheck::Succeeded)
                {
                    let available = limit.saturating_sub(fallback.len());
                    let candidates: BTreeSet<_> = outputs
                        .iter()
                        .filter(|(fallback, _)| *fallback)
                        .flat_map(|(_, level)| level.value().candidates.iter().cloned())
                        .collect();
                    let additions: Vec<_> = candidates
                        .into_iter()
                        .filter(|relay| !fallback.contains(relay))
                        .take(available)
                        .collect();
                    fallback.extend(additions);
                }
            }
            let destinations: BTreeSet<_> = work
                .portions
                .iter()
                .zip(&state.selected)
                .flat_map(|(portion, (ordinary, fallback))| {
                    ordinary
                        .union(fallback)
                        .map(|relay| SelectedDestination {
                            relay: relay.clone(),
                            filters: portion
                                .portion
                                .as_read()
                                .map(|read| Arc::clone(&read.filters))
                                .unwrap_or_else(|| Arc::from([])),
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            let previous = self.value.snapshot();
            let destinations: Arc<[_]> = destinations.into_iter().collect();
            if previous.destinations == destinations {
                None
            } else {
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
    fn stop(&self) -> Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>> {
        let (routes, routers) = {
            let mut state = self.state.lock().expect("routing owner poisoned");
            state.closed = true;
            (std::mem::take(&mut state.routes), state.routers.clone())
        };
        self.tasks.close();
        for route in routes.into_iter().filter_map(|route| route.upgrade()) {
            route.close();
        }
        routers
            .into_iter()
            .flat_map(|routers| routers.0)
            .map(|entry| entry.router.shutdown())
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

/// One shared routing owner. New instances await a deliberate installation;
/// absent configuration never means successful empty discovery.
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
                    selected: Vec::new(),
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
