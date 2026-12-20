//! Ordered route composition. The app's routers pick relays; consumers retain selections.
#![doc = include_str!("../README.md")]

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

use fava_live::{Changes, Live, Value};
use fava_primitives::{
    Event, FilterSnapshot, KIND_COMMENT, KIND_CONTACT_LIST, PublicKey, RelayUrl,
};

/// Immutable input for one retained route, passed to every router untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteRequest {
    /// A read's filters.
    Read(ReadRouteRequest),
    /// The retained event snapshot a publication's route was opened with.
    Publication(Arc<Event>),
}

impl RouteRequest {
    /// A read: its filters.
    pub fn read(filters: impl IntoIterator<Item = FilterSnapshot>) -> Self {
        Self::Read(ReadRouteRequest {
            filters: filters.into_iter().collect(),
        })
    }

    /// The retained event at route opening, shared unchanged with routers.
    pub fn publication(event: impl Into<Event>) -> Self {
        Self::Publication(Arc::new(event.into()))
    }

    /// This request as a read, or `None` for a publication.
    pub fn as_read(&self) -> Option<&ReadRouteRequest> {
        match self {
            Self::Read(read) => Some(read),
            Self::Publication(_) => None,
        }
    }

    /// This request's retained event, or `None` for a read.
    pub fn as_publication(&self) -> Option<&Event> {
        match self {
            Self::Publication(publication) => Some(publication),
            Self::Read(_) => None,
        }
    }
}

/// The complete filters of one routed read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRouteRequest {
    filters: Arc<[FilterSnapshot]>,
}
impl ReadRouteRequest {
    /// The filters this read was opened with.
    pub fn filters(&self) -> &[FilterSnapshot] {
        &self.filters
    }
}

/// Maximum number of distinct valid recipient public keys routed for a publication.
/// Events carrying 5 or more (`> MAX_INBOX_RECIPIENTS`) skip recipient inbox routing.
const MAX_INBOX_RECIPIENTS: usize = 4;

/// The event's recipient public keys used for publication inbox routing.
///
/// Returns an empty set for `kind:3` contact lists and replaceable lists (`10_000..=19_999`),
/// or when 5 or more distinct valid recipient pubkeys are present (at most 4 allowed).
/// Reads lowercase `"p"` tags on all other kinds, plus uppercase `"P"` tags on `kind:1111`
/// NIP-22 comments only (counted together toward the `< 5` limit).
pub fn recipients(event: &Event) -> BTreeSet<PublicKey> {
    if matches!(event.kind, KIND_CONTACT_LIST | 10_000..=19_999) {
        return BTreeSet::new();
    }
    let include_root_author = event.kind == KIND_COMMENT;
    let mut keys = BTreeSet::new();
    for tag in event.tags.iter() {
        let values = tag.as_slice();
        let matches_tag = values
            .first()
            .is_some_and(|name| name == "p" || (include_root_author && name == "P"));
        if !matches_tag {
            continue;
        }
        let Some(key) = values
            .get(1)
            .and_then(|value| PublicKey::from_hex(value).ok())
        else {
            continue;
        };
        keys.insert(key);
        if keys.len() > MAX_INBOX_RECIPIENTS {
            return BTreeSet::new();
        }
    }
    keys
}

/// One relay a router picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// The relay this router picked.
    pub relay: RelayUrl,
    /// Reads: the filters to send on this relay.
    pub filters: Vec<FilterSnapshot>,
    /// The pubkeys this relay covers for the request: authors or `#p`-tagged
    /// pubkeys on reads, and the author or `p`-tagged recipients on
    /// publications. Empty covers no one specific; the relay is still included.
    pub covers: BTreeSet<PublicKey>,
}

/// An app-chosen router. Routers run in the order the app lists them.
pub trait Router: Send + Sync + 'static {
    /// Starts work for one whole request. Dropping the result stops it.
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;
}

/// Destinations and discovery completion from one router state read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterObservation {
    /// The relays this router picked in this state read.
    pub destinations: Vec<Destination>,
    /// Discovery has finished; the current destinations can be used before then.
    pub finished: bool,
}

/// A router's work for one request.
pub trait RouterWork: Send + Sync {
    /// Picks relays given what the routers before it picked in this pass.
    /// Answers from memory only: no network, no disk, no waiting.
    /// Destinations and discovery completion come from the same state read.
    fn routes(&self, earlier: &[Destination]) -> RouterObservation;

    /// Wakes when `routes` may answer differently. `None` never changes.
    fn changes(&self) -> Option<Changes> {
        None
    }
}

/// The app's routers, in the order they run.
#[derive(Clone, Default)]
pub struct Routers(Vec<Installed>);

/// One router, kept as the router it runs as and as the value `FavaRouting::router` downcasts.
#[derive(Clone)]
struct Installed {
    router: Arc<dyn Router>,
    typed: Arc<dyn Any + Send + Sync>,
}

impl Routers {
    /// An empty router list.
    pub fn new() -> Self {
        Self::default()
    }
    /// Appends a router, to run after every router already added.
    pub fn with<R: Router>(mut self, router: R) -> Self {
        let router = Arc::new(router);
        self.0.push(Installed {
            router: router.clone(),
            typed: router,
        });
        self
    }
}

/// A plain counter that increases whenever a route's destinations or completion actually
/// changed; it carries no other meaning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteRevision(u64);
impl RouteRevision {
    /// The counter value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A selected relay and, for reads, the filters to send there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectedDestination {
    relay: RelayUrl,
    filters: Arc<[FilterSnapshot]>,
}
impl SelectedDestination {
    /// The selected relay.
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    /// The deduplicated union of every filter any router sent this relay; empty for publications.
    pub fn filters(&self) -> &[FilterSnapshot] {
        &self.filters
    }
}

/// One retained route's current destinations and discovery completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteState {
    revision: RouteRevision,
    destinations: Arc<[SelectedDestination]>,
    finished: bool,
}
impl RouteState {
    /// This state's revision; increases only when `destinations` or `finished` actually changed.
    pub fn revision(&self) -> RouteRevision {
        self.revision
    }
    /// Every router's work has finished, so `destinations` is complete. False
    /// until routers are installed.
    pub fn finished(&self) -> bool {
        self.finished
    }
    /// The currently selected relays, ordered by relay URL. Usable before `finished()`.
    pub fn destinations(&self) -> &[SelectedDestination] {
        &self.destinations
    }
}

/// A retained route for one read or publication. Holding it keeps its router work, and the
/// background task waking it, alive; dropping the last handle drops both.
#[derive(Clone)]
pub struct Route {
    view: Live<RouteState>,
    registration: Weak<Registration>,
}
impl Route {
    /// The current destinations and completion, read once.
    pub fn snapshot(&self) -> Arc<RouteState> {
        self.view.snapshot()
    }
    /// A live view to await further updates on, instead of polling `snapshot()`.
    pub fn live(&self) -> Live<RouteState> {
        self.view.clone()
    }
    /// Non-retaining reference suitable for immutable query source observations.
    pub fn downgrade(&self) -> WeakRoute {
        WeakRoute(self.registration.clone())
    }
}
/// A non-retaining reference to a route, from `Route::downgrade()`.
#[derive(Clone)]
pub struct WeakRoute(Weak<Registration>);
impl WeakRoute {
    /// The route, if some other handle still retains it.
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
    selected: BTreeMap<RelayUrl, BTreeSet<FilterSnapshot>>,
    tasks: Vec<tokio::task::AbortHandle>,
}
struct Registration {
    request: RouteRequest,
    value: Value<RouteState>,
    transition: Mutex<RouteTransition>,
}

impl Registration {
    fn handle(self: &Arc<Self>) -> Route {
        Route {
            view: self.value.live().keep_alive(Arc::clone(self)),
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
                .map(|installed| installed.router.open(&self.request))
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
            let task = tokio::spawn(future).abort_handle();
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
        let mut finished = true;
        for router in &work.works {
            let observation = router.routes(&earlier);
            finished &= observation.finished;
            earlier.extend(observation.destinations);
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
            let previous = self.value.snapshot();
            let mut changed = previous.finished != finished;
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
                self.value
                    .set_notify_later(RouteState {
                        revision: RouteRevision(previous.revision.0 + 1),
                        destinations,
                        finished,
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
    routers: Option<Routers>,
    routes: Vec<Weak<Registration>>,
}
struct Owner {
    state: Mutex<OwnerState>,
}

/// One shared routing owner. Routes opened before installation stay empty
/// until the app's routers arrive, then `install` starts every route still retained:
///
/// ```rust
/// use std::collections::BTreeSet;
///
/// use fava_routing::{
///     Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, FavaRouting,
/// };
/// use fava_primitives::{FilterSnapshot, RelayUrl};
///
/// struct FixedRelay(RelayUrl);
/// impl Router for FixedRelay {
///     fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
///         Box::new(FixedRelayWork {
///             relay: self.0.clone(),
///             filters: request.as_read().map(|read| read.filters().to_vec()).unwrap_or_default(),
///         })
///     }
/// }
/// struct FixedRelayWork { relay: RelayUrl, filters: Vec<FilterSnapshot> }
/// impl RouterWork for FixedRelayWork {
///     fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
///         RouterObservation {
///             destinations: vec![Destination {
///                 relay: self.relay.clone(),
///                 filters: self.filters.clone(),
///                 covers: BTreeSet::new(),
///             }],
///             finished: true,
///         }
///     }
/// }
///
/// let relay: RelayUrl = "wss://app.example".parse().unwrap();
/// let routing = FavaRouting::new();
///
/// // Opened before `install`, this route retains its registration but starts empty.
/// let route = routing.route(RouteRequest::read([FilterSnapshot::new()]));
/// assert!(route.snapshot().destinations().is_empty());
///
/// // `install` starts every still-retained route against the newly installed routers.
/// routing.install(Routers::new().with(FixedRelay(relay.clone())));
/// assert_eq!(route.snapshot().destinations()[0].relay(), &relay);
/// ```
#[derive(Clone)]
pub struct FavaRouting {
    owner: Arc<Owner>,
}
impl Default for FavaRouting {
    fn default() -> Self {
        Self::new()
    }
}
impl FavaRouting {
    /// A routing owner with no routers installed yet.
    pub fn new() -> Self {
        Self {
            owner: Arc::new(Owner {
                state: Mutex::new(OwnerState {
                    routers: None,
                    routes: Vec::new(),
                }),
            }),
        }
    }
    /// Installs the app's routers, once. Panics if routers are already installed.
    pub fn install(&self, routers: Routers) {
        let installed = {
            let mut state = self.owner.state.lock().expect("routing owner poisoned");
            if state.routers.is_some() {
                Err("routers installed twice")
            } else {
                state.routers = Some(routers.clone());
                Ok(state
                    .routes
                    .iter()
                    .filter_map(Weak::upgrade)
                    .collect::<Vec<_>>())
            }
        };
        // Panics outside the lock, so misuse does not poison the owner.
        let routes = installed.unwrap_or_else(|misuse| panic!("{misuse}"));
        for route in routes {
            route.start(&routers);
        }
    }
    /// Whether this routing owner can still produce destinations: `true` before [`Self::install`]
    /// or when at least one router is installed, `false` once an empty [`Routers`] is installed.
    pub fn can_route(&self) -> bool {
        let state = self.owner.state.lock().expect("routing owner poisoned");
        state
            .routers
            .as_ref()
            .is_none_or(|routers| !routers.0.is_empty())
    }
    /// The installed router of type `R`, the first one in routing order, as a clone of the
    /// handle the app installed: for a router whose clones share state, a handle to the live
    /// router. `None` if no router of type `R` is installed, routers not installed yet included.
    pub fn router<R: Router + Clone>(&self) -> Option<R> {
        let state = self.owner.state.lock().expect("routing owner poisoned");
        state.routers.as_ref().and_then(|routers| {
            routers
                .0
                .iter()
                .find_map(|installed| installed.typed.downcast_ref::<R>().cloned())
        })
    }
    /// Opens a route for one read or publication, running the first pass against every
    /// currently installed router's in-memory state before returning.
    pub fn route(&self, request: RouteRequest) -> Route {
        let (registration, routers) = {
            let mut state = self.owner.state.lock().expect("routing owner poisoned");
            let registration = Arc::new(Registration {
                request,
                value: Value::new(RouteState {
                    revision: RouteRevision::default(),
                    destinations: Arc::from([]),
                    finished: false,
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
            state.routes.push(Arc::downgrade(&registration));
            (registration, state.routers.clone())
        };
        let route = registration.handle();
        if let Some(routers) = routers {
            registration.start(&routers);
        }
        route
    }
}

#[cfg(test)]
mod tests;
