//! Relay demand for an observation's live filters.
#![doc = include_str!("../README.md")]

use fava_event_model::EventSettledCallback;
use fava_live::{Live, Value};
use fava_primitives::{
    Event, FilterSnapshot, PublicKey, RelayUrl, SingleLetterTag, is_addressable, is_replaceable,
};
use fava_relay::{Relay, Req, ReqOptions, ReqProgress};
use fava_routing::{FavaRouting, Route, RouteRequest};
use fava_scope::Scope;
use lru::LruCache;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::time::Instant;

/// How many recent relay checks `FavaSubscriptions` remembers unless told otherwise.
pub const DEFAULT_RECENT_CHECK_CAPACITY: NonZeroUsize = NonZeroUsize::new(100_000).unwrap();

/// Hears an `EVENT` frame on one of the subscription's requests, once `fava-events` handled its
/// event: the handle, the verified event and the relay it was seen on.
pub type EventSeenHook = Arc<dyn Fn(&RelayRequests, &Arc<Event>, &RelayUrl) + Send + Sync>;
/// Hears the `EOSE` of one of the subscription's requests, or that a relay was skipped: the handle
/// and the relay.
pub type RelayHook = Arc<dyn Fn(&RelayRequests, &RelayUrl) + Send + Sync>;
/// Hears the `CLOSED` of one of the subscription's requests: the handle, the relay and its message.
pub type ClosedHook = Arc<dyn Fn(&RelayRequests, &RelayUrl, &str) + Send + Sync>;

/// The conversation callbacks of one subscription. All run on the event worker (`on_event_seen`
/// as the continuation of its event, the others through the `settled` input of
/// [`FavaSubscriptions::new`]), so they arrive in one order with its work, and never under a
/// lock of this crate. They live on the subscription's demand and are not called after it
/// closes.
#[derive(Clone, Default)]
pub struct Hooks {
    /// A relay sent an `EVENT` frame on a relay subscription one of this subscription's requests
    /// references and `fava-events` handled its event: the verified event, repeats included (the
    /// held copy). A broader open request that covers this one carries events outside its filters,
    /// and an event can arrive twice from one relay on two requests it references; check the event
    /// when only matches matter. Not called for an event that is invalid, deleted or expired.
    pub on_event_seen: Option<EventSeenHook>,
    /// A relay sent `EOSE` on one of this subscription's requests, on the current connection. A
    /// request that joins one that already had it hears this at once. Can repeat per connection.
    pub on_eose: Option<RelayHook>,
    /// A relay closed one of this subscription's requests with this `CLOSED` message. Not terminal:
    /// a reconnect rewrites the request, and this can run again.
    pub on_closed: Option<ClosedHook>,
    /// The relay was wanted but not asked: a recent check covers everything wanted from it (see
    /// [`SubscribeInput::accepted_staleness`]). Can repeat, and a later refresh can overturn it by
    /// asking the relay.
    pub on_skipped: Option<RelayHook>,
}

/// Everything [`FavaSubscriptions::subscribe`] needs for one subscription.
#[derive(Clone)]
pub struct SubscribeInput {
    /// The live filter set an observation exposes.
    pub filters: Live<Vec<FilterSnapshot>>,
    /// A fixed snapshot, not itself live: a scope change means subscribing again.
    pub scope: Scope,
    /// How old a relay check may be for that relay not to be asked again; `None` asks always.
    pub accepted_staleness: Option<Duration>,
    /// Whether this subscription's requests may share a wire `REQ` with equal ones.
    pub groupable: bool,
    /// What the subscription hears of its requests.
    pub hooks: Hooks,
}

impl SubscribeInput {
    /// Input for `filters` under `scope`: always asks, shares requests, hears nothing.
    pub fn new(filters: Live<Vec<FilterSnapshot>>, scope: Scope) -> Self {
        Self {
            filters,
            scope,
            accepted_staleness: None,
            groupable: true,
            hooks: Hooks::default(),
        }
    }
}

/// One remembered relay check: a relay and a replaceable event's address.
#[derive(Clone, PartialEq, Eq, Hash)]
struct CheckKey {
    relay: RelayUrl,
    kind: u16,
    author: PublicKey,
    d: Option<String>,
}

/// The addresses a filter's EOSE vouches for, per author.
struct Addresses {
    list: Vec<(u16, Option<String>)>,
    /// Every kind of the filter yielded an address.
    complete: bool,
}

/// The addresses `filter` yields, or `None` when it yields none.
fn addresses(filter: &FilterSnapshot) -> Option<Addresses> {
    let (Some(kinds), Some(authors)) = (&filter.kinds, &filter.authors) else {
        return None;
    };
    if kinds.is_empty()
        || authors.is_empty()
        || filter.ids.is_some()
        || filter.limit.is_some()
        || filter.since.is_some()
        || filter.until.is_some()
    {
        return None;
    }
    let d = match filter.generic_tags.len() {
        0 => None,
        1 => Some(filter.generic_tags.get(&SingleLetterTag::LOWERCASE_D)?),
        _ => return None,
    };
    let mut list = Vec::new();
    let mut complete = true;
    for kind in kinds {
        match d {
            None if is_replaceable(*kind) => list.push((*kind, None)),
            Some(values) if is_addressable(*kind) && !values.is_empty() => {
                list.extend(values.iter().map(|value| (*kind, Some(value.clone()))));
            }
            _ => complete = false,
        }
    }
    (!list.is_empty()).then_some(Addresses { list, complete })
}

/// Whether `filters` ask for `author`'s `address`.
fn holds(filters: &[FilterSnapshot], author: &PublicKey, address: &(u16, Option<String>)) -> bool {
    filters.iter().any(|filter| {
        filter
            .authors
            .as_ref()
            .is_some_and(|authors| authors.contains(author))
            && addresses(filter).is_some_and(|found| found.list.contains(address))
    })
}

/// When each relay last finished showing a replaceable address, in memory.
struct Checks {
    latest: Mutex<LruCache<CheckKey, Instant>>,
}

impl Checks {
    fn new(capacity: NonZeroUsize) -> Self {
        Self {
            latest: Mutex::new(LruCache::new(capacity)),
        }
    }

    fn record(&self, relay: &RelayUrl, filters: &[FilterSnapshot], at: Instant) {
        let mut latest = self.latest.lock().expect("recent checks lock poisoned");
        for filter in filters {
            let (Some(found), Some(authors)) = (addresses(filter), &filter.authors) else {
                continue;
            };
            for author in authors {
                for (kind, d) in &found.list {
                    latest.put(
                        CheckKey {
                            relay: relay.clone(),
                            kind: *kind,
                            author: *author,
                            d: d.clone(),
                        },
                        at,
                    );
                }
            }
        }
    }

    /// `filters` less the authors whose every address was checked on `relay` within
    /// `staleness`. An author the subscription already `held` there stays. A filter that yields
    /// no address for one of its kinds is kept whole.
    fn narrow(
        &self,
        relay: &RelayUrl,
        filters: Vec<FilterSnapshot>,
        held: &[FilterSnapshot],
        staleness: Duration,
    ) -> Vec<FilterSnapshot> {
        let now = Instant::now();
        let mut latest = self.latest.lock().expect("recent checks lock poisoned");
        filters
            .into_iter()
            .filter_map(|filter| {
                let Some(found) = addresses(&filter).filter(|found| found.complete) else {
                    return Some(filter);
                };
                let authors = filter.authors.as_ref()?;
                let keep: BTreeSet<PublicKey> = authors
                    .iter()
                    .filter(|author| {
                        found.list.iter().any(|address| {
                            holds(held, author, address)
                                || !latest
                                    .get(&CheckKey {
                                        relay: relay.clone(),
                                        kind: address.0,
                                        author: **author,
                                        d: address.1.clone(),
                                    })
                                    .is_some_and(|at| {
                                        now.saturating_duration_since(*at) <= staleness
                                    })
                        })
                    })
                    .copied()
                    .collect();
                (!keep.is_empty()).then_some(FilterSnapshot {
                    authors: Some(keep),
                    ..filter
                })
            })
            .collect()
    }
}

/// One relay a subscription currently asks something of: the connection holding the REQ, the
/// filters sent there, and that REQ's own progress.
///
/// `relay` is the `fava_relay::Relay` the REQ was opened on, so `relay.connection()` and
/// `relay.connect_error()` are the status of that connection and `relay.url()` is its URL. A `Pending` `progress` while `connection()` is
/// not `Connected` is a REQ waiting for the relay to come online. Holding `relay` keeps the connection
/// handle, not the REQ.
///
/// `filters` can be narrower than the subscription's own filters, when routing narrowed what one
/// relay in particular needs to be asked. Keeping `progress` does not keep the underlying
/// `fava_relay::Req`: `RelayRequests` owns it, and once it releases the `Req` (a refilter that no
/// longer asks this relay, `RelayRequests::close`, or the last drop) `progress` reads closed with
/// its last value.
///
/// See [`FavaSubscriptions::subscribe`]'s example, which reads a `RelayRequest` out of the
/// `RelayRequests` it returns.
#[derive(Clone)]
pub struct RelayRequest {
    /// The relay connection this REQ was opened on.
    pub relay: Relay,
    /// The filters this subscription asked of `relay`. What the wire carries is
    /// `Relay::subscriptions()`: an open request that covers these may carry more, and writes
    /// nothing new.
    pub filters: Arc<[FilterSnapshot]>,
    /// This relay's own `fava_relay::Req` progress.
    pub progress: Live<ReqProgress>,
}
type RelayFor = dyn Fn(&RelayUrl) -> Relay + Send + Sync;
struct HeldRequest {
    relay: Relay,
    filters: Arc<[FilterSnapshot]>,
    request: Arc<Req>,
}
struct Requests {
    /// `None` once closed.
    held: Mutex<Option<BTreeMap<RelayUrl, HeldRequest>>>,
    live: Value<Arc<[RelayRequest]>>,
    checks: Arc<Checks>,
    callbacks: Arc<Callbacks>,
    settled: EventSettledCallback,
    groupable: bool,
}

/// The subscription's hooks and the way back to its handle. The handle is held weakly, so a hook
/// stored on a request does not keep the subscription alive.
struct Callbacks {
    hooks: Hooks,
    owner: Weak<Owner>,
    /// Set when the subscription closes: a hook still queued then is not called.
    closed: AtomicBool,
}

impl Callbacks {
    /// Calls `f` with the subscription's handle, unless it closed or was dropped meanwhile.
    fn with_handle(&self, f: impl FnOnce(&RelayRequests, &Hooks)) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        f(&RelayRequests { owner }, &self.hooks);
    }

    /// The options of a request to `relay`: its hooks add the relay's URL and the handle.
    fn options(self: &Arc<Self>, relay: &RelayUrl, groupable: bool) -> ReqOptions {
        let hooks = &self.hooks;
        ReqOptions {
            groupable,
            on_event_seen: hooks.on_event_seen.is_some().then(|| {
                let (callbacks, relay) = (Arc::clone(self), relay.clone());
                Arc::new(move |event: &Arc<Event>| {
                    callbacks.with_handle(|handle, hooks| {
                        if let Some(hook) = &hooks.on_event_seen {
                            hook(handle, event, &relay);
                        }
                    });
                }) as _
            }),
            on_eose: hooks.on_eose.is_some().then(|| {
                let (callbacks, relay) = (Arc::clone(self), relay.clone());
                Arc::new(move || {
                    callbacks.with_handle(|handle, hooks| {
                        if let Some(hook) = &hooks.on_eose {
                            hook(handle, &relay);
                        }
                    });
                }) as _
            }),
            on_closed: hooks.on_closed.is_some().then(|| {
                let (callbacks, relay) = (Arc::clone(self), relay.clone());
                Arc::new(move |message: &str| {
                    callbacks.with_handle(|handle, hooks| {
                        if let Some(hook) = &hooks.on_closed {
                            hook(handle, &relay, message);
                        }
                    });
                }) as _
            }),
        }
    }
}

/// Records a check for a REQ that had EOSE, then lets it go.
fn release(checks: &Checks, relay: &RelayUrl, held: &HeldRequest, at: Instant) {
    if held.request.progress().snapshot().eose {
        checks.record(relay, &held.filters, at);
    }
}

/// The owner of relay demand for every subscription an app opens.
///
/// A cheap, `Clone` handle onto a shared `fava_routing::FavaRouting` and a relay factory callback
/// supplied at construction, called to get or create a relay for one relay URL
/// whenever demand needs it — whether that factory pools relays or builds a fresh one each time
/// is entirely its own choice, not this crate's.
///
/// `FavaSubscriptions` holds no subscription state itself: each call to `subscribe` creates and owns
/// its own demand. It does remember, in memory and for every subscription it opens, when each
/// relay last finished showing a replaceable event's address (see
/// [`SubscribeInput::accepted_staleness`]).
#[derive(Clone)]
pub struct FavaSubscriptions {
    routing: FavaRouting,
    relay_for: Arc<RelayFor>,
    settled: EventSettledCallback,
    checks: Arc<Checks>,
}

impl FavaSubscriptions {
    /// Creates a subscription owner over `routing` (shared across every subscription it opens),
    /// `relay_for`, called to get or create the `fava_relay::Relay` for one relay URL
    /// whenever a subscription actually needs to ask that relay for something, and `settled`,
    /// which orders a skipped relay's hook after the event worker's work, like the relays' own
    /// `EventInput::settled`.
    ///
    /// See [`FavaSubscriptions::subscribe`]'s example, which constructs a `FavaSubscriptions` this way
    /// before using it.
    pub fn new(
        routing: FavaRouting,
        relay_for: Arc<RelayFor>,
        settled: EventSettledCallback,
    ) -> Self {
        Self {
            routing,
            relay_for,
            settled,
            checks: Arc::new(Checks::new(DEFAULT_RECENT_CHECK_CAPACITY)),
        }
    }

    /// Sets how many recent relay checks are remembered (default
    /// [`DEFAULT_RECENT_CHECK_CAPACITY`]); the least recently used is forgotten first. Call it
    /// before opening subscriptions: it starts an empty memory.
    #[must_use]
    pub fn with_recent_check_capacity(mut self, capacity: NonZeroUsize) -> Self {
        self.checks = Arc::new(Checks::new(capacity));
        self
    }

    /// Opens relay demand for `filters` under `scope`, returning the `RelayRequests` handle that
    /// keeps it alive.
    ///
    /// `filters` is the same live filter set an observation exposes; `scope` is a fixed snapshot,
    /// not itself live — a scope change means calling `subscribe` again. This never fails: a
    /// relay-level problem only ever shows up inside one `RelayRequest`'s own `progress`, not as
    /// an error from `subscribe` itself. See the crate documentation for exactly what gets sent
    /// where, and when demand changes as filters, routes or the scope's relay set move.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// # use std::sync::Arc;
    /// # use fava_live::Value;
    /// # use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
    /// # use fava_routing::FavaRouting;
    /// # use fava_scope::Scope;
    /// # use fava_subscriptions::{FavaSubscriptions, SubscribeInput};
    /// # use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
    /// #
    /// # struct Offline;
    /// # impl Transport for Offline {
    /// #     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
    /// #         Box::pin(async { Err(TransportError::new("offline")) })
    /// #     }
    /// #     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
    /// #         Box::pin(async { Ok(None) })
    /// #     }
    /// # }
    /// #
    /// # let relay = RelayUrl::parse("wss://relay.example").unwrap();
    /// let subscriptions = FavaSubscriptions::new(
    ///     FavaRouting::new(),
    ///     Arc::new(|url| Relay::new(url.clone(), Arc::new(Offline), fava_event_model::EventInput { record: Arc::new(|_, _| {}), settled: Arc::new(|task| task()) })),
    ///     Arc::new(|task| task()),
    /// );
    /// let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    /// let scope = Scope::default().with_exclusive_relays([relay.clone()]);
    ///
    /// let subscription = subscriptions.subscribe(SubscribeInput::new(filters.live(), scope));
    /// let requests = subscription.requests();
    /// assert_eq!(requests.snapshot()[0].relay.url(), &relay);
    /// assert_eq!(requests.snapshot()[0].filters.as_ref(), &[FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    ///
    /// // Refiltering moves the relay's held REQ to the new filters.
    /// let mut changes = requests.changes();
    /// filters.set(vec![FilterSnapshot::new().kind(KIND_METADATA)]).unwrap();
    /// changes.changed().await.unwrap();
    /// assert_eq!(
    ///     requests.snapshot()[0].filters.as_ref(),
    ///     &[FilterSnapshot::new().kind(KIND_METADATA)]
    /// );
    /// # }
    /// ```
    ///
    /// With `accepted_staleness: Some(d)`, a relay is asked only for the authors whose
    /// replaceable address (`kind:author`, or `kind:author:d` for an addressable kind with `#d`)
    /// was not checked on that relay within `d`. A check is recorded when a subscription releases
    /// or moves a relay's REQ that had EOSE, whether or not it accepts staleness. A filter that
    /// names anything else (`ids`, `limit`, `since`, `until`, other tags, a kind that is neither
    /// replaceable nor addressable with `#d`) is sent whole; a filter is never split. A relay left
    /// with nothing to ask gets no REQ and hears `on_skipped`. Nothing polls: a skipped pair is not
    /// asked later when its check ages.
    ///
    /// The handle exists before any request opens, so `input.hooks` receive it from the first
    /// call on.
    pub fn subscribe(&self, input: SubscribeInput) -> RelayRequests {
        let SubscribeInput {
            filters,
            scope,
            accepted_staleness: staleness,
            groupable,
            hooks,
        } = input;
        let mut filter_changes = filters.changes();
        let current = sendable(&filters.snapshot());
        let mut route = (scope.uses_routers() && !current.is_empty())
            .then(|| self.routing.route(RouteRequest::read(current.clone())));
        let owner = Arc::new_cyclic(|owner| Owner {
            demands: Arc::new(Requests {
                held: Mutex::new(Some(BTreeMap::new())),
                live: Value::new(Arc::from([])),
                checks: Arc::clone(&self.checks),
                callbacks: Arc::new(Callbacks {
                    hooks,
                    owner: owner.clone(),
                    closed: AtomicBool::new(false),
                }),
                settled: Arc::clone(&self.settled),
                groupable,
            }),
            task: Mutex::new(None),
        });
        let demands = Arc::clone(&owner.demands);
        // The cursor comes before the first refresh: a route that picks more relays while that
        // refresh reads it must still wake the task. A cursor made after would count that pick
        // as already seen.
        let mut route_changes = route.as_ref().map(|route| route.live().changes());
        refresh(
            &current,
            &scope,
            route.as_ref(),
            &self.relay_for,
            &demands,
            staleness,
        );
        let routing = self.routing.clone();
        let relay_for = Arc::clone(&self.relay_for);
        let retained = Arc::clone(&demands);
        let task = scope.uses_relays().then(|| tokio::spawn(async move {
            loop {
                let inputs_changed = tokio::select! {
                    result = filter_changes.changed() => if result.is_err() { return; } else { true },
                    result = async { match &mut route_changes { Some(changes) => changes.changed().await, None => std::future::pending().await } } => if result.is_err() { return; } else { false },
                };
                let current = sendable(&filters.snapshot());
                if inputs_changed && scope.uses_routers() {
                    route = (!current.is_empty()).then(|| routing.route(RouteRequest::read(current.clone())));
                    route_changes = route.as_ref().map(|route| route.live().changes());
                }
                refresh(&current, &scope, route.as_ref(), &relay_for, &retained, staleness);
            }
        }));
        *owner
            .task
            .lock()
            .expect("subscription refilter task lock poisoned") = task;
        RelayRequests { owner }
    }
}

/// `filters` less those that match nothing, which are never routed or sent.
fn sendable(filters: &[FilterSnapshot]) -> Vec<FilterSnapshot> {
    filters
        .iter()
        .filter(|filter| !filter.matches_nothing())
        .cloned()
        .collect()
}

fn refresh(
    filters: &[FilterSnapshot],
    scope: &Scope,
    route: Option<&Route>,
    relay_for: &Arc<RelayFor>,
    demand_set: &Requests,
    staleness: Option<Duration>,
) {
    let mut wanted = BTreeMap::<RelayUrl, Vec<FilterSnapshot>>::new();
    if scope.uses_relays() && !filters.is_empty() {
        for relay in scope.work_relays() {
            add_filters(&mut wanted, relay.clone(), filters.to_vec());
        }
        if scope.uses_routers()
            && let Some(route) = route
        {
            for destination in route.snapshot().destinations() {
                add_filters(
                    &mut wanted,
                    destination.relay().clone(),
                    destination.filters().to_vec(),
                );
            }
        }
    }
    let mut guard = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
    // Closed: an in-flight refilter must not open a REQ again.
    let Some(held) = guard.as_mut() else {
        return;
    };
    // Relays wanted but not asked because a recent check covers everything wanted from them.
    let mut skipped = Vec::new();
    if let Some(staleness) = staleness {
        wanted = wanted
            .into_iter()
            .filter_map(|(relay, filters)| {
                let current = held.get(&relay).map_or(&[][..], |held| &held.filters[..]);
                let narrowed = demand_set
                    .checks
                    .narrow(&relay, filters, current, staleness);
                if narrowed.is_empty() {
                    skipped.push(relay);
                    None
                } else {
                    Some((relay, narrowed))
                }
            })
            .collect();
    }
    let now = Instant::now();
    // A relay no longer wanted drops its REQ; a held relay's REQ is moved to its new filters by
    // `fava-relay`, which decides what that means on the wire.
    held.retain(|relay, request| {
        let keep = wanted.contains_key(relay);
        if !keep {
            release(&demand_set.checks, relay, request, now);
        }
        keep
    });
    // `set_filters` and `request` can run `fava-relay` callbacks inline (a late joiner's `on_eose`
    // through an inline `settled`), and a callback may close this subscription, which takes the
    // lock. They run unlocked: the moves and opens are decided here, then applied below.
    let mut moves = Vec::new();
    let mut opens = Vec::new();
    for (relay, filters) in wanted {
        if let Some(existing) = held.get_mut(&relay) {
            if existing.filters.as_ref() != filters.as_slice() {
                release(&demand_set.checks, &relay, existing, now);
            }
            moves.push((Arc::clone(&existing.request), filters.clone()));
            existing.filters = filters.into();
        } else {
            opens.push((relay, filters));
        }
    }
    drop(guard);
    for (request, filters) in moves {
        request.set_filters(filters);
    }
    let opened = opens
        .into_iter()
        .map(|(relay, filters)| {
            let connection = relay_for(&relay);
            let request = connection.request(
                filters.clone(),
                demand_set.callbacks.options(&relay, demand_set.groupable),
            );
            (
                relay,
                HeldRequest {
                    relay: connection,
                    filters: filters.into(),
                    request: Arc::new(request),
                },
            )
        })
        .collect::<Vec<_>>();
    let mut guard = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
    // Closed meanwhile: the new `Req`s drop here, so none is left open.
    let Some(held) = guard.as_mut() else {
        return;
    };
    held.extend(opened);
    let current = held
        .values()
        .map(|held| RelayRequest {
            relay: held.relay.clone(),
            filters: Arc::clone(&held.filters),
            progress: held.request.progress(),
        })
        .collect::<Arc<[RelayRequest]>>();
    // Published under the lock, so a close cannot interleave between the check and this.
    let _ = demand_set.live.set(current);
    drop(guard);
    // Queued after the unlock, through the event worker, so a skip joins the one callback order.
    if demand_set.callbacks.hooks.on_skipped.is_some() {
        for relay in skipped {
            let callbacks = Arc::clone(&demand_set.callbacks);
            (demand_set.settled)(Box::new(move || {
                callbacks.with_handle(|handle, hooks| {
                    if let Some(hook) = &hooks.on_skipped {
                        hook(handle, &relay);
                    }
                });
            }));
        }
    }
}
fn add_filters(
    wanted: &mut BTreeMap<RelayUrl, Vec<FilterSnapshot>>,
    relay: RelayUrl,
    filters: Vec<FilterSnapshot>,
) {
    let demand = wanted.entry(relay).or_default();
    for filter in filters {
        if !demand.contains(&filter) {
            demand.push(filter);
        }
    }
}
struct Owner {
    demands: Arc<Requests>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}
impl Owner {
    fn close(&self) {
        // Hooks still queued behind the event worker are not called after a close.
        self.demands.callbacks.closed.store(true, Ordering::Release);
        if let Some(task) = self
            .task
            .lock()
            .expect("subscription refilter task lock poisoned")
            .take()
        {
            task.abort();
        }
        let mut held = self
            .demands
            .held
            .lock()
            .expect("subscription demands lock poisoned");
        // Dropping the map drops every `Req`, which detaches it and wakes its relay.
        if let Some(released) = held.take() {
            let now = Instant::now();
            for (relay, request) in &released {
                release(&self.demands.checks, relay, request, now);
            }
        }
        let _ = self.demands.live.set(Arc::from([]));
        self.demands.live.close();
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.close();
    }
}
/// One subscription's relay demand: which relays it currently asks something of, and with what
/// filters. It retains only routing and relay demand; event results live in
/// `fava-observations`'s `Observation`, not here.
///
/// Dropping every clone of its `requests()` value (and the `RelayRequests` itself) stops the
/// background refilter task, if any, and drops every currently held `fava_relay::Req`.
#[derive(Clone)]
pub struct RelayRequests {
    owner: Arc<Owner>,
}
impl RelayRequests {
    /// Releases this subscription's relay demand now, however many values from it an app still
    /// holds.
    ///
    /// Every held `fava_relay::Req` is dropped (its relay is told to close the REQ), the refilter
    /// task ends, no hook is called afterwards (one still queued is not called), and `requests()`
    /// publishes an empty set and closes. A refilter already running cannot open a REQ afterwards.
    /// Calling it again does nothing; dropping the last holder closes the same way. Safe to call
    /// from a hook.
    pub fn close(&self) {
        self.owner.close();
    }

    /// Returns the relays this subscription is currently asking something of, and the exact
    /// filters sent to each. After [`Self::close`] it reads empty and is closed.
    ///
    /// The returned `Live` value retains this `RelayRequests`'s whole owner for as long as it (or
    /// any clone of it) is kept, even after the `RelayRequests` value itself is dropped. Changing
    /// this subscription's live filters updates it once refiltering completes. See
    /// [`FavaSubscriptions::subscribe`]'s example, which obtains a `RelayRequests` and reads both an
    /// initial and a refiltered `RelayRequest` through this method.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.owner
            .demands
            .live
            .live()
            .keep_alive(Arc::clone(&self.owner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE};
    use fava_relay::{BoxFuture, ReqState, Transport, TransportError, TransportSession};

    struct Offline;
    impl Transport for Offline {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            Box::pin(async { Err(TransportError::new("offline")) })
        }
        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    #[test]
    fn local_only_filters_need_neither_relay_nor_tokio_runtime() {
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(|_| panic!("local read created relay")),
            Arc::new(|task| task()),
        );
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_use_relays(false);
        assert!(
            owner
                .subscribe(SubscribeInput::new(filters.live(), scope))
                .requests()
                .snapshot()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn request_names_the_connection_the_factory_returned() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let made = Relay::new(
            relay.clone(),
            Arc::new(Offline),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        );
        let handed_out = made.clone();
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |_| handed_out.clone()),
            Arc::new(|task| task()),
        );
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope));
        let requests = subscription.requests();
        let request = requests.snapshot()[0].clone();
        assert_eq!(request.relay.url(), &relay);
        assert!(request.relay.connection().ptr_eq(&made.connection()));
        assert_ne!(
            *request.relay.connection().snapshot(),
            fava_relay::Connection::Connected
        );
        assert_eq!(request.progress.snapshot().state, ReqState::Pending);
    }

    #[tokio::test]
    async fn refilter_moves_held_req_and_empty_filters_release_demand() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(|url| {
                Relay::new(
                    url.clone(),
                    Arc::new(Offline),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope));
        let requests = subscription.requests();
        assert_eq!(requests.snapshot()[0].relay.url(), &relay);
        let before = Arc::as_ptr(
            &subscription
                .owner
                .demands
                .held
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()[&relay]
                .request,
        );
        let mut changes = requests.changes();
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        changes.changed().await.unwrap();
        let after = Arc::as_ptr(
            &subscription
                .owner
                .demands
                .held
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()[&relay]
                .request,
        );
        assert_eq!(before, after, "a held REQ is moved, not replaced");
        assert_eq!(
            requests.snapshot()[0].filters.as_ref(),
            &[FilterSnapshot::new().kind(KIND_METADATA)]
        );
        filters.set(vec![]).unwrap();
        changes.changed().await.unwrap();
        assert!(requests.snapshot().is_empty());
    }

    #[tokio::test]
    async fn a_filter_that_matches_nothing_is_not_sent() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(|url| {
                Relay::new(
                    url.clone(),
                    Arc::new(Offline),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let mut nobody = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        nobody.authors = Some(Default::default());
        let filters = Value::new(vec![nobody.clone()]);
        let scope = Scope::default().with_exclusive_relays([relay]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope));
        let requests = subscription.requests();
        assert!(requests.snapshot().is_empty());
        let mut changes = requests.changes();
        filters
            .set(vec![nobody, FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        changes.changed().await.unwrap();
        assert_eq!(
            requests.snapshot()[0].filters.as_ref(),
            &[FilterSnapshot::new().kind(KIND_METADATA)]
        );
    }

    type Connection = (RelayUrl, tokio::sync::oneshot::Sender<TransportSession>);

    /// Hands each connection attempt to the test, which answers it with a session.
    struct Answered(tokio::sync::mpsc::UnboundedSender<Connection>);
    impl Transport for Answered {
        fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let (session, answer) = tokio::sync::oneshot::channel();
            let sent = self.0.send((relay, session));
            Box::pin(async move {
                sent.map_err(|_| TransportError::new("test stopped"))?;
                answer.await.map_err(|_| TransportError::new("refused"))
            })
        }
        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct Writer(tokio::sync::mpsc::UnboundedSender<fava_relay::ClientMessage>);
    impl fava_relay::TransportConnection for Writer {
        fn close(&self) {}
        fn write(
            &self,
            message: fava_relay::ClientMessage,
        ) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(message);
            Box::pin(async move { sent.map_err(|_| TransportError::new("closed")) })
        }
    }

    /// Accepts the next connection and returns its relay, the REQ's subscription id and the
    /// sender for the relay's replies.
    async fn accept(
        connections: &mut tokio::sync::mpsc::UnboundedReceiver<Connection>,
    ) -> (
        RelayUrl,
        String,
        tokio::sync::mpsc::Sender<Result<fava_relay::RelayMessage, TransportError>>,
    ) {
        let (relay, session) = connections.recv().await.unwrap();
        let (written, mut outbound) = tokio::sync::mpsc::unbounded_channel();
        let (replies, incoming) = tokio::sync::mpsc::channel(4);
        assert!(
            session
                .send(TransportSession {
                    connection: Arc::new(Writer(written)),
                    incoming,
                })
                .is_ok()
        );
        match outbound.recv().await.unwrap() {
            fava_relay::ClientMessage::Req {
                subscription_id, ..
            } => (relay, subscription_id, replies),
            message => panic!("expected a REQ, got {message:?}"),
        }
    }

    type Heard = Arc<Mutex<Vec<String>>>;

    /// Hooks that write what they hear, with the relay's host, into one list.
    fn listening() -> (Heard, Hooks) {
        let heard = Heard::default();
        let (seen, eose, closed, skipped) = (
            Arc::clone(&heard),
            Arc::clone(&heard),
            Arc::clone(&heard),
            Arc::clone(&heard),
        );
        (
            heard,
            Hooks {
                on_event_seen: Some(Arc::new(move |_, event, relay| {
                    seen.lock()
                        .unwrap()
                        .push(format!("seen {} {relay}", event.id));
                })),
                on_eose: Some(Arc::new(move |_, relay| {
                    eose.lock().unwrap().push(format!("eose {relay}"));
                })),
                on_closed: Some(Arc::new(move |_, relay, message| {
                    closed
                        .lock()
                        .unwrap()
                        .push(format!("closed {relay} {message}"));
                })),
                on_skipped: Some(Arc::new(move |_, relay| {
                    skipped.lock().unwrap().push(format!("skipped {relay}"));
                })),
            },
        )
    }

    async fn heard_len(heard: &Heard, len: usize) {
        while heard.lock().unwrap().len() < len {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn hooks_hear_each_relays_conversation_with_the_relay_url() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let transport = Arc::new(Answered(connect));
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |url| {
                Relay::new(
                    url.clone(),
                    transport.clone(),
                    fava_event_model::EventInput {
                        // A worker that accepts every event.
                        record: Arc::new(|record, then| {
                            if let Some(then) = then {
                                then(Some(record.event));
                            }
                        }),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let second = RelayUrl::parse("wss://second.example").unwrap();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([first.clone(), second.clone()]);
        let (heard, hooks) = listening();
        let _subscription = owner.subscribe(SubscribeInput {
            hooks,
            ..SubscribeInput::new(filters.live(), scope)
        });

        let one = accept(&mut connections).await;
        let other = accept(&mut connections).await;
        let note = fava_test_support::TestAccount::new("alice")
            .note("hi", 1)
            .await;
        one.2
            .send(Ok(fava_relay::RelayMessage::Event {
                subscription_id: one.1.clone(),
                event: note.clone(),
            }))
            .await
            .unwrap();
        one.2
            .send(Ok(fava_relay::RelayMessage::Eose {
                subscription_id: one.1.clone(),
            }))
            .await
            .unwrap();
        other
            .2
            .send(Ok(fava_relay::RelayMessage::Closed {
                subscription_id: other.1.clone(),
                message: "rate-limited: slow down".into(),
            }))
            .await
            .unwrap();
        heard_len(&heard, 3).await;
        let mut got = heard.lock().unwrap().clone();
        assert_eq!(
            got[..2],
            [
                format!("seen {} {}", note.id, one.0),
                format!("eose {}", one.0)
            ]
        );
        got.remove(0);
        got.remove(0);
        assert_eq!(got, [format!("closed {} rate-limited: slow down", other.0)]);
    }

    #[tokio::test]
    async fn a_hook_can_close_the_subscription_and_the_check_is_still_recorded() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let transport = Arc::new(Answered(connect));
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |url| {
                Relay::new(
                    url.clone(),
                    transport.clone(),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let relay = url("r1");
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let profile = Value::new(vec![
            FilterSnapshot::new().kind(KIND_METADATA).author(key(1)),
        ]);
        let closed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&closed);
        let _subscription = owner.subscribe(SubscribeInput {
            hooks: Hooks {
                on_eose: Some(Arc::new(move |handle, _| {
                    handle.close();
                    flag.store(true, Ordering::Release);
                })),
                ..Hooks::default()
            },
            ..SubscribeInput::new(profile.live(), scope.clone())
        });
        let (_, id, replies) = accept(&mut connections).await;
        replies
            .send(Ok(fava_relay::RelayMessage::Eose {
                subscription_id: id,
            }))
            .await
            .unwrap();
        while !closed.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
        // The close ran inside on_eose; the REQ had EOSE, so it counts as a check.
        let (heard, hooks) = listening();
        let probe = owner.subscribe(SubscribeInput {
            accepted_staleness: Some(Duration::from_secs(3600)),
            hooks,
            ..SubscribeInput::new(profile.live(), scope)
        });
        assert!(probe.requests().snapshot().is_empty());
        heard_len(&heard, 1).await;
        assert_eq!(*heard.lock().unwrap(), [format!("skipped {relay}")]);
    }
    #[tokio::test]
    async fn a_late_joiners_inline_on_eose_can_close_while_the_subscription_opens() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let relay = Relay::new(
            url("r1"),
            Arc::new(Answered(connect)),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                // Inline: a late joiner's `on_eose` runs inside `Relay::request`.
                settled: Arc::new(|task| task()),
            },
        );
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |_| relay.clone()),
            Arc::new(|task| task()),
        );
        let scope = Scope::default().with_exclusive_relays([url("r1")]);
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let first = owner.subscribe(SubscribeInput::new(filters.live(), scope.clone()));
        let (_, id, replies) = accept(&mut connections).await;
        replies
            .send(Ok(fava_relay::RelayMessage::Eose {
                subscription_id: id,
            }))
            .await
            .unwrap();
        while !first.requests().snapshot()[0].progress.snapshot().eose {
            tokio::task::yield_now().await;
        }
        // A plain thread, not `spawn_blocking`: a deadlocked one does not hold up the runtime's
        // shutdown, so the timeout below fails the test instead of hanging it.
        let (opened, joiner) = tokio::sync::oneshot::channel();
        let runtime = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            let _runtime = runtime.enter();
            let _ = opened.send(owner.subscribe(SubscribeInput {
                hooks: Hooks {
                    on_eose: Some(Arc::new(|handle, _| handle.close())),
                    ..Hooks::default()
                },
                ..SubscribeInput::new(filters.live(), scope)
            }));
        });
        let second = tokio::time::timeout(Duration::from_secs(5), joiner)
            .await
            .expect("subscribe deadlocked on its own lock")
            .unwrap();
        assert!(second.requests().snapshot().is_empty());
    }

    #[tokio::test]
    async fn close_releases_the_req_while_values_are_held_and_is_idempotent() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let transport = Arc::new(Answered(connect));
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |url| {
                Relay::new(
                    url.clone(),
                    transport.clone(),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope));
        let requests = subscription.requests();
        let held = requests.snapshot()[0].clone();

        // Accept the connection by hand to read the messages written after the REQ.
        let (connected, session) = connections.recv().await.unwrap();
        assert_eq!(connected, relay);
        let (written, mut outbound) = tokio::sync::mpsc::unbounded_channel();
        let (_replies, incoming) = tokio::sync::mpsc::channel(4);
        assert!(
            session
                .send(TransportSession {
                    connection: Arc::new(Writer(written)),
                    incoming,
                })
                .is_ok()
        );
        let id = match outbound.recv().await.unwrap() {
            fava_relay::ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected a REQ, got {message:?}"),
        };

        subscription.close();
        match outbound.recv().await.unwrap() {
            fava_relay::ClientMessage::Close { subscription_id } => assert_eq!(subscription_id, id),
            message => panic!("expected a CLOSE, got {message:?}"),
        }
        assert!(requests.snapshot().is_empty());
        assert!(
            requests.changes().changed().await.is_err(),
            "requests() is closed"
        );
        assert_eq!(held.relay.url(), &relay);

        // A refilter after close opens nothing.
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        tokio::task::yield_now().await;
        assert!(subscription.owner.demands.held.lock().unwrap().is_none());
        subscription.close();
        drop(requests);
    }

    fn key(byte: u8) -> PublicKey {
        PublicKey::from_hex(&format!("{byte:02x}").repeat(32)).unwrap()
    }

    fn url(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    /// Never connects, and keeps no timer that paused time could advance.
    struct Silent;
    impl Transport for Silent {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            Box::pin(std::future::pending())
        }
        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    /// A router that sends each author's part of a read to that author's relays.
    struct Placed(Vec<(PublicKey, Vec<RelayUrl>)>);
    struct PlacedWork(Vec<(PublicKey, Vec<RelayUrl>)>, Vec<FilterSnapshot>);
    impl fava_routing::Router for Placed {
        fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
            let filters = request.as_read().unwrap().filters().to_vec();
            Box::new(PlacedWork(self.0.clone(), filters))
        }
    }
    impl fava_routing::RouterWork for PlacedWork {
        fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
            let mut by_relay = BTreeMap::<RelayUrl, BTreeSet<PublicKey>>::new();
            for (author, relays) in &self.0 {
                for relay in relays {
                    by_relay.entry(relay.clone()).or_default().insert(*author);
                }
            }
            fava_routing::RouterObservation {
                destinations: by_relay
                    .into_iter()
                    .map(|(relay, authors)| fava_routing::Destination {
                        relay,
                        filters: self
                            .1
                            .iter()
                            .map(|filter| FilterSnapshot {
                                authors: Some(authors.clone()),
                                ..filter.clone()
                            })
                            .collect(),
                        covers: authors,
                    })
                    .collect(),
                finished: true,
            }
        }
    }

    fn sent(subscription: &RelayRequests, relay: &RelayUrl) -> Option<BTreeSet<PublicKey>> {
        subscription
            .requests()
            .snapshot()
            .iter()
            .find(|request| request.relay.url() == relay)
            .map(|request| request.filters[0].authors.clone().unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn accepted_staleness_asks_each_relay_only_for_authors_not_checked_there() {
        let (alice, bob, carol) = (key(1), key(2), key(3));
        let (r1, r2, r3) = (url("r1"), url("r2"), url("r3"));
        let routing = FavaRouting::new();
        routing.install(fava_routing::Routers::new().with(Placed(vec![
            (alice, vec![r1.clone()]),
            (bob, vec![r1.clone(), r2.clone()]),
            (carol, vec![r1.clone(), r3.clone()]),
        ])));
        let owner = FavaSubscriptions::new(
            routing,
            Arc::new(|url| {
                Relay::new(
                    url.clone(),
                    Arc::new(Silent),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let profile = |author| FilterSnapshot::new().kind(KIND_METADATA).author(author);
        let check = |relay: &RelayUrl, author| {
            owner
                .checks
                .record(relay, &[profile(author)], Instant::now());
        };
        // carol was checked on r1 and r3 a day ago, alice on r1 ten seconds ago.
        check(&r1, carol);
        check(&r3, carol);
        tokio::time::advance(Duration::from_secs(24 * 3600 - 10)).await;
        check(&r1, alice);
        tokio::time::advance(Duration::from_secs(10)).await;

        let filters = Value::new(vec![
            FilterSnapshot::new()
                .kind(KIND_METADATA)
                .authors([alice, bob, carol]),
        ]);
        let scope = Scope::default();
        let stale = owner.subscribe(SubscribeInput {
            accepted_staleness: Some(Duration::from_secs(3600)),
            ..SubscribeInput::new(filters.live(), scope.clone())
        });
        assert_eq!(sent(&stale, &r1), Some(BTreeSet::from([bob, carol])));
        assert_eq!(sent(&stale, &r2), Some(BTreeSet::from([bob])));
        assert_eq!(sent(&stale, &r3), Some(BTreeSet::from([carol])));

        // Without the option every relay is asked for everyone it serves.
        let always = owner.subscribe(SubscribeInput::new(filters.live(), scope));
        assert_eq!(
            sent(&always, &r1),
            Some(BTreeSet::from([alice, bob, carol]))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_released_req_with_eose_is_a_check_and_a_covered_relay_is_skipped() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let transport = Arc::new(Answered(connect));
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |url| {
                Relay::new(
                    url.clone(),
                    transport.clone(),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
            }),
            Arc::new(|task| task()),
        );
        let relay = url("r1");
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let alice = key(1);
        let profile = Value::new(vec![
            FilterSnapshot::new().kind(KIND_METADATA).author(alice),
        ]);
        let accepting = |hooks| SubscribeInput {
            accepted_staleness: Some(Duration::from_secs(3600)),
            hooks,
            ..SubscribeInput::new(profile.live(), scope.clone())
        };

        // No EOSE yet: closing records nothing.
        let first = owner.subscribe(SubscribeInput::new(profile.live(), scope.clone()));
        first.close();
        let (heard, hooks) = listening();
        let asked = owner.subscribe(accepting(hooks));
        assert!(heard.lock().unwrap().is_empty(), "nothing was skipped");
        assert!(
            sent(&asked, &relay).is_some(),
            "an unfinished REQ is no check"
        );
        asked.close();
        tokio::task::yield_now().await;
        while connections.try_recv().is_ok() {}

        // EOSE, then close: a check.
        let second = owner.subscribe(SubscribeInput::new(profile.live(), scope.clone()));
        let (_, id, replies) = accept(&mut connections).await;
        replies
            .send(Ok(fava_relay::RelayMessage::Eose {
                subscription_id: id,
            }))
            .await
            .unwrap();
        let mut progress = second.requests().snapshot()[0].progress.clone();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
        second.close();

        let (heard, hooks) = listening();
        let covered = owner.subscribe(accepting(hooks));
        assert!(
            covered.requests().snapshot().is_empty(),
            "no relay left to ask"
        );
        assert_eq!(*heard.lock().unwrap(), [format!("skipped {relay}")]);
        // Aged past the accepted staleness, the relay is asked again.
        tokio::time::advance(Duration::from_secs(3601)).await;
        let (heard, hooks) = listening();
        let aged = owner.subscribe(accepting(hooks));
        assert!(sent(&aged, &relay).is_some());
        assert!(heard.lock().unwrap().is_empty());
        // A subscription that accepts nothing asks regardless.
        assert!(
            sent(
                &owner.subscribe(SubscribeInput::new(profile.live(), scope.clone())),
                &relay
            )
            .is_some()
        );
    }

    #[test]
    fn filters_yield_check_addresses_only_when_eose_vouches_for_the_latest_version() {
        let alice = key(1);
        let yields =
            |filter: FilterSnapshot| addresses(&filter).map(|found| (found.list, found.complete));
        let post = || 30_023;
        assert_eq!(
            yields(FilterSnapshot::new().kind(KIND_METADATA).author(alice)),
            Some((vec![(KIND_METADATA, None)], true))
        );
        assert_eq!(
            yields(
                FilterSnapshot::new()
                    .kind(post())
                    .author(alice)
                    .identifier("p1")
            ),
            Some((vec![(post(), Some("p1".into()))], true))
        );
        assert!(yields(FilterSnapshot::new().kind(post()).author(alice)).is_none());
        assert_eq!(
            yields(
                FilterSnapshot::new()
                    .kinds([KIND_METADATA, KIND_TEXT_NOTE])
                    .author(alice)
            ),
            Some((vec![(KIND_METADATA, None)], false))
        );
        assert!(yields(FilterSnapshot::new().kind(KIND_METADATA)).is_none());
        assert!(
            yields(
                FilterSnapshot::new()
                    .kind(KIND_METADATA)
                    .author(alice)
                    .limit(1)
            )
            .is_none()
        );
        assert!(
            yields(
                FilterSnapshot::new()
                    .kind(KIND_METADATA)
                    .author(alice)
                    .hashtag("x")
            )
            .is_none()
        );
        assert!(yields(FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice)).is_none());
    }

    #[test]
    fn the_recent_check_memory_forgets_the_least_recently_used_key() {
        let checks = Checks::new(NonZeroUsize::new(2).unwrap());
        let relay = url("r1");
        let at = Instant::now();
        for byte in 1..=3 {
            checks.record(
                &relay,
                &[FilterSnapshot::new().kind(KIND_METADATA).author(key(byte))],
                at,
            );
        }
        let all = (1..=3).map(key).collect::<BTreeSet<_>>();
        let asked = checks.narrow(
            &relay,
            vec![FilterSnapshot::new().kind(KIND_METADATA).authors(all)],
            &[],
            Duration::from_secs(60),
        );
        assert_eq!(asked[0].authors, Some(BTreeSet::from([key(1)])));
    }
}
