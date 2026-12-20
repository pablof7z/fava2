//! Relay demand for an observation's live filters.
#![doc = include_str!("../README.md")]

use fava_event_model::EventSettledCallback;
use fava_live::{Live, Value};
use fava_primitives::{
    Event, FilterSnapshot, PublicKey, RelayUrl, SingleLetterTag, is_addressable, is_replaceable,
};
use fava_relay::{Relay, Req, ReqOptions, ReqProgress};
use fava_routing::{FavaRouting, Route, RouteRequest};
use fava_scope::{Scope, Session};
use lru::LruCache;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::time::Instant;

#[cfg(feature = "uniffi")]
pub mod uniffi;

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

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
/// [`FavaSubscriptions::builder`]), so they arrive in one order with its work, and never under a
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
    /// request that joins one that already had it hears this at once. While a request is held it can
    /// repeat per connection; with [`SubscribeInput::close_on_eose`] the request is released after
    /// its first `EOSE` (and this hook), so that relay does not repeat it.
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
    /// Whether each relay's request ends at that relay's `EOSE`: the subscription lets go of it
    /// then, and does not ask that relay again for the same wanted filters. See the crate
    /// documentation.
    pub close_on_eose: bool,
    /// What the subscription hears of its requests.
    pub hooks: Hooks,
}

impl SubscribeInput {
    /// Input for `filters` under `scope`: always asks, shares requests, keeps each request open
    /// after its `EOSE`, hears nothing.
    pub fn new(filters: Live<Vec<FilterSnapshot>>, scope: Scope) -> Self {
        Self {
            filters,
            scope,
            accepted_staleness: None,
            groupable: true,
            close_on_eose: false,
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
        let mut held_addresses = std::collections::HashSet::new();
        for filter in held {
            let (Some(authors), Some(found)) = (&filter.authors, addresses(filter)) else {
                continue;
            };
            for author in authors {
                for address in &found.list {
                    held_addresses.insert((*author, address.0, address.1.clone()));
                }
            }
        }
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
                            held_addresses.contains(&(**author, address.0, address.1.clone()))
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
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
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

/// Initial relay-read completion for a subscription started with `close_on_eose`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
pub enum Backfill {
    /// Routing is unresolved or an initial relay response is still outstanding.
    #[default]
    Pending,
    /// Routing finished without selecting a relay.
    NoRelays,
    /// Every selected relay sent EOSE or its filters were covered by an accepted recent check.
    Complete,
}
type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync;
struct HeldRequest {
    relay: Relay,
    /// What was sent: what is wanted from the relay less the authors a recent check covers.
    filters: Arc<[FilterSnapshot]>,
    request: Arc<Req>,
    /// Only with `close_on_eose`.
    completion: Option<Completion>,
}
/// What `close_on_eose` keeps on a request to tell when it finished.
struct Completion {
    /// What the route (or scope) wants from the relay, before `accepted_staleness` narrows it.
    wanted: Arc<[FilterSnapshot]>,
    /// One token per `Req`, set once its `on_eose` ran the user's hook. A `Req`'s filters never
    /// change, so the token always means one question.
    heard: Arc<AtomicBool>,
}
/// With `close_on_eose`: the relays that sent `EOSE` for the current filters.
#[derive(Default)]
struct Done {
    /// The sendable filters of the subscription these answers belong to.
    revision: Vec<FilterSnapshot>,
    /// Each finished relay and what was wanted from it then.
    relays: BTreeMap<RelayUrl, Arc<[FilterSnapshot]>>,
    /// What the finished route requires after accepted recent checks are applied.
    expected: Option<ExpectedBackfill>,
}

struct ExpectedBackfill {
    has_relays: bool,
    relays_requiring_eose: BTreeSet<RelayUrl>,
}
/// What a subscription holds, under one lock.
#[derive(Default)]
struct Held {
    requests: BTreeMap<RelayUrl, HeldRequest>,
    done: Done,
}
struct Requests {
    /// `None` once closed.
    held: Mutex<Option<Held>>,
    live: Value<Arc<[RelayRequest]>>,
    backfill: Option<Value<Backfill>>,
    checks: Arc<Checks>,
    callbacks: Arc<Callbacks>,
    settled: EventSettledCallback,
    groupable: bool,
}

impl Requests {
    /// Publishes the relays now held, under the lock held by the caller, so a close cannot
    /// interleave between the check and this.
    fn publish(&self, held: &Held) {
        let current = held
            .requests
            .values()
            .map(|held| RelayRequest {
                relay: held.relay.clone(),
                filters: Arc::clone(&held.filters),
                progress: held.request.progress(),
            })
            .collect::<Arc<[RelayRequest]>>();
        let _ = self.live.set(current);
        let Some(backfill) = &self.backfill else {
            return;
        };
        let status = match &held.done.expected {
            Some(expected) if !expected.has_relays => Backfill::NoRelays,
            Some(expected)
                if expected
                    .relays_requiring_eose
                    .iter()
                    .all(|relay| held.done.relays.contains_key(relay)) =>
            {
                Backfill::Complete
            }
            _ => Backfill::Pending,
        };
        if *backfill.snapshot() != status {
            let _ = backfill.set(status);
        }
    }

    /// Takes `relay`'s request out of `held` when it is the one `heard` belongs to, the user heard
    /// its `EOSE` and its progress has it: the relay is done for the filters wanted from it.
    /// Anything else (another `Req`, a reconnect that reset the `EOSE`) changes nothing. Returns
    /// the released request, to drop outside the lock; the caller publishes `requests()`.
    fn finish(
        &self,
        held: &mut Held,
        relay: &RelayUrl,
        heard: &Arc<AtomicBool>,
    ) -> Option<HeldRequest> {
        let entry = held.requests.get(relay)?;
        let completion = entry.completion.as_ref()?;
        if !Arc::ptr_eq(&completion.heard, heard)
            || !heard.load(Ordering::Acquire)
            || !entry.request.progress().snapshot().eose
        {
            return None;
        }
        let entry = held.requests.remove(relay)?;
        release(&self.checks, relay, &entry, Instant::now());
        if let Some(completion) = &entry.completion {
            held.done
                .relays
                .insert(relay.clone(), Arc::clone(&completion.wanted));
        }
        Some(entry)
    }

    /// A request's `EOSE` hook ran: ends that relay's request, if it is still the held one. A
    /// subscription already closed has no map and nothing to end.
    fn eose_heard(&self, relay: &RelayUrl, heard: &Arc<AtomicBool>) {
        heard.store(true, Ordering::Release);
        let released = {
            let mut guard = self
                .held
                .lock()
                .expect("subscription demands lock poisoned");
            guard.as_mut().and_then(|held| {
                let released = self.finish(held, relay, heard)?;
                self.publish(held);
                Some(released)
            })
        };
        drop(released);
    }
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
    /// With `heard`, the `EOSE` also ends the relay's request once the user's hook ran.
    fn options(
        self: &Arc<Self>,
        relay: &RelayUrl,
        groupable: bool,
        heard: Option<Arc<AtomicBool>>,
    ) -> ReqOptions {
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
            on_eose: (hooks.on_eose.is_some() || heard.is_some()).then(|| {
                let (callbacks, relay) = (Arc::clone(self), relay.clone());
                Arc::new(move || {
                    callbacks.with_handle(|handle, hooks| {
                        if let Some(hook) = &hooks.on_eose {
                            hook(handle, &relay);
                        }
                    });
                    // After the user's hook, which may have closed the subscription.
                    if let Some(heard) = &heard
                        && let Some(owner) = callbacks.owner.upgrade()
                    {
                        owner.demands.eose_heard(&relay, heard);
                    }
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
            account: None,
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
/// A cheap, `Clone` handle onto a relay factory callback supplied at construction, called to get
/// or create a relay for one relay URL and acting account whenever demand needs it — whether that
/// factory pools relays or builds a fresh one each time is entirely its own choice, not this
/// crate's.
///
/// `FavaSubscriptions` holds no subscription state itself: each call to
/// [`subscribe`](Self::subscribe) or [`subscribe_unrouted`](Self::subscribe_unrouted) creates and
/// owns its own demand. It does remember, in memory and for every subscription it opens, when each
/// relay last finished showing a replaceable event's address (see
/// [`SubscribeInput::accepted_staleness`]).
#[derive(Clone)]
pub struct FavaSubscriptions {
    relay_for: Arc<RelayFor>,
    settled: EventSettledCallback,
    checks: Arc<Checks>,
}

/// Configuration for [`FavaSubscriptions`], completed by [`build`](Self::build).
#[must_use = "a subscription owner is not created until `.build()`"]
pub struct FavaSubscriptionsBuilder {
    relay_for: Arc<RelayFor>,
    settled: EventSettledCallback,
    recent_check_capacity: NonZeroUsize,
}

impl FavaSubscriptionsBuilder {
    /// Sets how many recent relay checks are remembered (default
    /// [`DEFAULT_RECENT_CHECK_CAPACITY`]); the least recently used is forgotten first.
    pub fn recent_check_capacity(mut self, capacity: NonZeroUsize) -> Self {
        self.recent_check_capacity = capacity;
        self
    }

    /// Completes the subscription owner.
    pub fn build(self) -> FavaSubscriptions {
        FavaSubscriptions {
            relay_for: self.relay_for,
            settled: self.settled,
            checks: Arc::new(Checks::new(self.recent_check_capacity)),
        }
    }
}

impl FavaSubscriptions {
    /// Begins configuring a subscription owner over `relay_for`, called to get or create the
    /// `fava_relay::Relay` for one relay URL and acting account whenever a subscription actually
    /// needs to ask that relay for something, and `settled`, which orders a skipped relay's hook
    /// after the event worker's work, like the relays' own `EventInput::settled`.
    ///
    /// See [`FavaSubscriptions::subscribe`]'s example, which constructs a `FavaSubscriptions` this way
    /// before using it.
    pub fn builder(
        relay_for: Arc<RelayFor>,
        settled: EventSettledCallback,
    ) -> FavaSubscriptionsBuilder {
        FavaSubscriptionsBuilder {
            relay_for,
            settled,
            recent_check_capacity: DEFAULT_RECENT_CHECK_CAPACITY,
        }
    }

    /// Opens relay demand for `filters` under `scope`, consulting `routing` whenever
    /// `scope.uses_routers()` is true, and returning the `RelayRequests` handle that keeps it
    /// alive.
    ///
    /// When `!scope.uses_routers()`, `routing` is neither consulted nor retained by the
    /// subscription's refilter task.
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
    /// # use fava_relay::Relay;
    /// # use fava_routing::FavaRouting;
    /// # use fava_scope::{Scope, Session};
    /// # use fava_subscriptions::{FavaSubscriptions, SubscribeInput};
    /// # use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
    /// # use fava_transport_mock::MockTransport;
    /// #
    /// # let relay = RelayUrl::parse("wss://relay.example").unwrap();
    /// let routing = FavaRouting::new();
    /// let subscriptions = FavaSubscriptions::builder(
    ///     Arc::new(|url, _| Relay::builder(url.clone(), Arc::new(MockTransport::new()), fava_event_model::EventInput { record: Arc::new(|_, _| {}), settled: Arc::new(|task| task()) }).build()),
    ///     Arc::new(|task| task()),
    /// )
    /// .build();
    /// let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    /// let scope = Scope::default().with_exclusive_relays([relay.clone()]);
    ///
    /// let subscription = subscriptions.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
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
    pub fn subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests {
        let routing = input.scope.uses_routers().then(|| routing.clone());
        self.subscribe_with(input, routing)
    }

    /// Opens relay demand for `filters` under `scope` without ever consulting or retaining
    /// `FavaRouting`, even when `scope.uses_routers()` is true.
    ///
    /// Shares the same recent-check memory, hooks, `close_on_eose`, and refiltering machinery as
    /// [`subscribe`](Self::subscribe); only `scope.work_relays()` are asked.
    pub fn subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests {
        self.subscribe_with(input, None)
    }

    fn subscribe_with(&self, input: SubscribeInput, routing: Option<FavaRouting>) -> RelayRequests {
        let SubscribeInput {
            filters,
            scope,
            accepted_staleness: staleness,
            groupable,
            close_on_eose,
            hooks,
        } = input;
        let scope = SubscriptionScope::from_scope(&scope);
        let filter_changes = filters.changes();
        let current = sendable(&filters.snapshot());
        let mut route = routing
            .as_ref()
            .filter(|_| !current.is_empty())
            .map(|routing| routing.route(RouteRequest::read(current.clone())));
        let owner = Arc::new_cyclic(|owner| Owner {
            demands: Arc::new(Requests {
                held: Mutex::new(Some(Held::default())),
                live: Value::new(Arc::from([])),
                backfill: close_on_eose.then(|| Value::new(Backfill::Pending)),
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
        let relay_for = Arc::clone(&self.relay_for);
        let retained = Arc::clone(&demands);
        let mut filter_changes = Some(filter_changes);
        let task = scope.uses_relays.then(|| {
            tokio::spawn(async move {
                loop {
                    if filter_changes.is_none() && route_changes.is_none() {
                        return;
                    }
                    let inputs_changed = tokio::select! {
                        result = async {
                            match &mut filter_changes {
                                Some(changes) => changes.changed().await,
                                None => std::future::pending().await,
                            }
                        } => {
                            if result.is_err() {
                                filter_changes = None;
                                continue;
                            }
                            true
                        }
                        result = async {
                            match &mut route_changes {
                                Some(changes) => changes.changed().await,
                                None => std::future::pending().await,
                            }
                        } => {
                            if result.is_err() {
                                route_changes = None;
                                continue;
                            }
                            false
                        }
                    };
                    let current = sendable(&filters.snapshot());
                    if inputs_changed && let Some(routing) = &routing {
                        route = (!current.is_empty())
                            .then(|| routing.route(RouteRequest::read(current.clone())));
                        route_changes = route.as_ref().map(|route| route.live().changes());
                    }
                    refresh(
                        &current,
                        &scope,
                        route.as_ref(),
                        &relay_for,
                        &retained,
                        staleness,
                    );
                }
            })
        });
        *owner
            .task
            .lock()
            .expect("subscription refilter task lock poisoned") = task;
        RelayRequests { owner }
    }
}

/// Signer-free projection of [`Scope`] retained by a live subscription and its refilter task.
struct SubscriptionScope {
    uses_relays: bool,
    uses_routers: bool,
    work_relays: BTreeSet<RelayUrl>,
    account: Option<PublicKey>,
}

impl SubscriptionScope {
    fn from_scope(scope: &Scope) -> Self {
        Self {
            uses_relays: scope.uses_relays(),
            uses_routers: scope.uses_routers(),
            work_relays: scope.work_relays().clone(),
            account: scope.session().map(Session::public_key),
        }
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
    scope: &SubscriptionScope,
    route: Option<&Route>,
    relay_for: &Arc<RelayFor>,
    demand_set: &Requests,
    staleness: Option<Duration>,
) {
    let route = route.map(Route::snapshot);
    let mut wanted = BTreeMap::<RelayUrl, Vec<FilterSnapshot>>::new();
    if scope.uses_relays && !filters.is_empty() {
        for relay in &scope.work_relays {
            add_filters(&mut wanted, relay.clone(), filters.to_vec());
        }
        if scope.uses_routers
            && let Some(route) = &route
        {
            for destination in route.destinations() {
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
    let Some(state) = guard.as_mut() else {
        return;
    };
    // With `close_on_eose`: what each relay is wanted for, before `accepted_staleness` narrows
    // what is sent.
    let routed: Option<BTreeMap<RelayUrl, Arc<[FilterSnapshot]>>> =
        demand_set.backfill.is_some().then(|| {
            wanted
                .iter()
                .map(|(relay, filters)| (relay.clone(), Arc::from(filters.as_slice())))
                .collect()
        });
    let expected = routed
        .as_ref()
        .filter(|_| route.as_ref().is_none_or(|route| route.finished()))
        .map(|routed| routed.keys().cloned().collect::<BTreeSet<_>>());
    if let Some(routed) = &routed {
        // A late EOSE during an unlocked refresh cannot complete the previous route.
        state.done.expected = None;
        // Answers belong to the filters they answered: other filters start over, so A, B, A asks
        // for A both times. A route-only refresh keeps them. Within one set of filters a relay
        // wanted for other filters than it finished is asked again, and one the route dropped
        // stays finished for when it returns with the same ones. A finished relay is neither
        // asked nor skipped.
        if state.done.revision != filters {
            state.done.revision = filters.to_vec();
            state.done.relays.clear();
        }
        state
            .done
            .relays
            .retain(|relay, done| routed.get(relay).is_none_or(|wanted| wanted == done));
        wanted.retain(|relay, _| !state.done.relays.contains_key(relay));
    }
    let held = &mut state.requests;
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
    // A relay no longer wanted drops its REQ (outside the lock); a held relay's REQ is moved to
    // its new filters by `fava-relay`, which decides what that means on the wire.
    let mut dropped = Vec::new();
    let unwanted: Vec<RelayUrl> = held
        .keys()
        .filter(|relay| !wanted.contains_key(*relay))
        .cloned()
        .collect();
    for relay in unwanted {
        if let Some(request) = held.remove(&relay) {
            release(&demand_set.checks, &relay, &request, now);
            dropped.push(request);
        }
    }
    // `set_filters` and `request` can run `fava-relay` callbacks inline (a late joiner's `on_eose`
    // through an inline `settled`), and a callback may close this subscription, which takes the
    // lock. They run unlocked: the moves and opens are decided here, then applied below.
    let mut moves = Vec::new();
    let mut opens = Vec::new();
    // With `close_on_eose`, a held request whose filters change is replaced by a new one, which
    // is opened before the old one is dropped, so a wire `REQ` they share stays open. The old
    // one's late hooks find no matching token, so they cannot finish the new filters.
    let mut replaced = Vec::new();
    for (relay, filters) in wanted {
        let wanted_from = routed.as_ref().map(|routed| Arc::clone(&routed[&relay]));
        if let Some(existing) = held.get_mut(&relay) {
            let moved = existing.filters.as_ref() != filters.as_slice();
            if moved {
                release(&demand_set.checks, &relay, existing, now);
            }
            if moved && demand_set.backfill.is_some() {
                replaced.extend(held.remove(&relay));
                opens.push((relay, filters, wanted_from));
            } else {
                if let (Some(completion), Some(wanted_from)) =
                    (&mut existing.completion, wanted_from)
                {
                    completion.wanted = wanted_from;
                }
                moves.push((Arc::clone(&existing.request), filters.clone()));
                existing.filters = filters.into();
            }
        } else {
            opens.push((relay, filters, wanted_from));
        }
    }
    drop(guard);
    drop(dropped);
    for (request, filters) in moves {
        request.set_filters(filters);
    }
    let account = scope.account;
    let opened = opens
        .into_iter()
        .map(|(relay, filters, wanted)| {
            let connection = relay_for(&relay, account);
            let completion = wanted.map(|wanted| Completion {
                wanted,
                heard: Arc::new(AtomicBool::new(false)),
            });
            let mut options = demand_set.callbacks.options(
                &relay,
                demand_set.groupable,
                completion
                    .as_ref()
                    .map(|completion| completion.heard.clone()),
            );
            if let Some(account) = account {
                options = options.with_account(account);
            }
            let request = connection.request(filters.clone(), options);
            (
                relay,
                HeldRequest {
                    relay: connection,
                    filters: filters.into(),
                    request: Arc::new(request),
                    completion,
                },
            )
        })
        .collect::<Vec<_>>();
    let mut guard = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
    // Closed meanwhile: the new `Req`s drop here, so none is left open.
    let Some(state) = guard.as_mut() else {
        return;
    };
    let opened_relays = opened
        .iter()
        .map(|(relay, _)| relay.clone())
        .collect::<Vec<_>>();
    state.requests.extend(opened);
    // A request whose `EOSE` hook already ran (a late joiner past `EOSE`, answered inline or on
    // the event worker before it was stored) finds nothing to finish there: finish it now. One
    // whose hook has not run stays, and its hook finishes it.
    let mut finished = Vec::new();
    for relay in &opened_relays {
        let Some(heard) = state
            .requests
            .get(relay)
            .and_then(|entry| entry.completion.as_ref())
            .map(|completion| completion.heard.clone())
        else {
            continue;
        };
        finished.extend(demand_set.finish(state, relay, &heard));
    }
    state.done.expected = expected.map(|mut relays| {
        let has_relays = !relays.is_empty();
        for relay in &skipped {
            relays.remove(relay);
        }
        ExpectedBackfill {
            has_relays,
            relays_requiring_eose: relays,
        }
    });
    demand_set.publish(state);
    drop(guard);
    drop(finished);
    drop(replaced);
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
        let released = {
            let mut held = self
                .demands
                .held
                .lock()
                .expect("subscription demands lock poisoned");
            let released = held.take();
            if let Some(released) = &released {
                let now = Instant::now();
                for (relay, request) in &released.requests {
                    release(&self.demands.checks, relay, request, now);
                }
            }
            released
        };
        // Drop every `Req` and close live views outside `held` so destructors and retention hooks
        // cannot re-enter the lock.
        drop(released);
        let _ = self.demands.live.set(Arc::from([]));
        self.demands.live.close();
        if let Some(backfill) = &self.demands.backfill {
            backfill.close();
        }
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

    /// The initial read across all selected relays, live. Completion requires a finished route
    /// and EOSE or accepted recent coverage for every selected relay. Ongoing subscriptions
    /// return a fixed pending value.
    pub fn backfill(&self) -> Live<Backfill> {
        self.owner.demands.backfill.as_ref().map_or_else(
            || Live::fixed(Backfill::Pending),
            |backfill| backfill.live().keep_alive(Arc::clone(&self.owner)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE};
    use fava_relay::ReqState;
    use fava_transport_mock::MockTransport;

    /// A factory of relays that all connect through `transport`.
    fn relays_over(transport: &MockTransport) -> Arc<RelayFor> {
        let transport = transport.clone();
        Arc::new(move |url, _| {
            Relay::builder(
                url.clone(),
                Arc::new(transport.clone()),
                fava_event_model::EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .build()
        })
    }

    #[test]
    fn local_only_filters_need_neither_relay_nor_tokio_runtime() {
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(|_, _| panic!("local read created relay")),
            Arc::new(|task| task()),
        )
        .build();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_use_relays(false);
        assert!(
            owner
                .subscribe(SubscribeInput::new(filters.live(), scope), &routing)
                .requests()
                .snapshot()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn request_names_the_connection_the_factory_returned() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let made = Relay::builder(
            relay.clone(),
            Arc::new(MockTransport::new()),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .build();
        let handed_out = made.clone();
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(move |_, _| handed_out.clone()),
            Arc::new(|task| task()),
        )
        .build();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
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
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(|url, _| {
                Relay::builder(
                    url.clone(),
                    Arc::new(MockTransport::new()),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
                .build()
            }),
            Arc::new(|task| task()),
        )
        .build();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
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
                .unwrap()
                .requests[&relay]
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
                .unwrap()
                .requests[&relay]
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
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(|url, _| {
                Relay::builder(
                    url.clone(),
                    Arc::new(MockTransport::new()),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
                .build()
            }),
            Arc::new(|task| task()),
        )
        .build();
        let mut nobody = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        nobody.authors = Some(Default::default());
        let filters = Value::new(vec![nobody.clone()]);
        let scope = Scope::default().with_exclusive_relays([relay]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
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

    /// Waits until the transport has been sent `count` REQs, and returns the last one's id.
    async fn nth_req(transport: &MockTransport, count: usize) -> String {
        while transport.reqs().len() < count {
            tokio::task::yield_now().await;
        }
        transport.reqs()[count - 1].1.clone()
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
        // The first relay holds a note and answers; the second refuses every REQ.
        let (answering, refusing) = (MockTransport::new(), MockTransport::new());
        refusing.refuse(true);
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let second = RelayUrl::parse("wss://second.example").unwrap();
        let note = fava_test_support::TestAccount::new("alice")
            .note("hi", 1)
            .await;
        answering.relay(&first).store([note.clone()]);
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new({
                let (first, answering, refusing) = (first.clone(), answering, refusing);
                move |url, _| {
                    let transport = if *url == first { &answering } else { &refusing };
                    Relay::builder(
                        url.clone(),
                        Arc::new(transport.clone()),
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
                    .build()
                }
            }),
            Arc::new(|task| task()),
        )
        .build();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([first.clone(), second.clone()]);
        let (heard, hooks) = listening();
        let _subscription = owner.subscribe(
            SubscribeInput {
                hooks,
                ..SubscribeInput::new(filters.live(), scope)
            },
            &routing,
        );

        heard_len(&heard, 3).await;
        let got = heard.lock().unwrap().clone();
        let of = |relay: &RelayUrl| -> Vec<String> {
            got.iter()
                .filter(|line| {
                    line.ends_with(&format!(" {relay}")) || line.contains(&format!(" {relay} "))
                })
                .cloned()
                .collect()
        };
        assert_eq!(
            of(&first),
            [format!("seen {} {first}", note.id), format!("eose {first}")]
        );
        assert_eq!(
            of(&second),
            [format!("closed {second} rate-limited: slow down")]
        );
    }

    #[tokio::test]
    async fn a_hook_can_close_the_subscription_and_the_check_is_still_recorded() {
        let transport = MockTransport::new();
        let routing = FavaRouting::new();
        let owner =
            FavaSubscriptions::builder(relays_over(&transport), Arc::new(|task| task())).build();
        let relay = url("r1");
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let profile = Value::new(vec![
            FilterSnapshot::new().kind(KIND_METADATA).author(key(1)),
        ]);
        let closed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&closed);
        let _subscription = owner.subscribe(
            SubscribeInput {
                hooks: Hooks {
                    on_eose: Some(Arc::new(move |handle, _| {
                        handle.close();
                        flag.store(true, Ordering::Release);
                    })),
                    ..Hooks::default()
                },
                ..SubscribeInput::new(profile.live(), scope.clone())
            },
            &routing,
        );
        // The relay holds nothing, so it answers with EOSE.
        while !closed.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
        // The close ran inside on_eose; the REQ had EOSE, so it counts as a check.
        let (heard, hooks) = listening();
        let probe = owner.subscribe(
            SubscribeInput {
                accepted_staleness: Some(Duration::from_secs(3600)),
                hooks,
                ..SubscribeInput::new(profile.live(), scope)
            },
            &routing,
        );
        assert!(probe.requests().snapshot().is_empty());
        heard_len(&heard, 1).await;
        assert_eq!(*heard.lock().unwrap(), [format!("skipped {relay}")]);
    }
    #[tokio::test]
    async fn a_late_joiners_inline_on_eose_can_close_while_the_subscription_opens() {
        let relay = Relay::builder(
            url("r1"),
            Arc::new(MockTransport::new()),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                // Inline: a late joiner's `on_eose` runs inside `Relay::request`.
                settled: Arc::new(|task| task()),
            },
        )
        .build();
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(move |_, _| relay.clone()),
            Arc::new(|task| task()),
        )
        .build();
        let scope = Scope::default().with_exclusive_relays([url("r1")]);
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let first = owner.subscribe(SubscribeInput::new(filters.live(), scope.clone()), &routing);
        while !first.requests().snapshot()[0].progress.snapshot().eose {
            tokio::task::yield_now().await;
        }
        // A plain thread, not `spawn_blocking`: a deadlocked one does not hold up the runtime's
        // shutdown, so the timeout below fails the test instead of hanging it.
        let (opened, joiner) = tokio::sync::oneshot::channel();
        let runtime = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            let _runtime = runtime.enter();
            let _ = opened.send(owner.subscribe(
                SubscribeInput {
                    hooks: Hooks {
                        on_eose: Some(Arc::new(|handle, _| handle.close())),
                        ..Hooks::default()
                    },
                    ..SubscribeInput::new(filters.live(), scope)
                },
                &routing,
            ));
        });
        let second = tokio::time::timeout(Duration::from_secs(5), joiner)
            .await
            .expect("subscribe deadlocked on its own lock")
            .unwrap();
        assert!(second.requests().snapshot().is_empty());
    }

    #[tokio::test]
    async fn close_releases_the_req_while_values_are_held_and_is_idempotent() {
        let transport = MockTransport::new();
        let routing = FavaRouting::new();
        let owner =
            FavaSubscriptions::builder(relays_over(&transport), Arc::new(|task| task())).build();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
        let requests = subscription.requests();
        let held = requests.snapshot()[0].clone();

        let id = nth_req(&transport, 1).await;
        assert_eq!(transport.reqs()[0].0, relay);

        subscription.close();
        while !transport.closed(&id) {
            tokio::task::yield_now().await;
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
        // Relays answer nothing, so no REQ reaches EOSE and none counts as a check.
        let transport = MockTransport::new();
        transport.silent(true);
        let owner =
            FavaSubscriptions::builder(relays_over(&transport), Arc::new(|task| task())).build();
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
        let stale = owner.subscribe(
            SubscribeInput {
                accepted_staleness: Some(Duration::from_secs(3600)),
                ..SubscribeInput::new(filters.live(), scope.clone())
            },
            &routing,
        );
        assert_eq!(sent(&stale, &r1), Some(BTreeSet::from([bob, carol])));
        assert_eq!(sent(&stale, &r2), Some(BTreeSet::from([bob])));
        assert_eq!(sent(&stale, &r3), Some(BTreeSet::from([carol])));

        // Without the option every relay is asked for everyone it serves.
        let always = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);
        assert_eq!(
            sent(&always, &r1),
            Some(BTreeSet::from([alice, bob, carol]))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_released_req_with_eose_is_a_check_and_a_covered_relay_is_skipped() {
        let transport = MockTransport::new();
        let routing = FavaRouting::new();
        let owner =
            FavaSubscriptions::builder(relays_over(&transport), Arc::new(|task| task())).build();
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
        transport.silent(true);
        let first = owner.subscribe(SubscribeInput::new(profile.live(), scope.clone()), &routing);
        first.close();
        let (heard, hooks) = listening();
        let asked = owner.subscribe(accepting(hooks), &routing);
        assert!(heard.lock().unwrap().is_empty(), "nothing was skipped");
        assert!(
            sent(&asked, &relay).is_some(),
            "an unfinished REQ is no check"
        );
        asked.close();
        tokio::task::yield_now().await;

        // EOSE, then close: a check.
        transport.silent(false);
        let second = owner.subscribe(SubscribeInput::new(profile.live(), scope.clone()), &routing);
        let mut progress = second.requests().snapshot()[0].progress.clone();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
        second.close();

        let (heard, hooks) = listening();
        let covered = owner.subscribe(accepting(hooks), &routing);
        assert!(
            covered.requests().snapshot().is_empty(),
            "no relay left to ask"
        );
        assert_eq!(*heard.lock().unwrap(), [format!("skipped {relay}")]);
        let finite = owner.subscribe(
            SubscribeInput {
                close_on_eose: true,
                ..accepting(Hooks::default())
            },
            &routing,
        );
        assert_eq!(*finite.backfill().snapshot(), Backfill::Complete);
        // Aged past the accepted staleness, the relay is asked again.
        tokio::time::advance(Duration::from_secs(3601)).await;
        let (heard, hooks) = listening();
        let aged = owner.subscribe(accepting(hooks), &routing);
        assert!(sent(&aged, &relay).is_some());
        assert!(heard.lock().unwrap().is_empty());
        // A subscription that accepts nothing asks regardless.
        assert!(
            sent(
                &owner.subscribe(SubscribeInput::new(profile.live(), scope.clone()), &routing),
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

    type Queued = Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>;

    /// An owner over one `MockTransport`, one `Relay` per URL. With `deferred`, the work the
    /// relays and the owner hand to the event worker waits for `run_queued`.
    struct Mocked {
        transport: fava_transport_mock::MockTransport,
        routing: FavaRouting,
        owner: FavaSubscriptions,
        queued: Queued,
    }

    impl Mocked {
        fn new(routing: FavaRouting, deferred: bool) -> Self {
            let transport = fava_transport_mock::MockTransport::new();
            let queued = Queued::default();
            let settled: EventSettledCallback = {
                let queued = Arc::clone(&queued);
                Arc::new(move |task| {
                    if deferred {
                        queued.lock().unwrap().push(task);
                    } else {
                        task();
                    }
                })
            };
            let pool = Mutex::new(BTreeMap::<RelayUrl, Relay>::new());
            let (shared, relays) = (transport.clone(), Arc::clone(&settled));
            let owner = FavaSubscriptions::builder(
                Arc::new(move |url, _| {
                    pool.lock()
                        .unwrap()
                        .entry(url.clone())
                        .or_insert_with(|| {
                            Relay::builder(
                                url.clone(),
                                Arc::new(shared.clone()),
                                fava_event_model::EventInput {
                                    record: Arc::new(|_, _| {}),
                                    settled: Arc::clone(&relays),
                                },
                            )
                            .build()
                        })
                        .clone()
                }),
                settled,
            )
            .build();
            Self {
                transport,
                routing,
                owner,
                queued,
            }
        }

        fn subscribe(&self, input: SubscribeInput) -> RelayRequests {
            self.owner.subscribe(input, &self.routing)
        }

        fn run_queued(&self) {
            loop {
                let tasks = std::mem::take(&mut *self.queued.lock().unwrap());
                if tasks.is_empty() {
                    return;
                }
                tasks.into_iter().for_each(|task| task());
            }
        }

        /// How many `REQ`s were written to `relay`.
        fn reqs_to(&self, relay: &RelayUrl) -> usize {
            self.transport
                .reqs()
                .iter()
                .filter(|(to, _, _)| to == relay)
                .count()
        }
    }

    async fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..3000 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("the condition was never reached");
    }

    fn asked(subscription: &RelayRequests) -> BTreeSet<RelayUrl> {
        subscription
            .requests()
            .snapshot()
            .iter()
            .map(|request| request.relay.url().clone())
            .collect()
    }

    fn closing(filters: &Value<Vec<FilterSnapshot>>, scope: Scope, hooks: Hooks) -> SubscribeInput {
        SubscribeInput {
            close_on_eose: true,
            hooks,
            ..SubscribeInput::new(filters.live(), scope)
        }
    }

    fn notes() -> Value<Vec<FilterSnapshot>> {
        Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)])
    }

    #[tokio::test]
    async fn each_relay_ends_at_its_own_eose_while_the_others_stay_asked() {
        let mocked = Mocked::new(FavaRouting::new(), false);
        let (r1, r2, r3) = (url("r1"), url("r2"), url("r3"));
        mocked.transport.silent(true);
        let (heard, hooks) = listening();
        let scope = Scope::default().with_exclusive_relays([r1.clone(), r2.clone(), r3.clone()]);
        let subscription = mocked.subscribe(closing(&notes(), scope, hooks));
        until(|| mocked.transport.reqs().len() == 3).await;
        // The same filters get the same subscription id on every relay, so closes are told apart
        // by relay.
        let closed = |relay: &RelayUrl| {
            mocked.transport.sent().iter().any(
                |sent| matches!(sent, fava_transport_mock::Sent::Close { relay: to, .. } if to == relay),
            )
        };

        // r1 answers at once and is released; r3 has not answered and r2 is not waiting for it.
        mocked.transport.relay(&r1).answer_held().await;
        until(|| asked(&subscription) == BTreeSet::from([r2.clone(), r3.clone()])).await;
        until(|| closed(&r1)).await;
        assert!(!closed(&r2));
        assert!(!closed(&r3));
        assert_eq!(*heard.lock().unwrap(), [format!("eose {r1}")]);

        mocked.transport.relay(&r3).answer_held().await;
        until(|| asked(&subscription) == BTreeSet::from([r2.clone()])).await;
        until(|| closed(&r3)).await;
        assert!(!closed(&r2));
        assert_eq!(
            *heard.lock().unwrap(),
            [format!("eose {r1}"), format!("eose {r3}")]
        );
    }

    #[tokio::test]
    async fn without_the_option_a_request_stays_asked_after_its_eose() {
        let mocked = Mocked::new(FavaRouting::new(), false);
        let r1 = url("r1");
        let (heard, hooks) = listening();
        let scope = Scope::default().with_exclusive_relays([r1.clone()]);
        let subscription = mocked.subscribe(SubscribeInput {
            hooks,
            ..SubscribeInput::new(notes().live(), scope)
        });
        heard_len(&heard, 1).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(asked(&subscription), BTreeSet::from([r1]));
        assert!(
            mocked
                .transport
                .sent()
                .iter()
                .all(|sent| matches!(sent, fava_transport_mock::Sent::Req { .. }))
        );
    }

    #[tokio::test]
    async fn a_wire_request_a_live_holder_shares_stays_open_after_the_closing_one_finishes() {
        let mocked = Mocked::new(FavaRouting::new(), false);
        let r1 = url("r1");
        mocked.transport.silent(true);
        let scope = Scope::default().with_exclusive_relays([r1.clone()]);
        let filters = notes();
        let live = mocked.subscribe(SubscribeInput::new(filters.live(), scope.clone()));
        let finishing = mocked.subscribe(closing(&filters, scope, Hooks::default()));
        until(|| mocked.transport.relay(&r1).held() > 0).await;
        assert_eq!(mocked.transport.reqs().len(), 1, "one shared wire REQ");
        let id = mocked.transport.reqs()[0].1.clone();

        mocked.transport.relay(&r1).answer_held().await;
        until(|| asked(&finishing).is_empty()).await;
        assert_eq!(asked(&live), BTreeSet::from([r1]));
        assert!(!mocked.transport.closed(&id));

        live.close();
        until(|| mocked.transport.closed(&id)).await;
    }

    async fn late_joiner_past_eose(deferred: bool) {
        let mocked = Mocked::new(FavaRouting::new(), deferred);
        let r1 = url("r1");
        let scope = Scope::default().with_exclusive_relays([r1.clone()]);
        let filters = notes();
        let live = mocked.subscribe(SubscribeInput::new(filters.live(), scope.clone()));
        until(|| {
            mocked.run_queued();
            live.requests()
                .snapshot()
                .first()
                .is_some_and(|request| request.progress.snapshot().eose)
        })
        .await;

        // Joins a wire REQ that already had its EOSE: the hook runs inline in `subscribe`, or
        // later on the worker, and the user hears it once either way.
        let (heard, hooks) = listening();
        let joined = mocked.subscribe(closing(&filters, scope, hooks));
        until(|| {
            mocked.run_queued();
            heard.lock().unwrap().len() == 1 && asked(&joined).is_empty()
        })
        .await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        mocked.run_queued();
        assert_eq!(*heard.lock().unwrap(), [format!("eose {r1}")]);
        assert_eq!(mocked.transport.reqs().len(), 1);
        assert_eq!(asked(&live), BTreeSet::from([r1]));
        assert!(!mocked.transport.closed(&mocked.transport.reqs()[0].1));
    }

    #[tokio::test]
    async fn a_late_joiner_whose_eose_hook_runs_inline_is_released_and_heard_once() {
        late_joiner_past_eose(false).await;
    }

    #[tokio::test]
    async fn a_late_joiner_whose_eose_hook_runs_later_is_released_and_heard_once() {
        late_joiner_past_eose(true).await;
    }

    #[tokio::test]
    async fn a_filter_that_returns_after_another_is_asked_again() {
        let mocked = Mocked::new(FavaRouting::new(), false);
        let r1 = url("r1");
        let (heard, hooks) = listening();
        let scope = Scope::default().with_exclusive_relays([r1.clone()]);
        let filters = notes();
        let subscription = mocked.subscribe(closing(&filters, scope, hooks));
        until(|| mocked.transport.reqs().len() == 1 && asked(&subscription).is_empty()).await;

        // A -> B -> A: each change is new work, including the second A.
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        until(|| mocked.transport.reqs().len() == 2 && asked(&subscription).is_empty()).await;
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)])
            .unwrap();
        until(|| mocked.transport.reqs().len() == 3 && asked(&subscription).is_empty()).await;
        assert_eq!(heard.lock().unwrap().len(), 3);
        assert!(subscription.owner.demands.held.lock().unwrap().is_some());
    }

    #[tokio::test]
    async fn refiltering_a_waiting_request_opens_the_new_one_and_only_its_eose_finishes_it() {
        let mocked = Mocked::new(FavaRouting::new(), false);
        let r1 = url("r1");
        mocked.transport.silent(true);
        let (heard, hooks) = listening();
        let scope = Scope::default().with_exclusive_relays([r1.clone()]);
        let filters = notes();
        let subscription = mocked.subscribe(closing(&filters, scope, hooks));
        until(|| mocked.transport.reqs().len() == 1).await;
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        until(|| mocked.transport.reqs().len() == 2).await;
        assert_eq!(
            subscription.requests().snapshot()[0].filters.as_ref(),
            &[FilterSnapshot::new().kind(KIND_METADATA)]
        );

        // The replaced REQ closed when the new one was held, and the relay's answer finishes the
        // new filters once.
        let first = mocked.transport.reqs()[0].1.clone();
        let relay = mocked.transport.relay(&r1);
        relay.answer_held().await;
        heard_len(&heard, 1).await;
        until(|| asked(&subscription).is_empty()).await;
        assert!(
            mocked.transport.closed(&first),
            "the replaced REQ closed once the new one was held"
        );
    }

    type Table = Vec<(PublicKey, Vec<RelayUrl>)>;

    /// Which relays each author is on, and a signal that wakes the routes when a test changes it.
    #[derive(Clone)]
    struct Placement {
        table: Arc<Mutex<Table>>,
        changed: Value<u64>,
    }

    impl Placement {
        fn new(table: Table) -> Self {
            Self {
                table: Arc::new(Mutex::new(table)),
                changed: Value::new(0),
            }
        }

        /// Moves the authors, which wakes the routes without touching the subscription's filters.
        fn set(&self, table: Table) {
            *self.table.lock().unwrap() = table;
            self.changed.set(*self.changed.snapshot() + 1).unwrap();
        }
    }

    #[tokio::test]
    async fn an_eose_callback_of_replaced_filters_does_not_finish_the_new_request() {
        let mocked = Mocked::new(FavaRouting::new(), true);
        let r1 = url("r1");
        let scope = Scope::default().with_exclusive_relays([r1.clone()]);
        let metadata = Value::new(vec![FilterSnapshot::new().kind(KIND_METADATA)]);

        // A wire REQ for kind 0 that already has its EOSE, held by a plain subscription.
        let live = mocked.subscribe(SubscribeInput::new(metadata.live(), scope.clone()));
        until(|| {
            mocked.run_queued();
            live.requests()
                .snapshot()
                .first()
                .is_some_and(|request| request.progress.snapshot().eose)
        })
        .await;

        // The closing subscription asks for notes. Its request is answered, but the worker has
        // not run the hooks yet (`run_queued` is the worker).
        let (heard, hooks) = listening();
        let filters = notes();
        let closing_subscription = mocked.subscribe(closing(&filters, scope, hooks));
        let stale = {
            let held = closing_subscription.owner.demands.held.lock().unwrap();
            let held = held.as_ref().unwrap();
            held.requests[&r1]
                .completion
                .as_ref()
                .unwrap()
                .heard
                .clone()
        };
        until(|| mocked.transport.reqs().len() == 2).await;

        // Its filters change to kind 0: a new request joins the wire REQ that has its EOSE, so
        // its progress reads `eose` while its own hook is still queued.
        filters.set(metadata.snapshot().to_vec()).unwrap();
        until(|| {
            closing_subscription
                .requests()
                .snapshot()
                .first()
                .is_some_and(|request| {
                    request.filters.as_ref() == metadata.snapshot().as_slice()
                        && request.progress.snapshot().eose
                })
        })
        .await;
        assert!(heard.lock().unwrap().is_empty(), "its hook has not run");

        // The old request's callback arrives now. It belongs to other filters and finishes nothing.
        closing_subscription.owner.demands.eose_heard(&r1, &stale);
        assert_eq!(asked(&closing_subscription), BTreeSet::from([r1.clone()]));

        // The new request's own hook then runs once and finishes it.
        until(|| {
            mocked.run_queued();
            asked(&closing_subscription).is_empty()
        })
        .await;
        assert_eq!(*heard.lock().unwrap(), [format!("eose {r1}")]);
        assert_eq!(asked(&live), BTreeSet::from([r1]));
    }

    /// Sends each author the read names to that author's relays.
    struct ByAuthor(Placement);
    struct ByAuthorWork(Placement, Vec<FilterSnapshot>);
    impl fava_routing::Router for ByAuthor {
        fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
            let filters = request.as_read().unwrap().filters().to_vec();
            Box::new(ByAuthorWork(self.0.clone(), filters))
        }
    }
    impl fava_routing::RouterWork for ByAuthorWork {
        fn changes(&self) -> Option<fava_live::Changes> {
            Some(self.0.changed.live().changes())
        }

        fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
            let named = self.1[0].authors.clone().unwrap_or_default();
            let table = self.0.table.lock().unwrap().clone();
            let mut by_relay = BTreeMap::<RelayUrl, BTreeSet<PublicKey>>::new();
            for (author, relays) in table.iter().filter(|(author, _)| named.contains(author)) {
                for relay in relays {
                    by_relay.entry(relay.clone()).or_default().insert(*author);
                }
            }
            fava_routing::RouterObservation {
                destinations: by_relay
                    .into_iter()
                    .map(|(relay, authors)| fava_routing::Destination {
                        relay,
                        filters: vec![FilterSnapshot {
                            authors: Some(authors.clone()),
                            ..self.1[0].clone()
                        }],
                        covers: authors,
                    })
                    .collect(),
                finished: true,
            }
        }
    }

    fn routed(table: Table) -> (FavaRouting, Placement) {
        let routing = FavaRouting::new();
        let placement = Placement::new(table);
        routing.install(fava_routing::Routers::new().with(ByAuthor(placement.clone())));
        (routing, placement)
    }

    #[tokio::test]
    async fn a_route_change_asks_new_and_changed_relays_and_keeps_finished_ones_for_these_filters()
    {
        let (alice, bob, carol) = (key(1), key(2), key(3));
        let (r1, r2, r3) = (url("r1"), url("r2"), url("r3"));
        let (routing, placement) = routed(vec![
            (alice, vec![r1.clone()]),
            (bob, vec![r2.clone()]),
            (carol, vec![]),
        ]);
        let mocked = Mocked::new(routing, false);
        let filters = Value::new(vec![
            FilterSnapshot::new()
                .kind(KIND_METADATA)
                .authors([alice, bob, carol]),
        ]);
        let subscription = mocked.subscribe(closing(&filters, Scope::default(), Hooks::default()));
        let counts = || {
            (
                mocked.reqs_to(&r1),
                mocked.reqs_to(&r2),
                mocked.reqs_to(&r3),
            )
        };
        until(|| counts() == (1, 1, 0) && asked(&subscription).is_empty()).await;

        // carol is routed to r3: a new relay is asked, r1 and r2 want what they finished.
        placement.set(vec![
            (alice, vec![r1.clone()]),
            (bob, vec![r2.clone()]),
            (carol, vec![r3.clone()]),
        ]);
        until(|| counts() == (1, 1, 1) && asked(&subscription).is_empty()).await;

        // carol is also routed to r1, which now wants more than it finished: asked again.
        placement.set(vec![
            (alice, vec![r1.clone()]),
            (bob, vec![r2.clone()]),
            (carol, vec![r1.clone(), r3.clone()]),
        ]);
        until(|| counts() == (2, 1, 1) && asked(&subscription).is_empty()).await;

        // Other filters are new work for every relay, so nothing finished before is kept.
        filters
            .set(vec![
                FilterSnapshot::new()
                    .kind(KIND_METADATA)
                    .authors([alice, bob]),
            ])
            .unwrap();
        until(|| counts() == (3, 2, 1) && asked(&subscription).is_empty()).await;
    }

    #[tokio::test]
    async fn a_relay_dropped_and_wanted_again_with_the_same_filters_stays_finished() {
        let (r1, r2) = (url("r1"), url("r2"));
        let mocked = Mocked::new(FavaRouting::new(), false);
        let filters = notes();
        let wanted = |relays: &[&RelayUrl]| {
            Scope::default().with_exclusive_relays(relays.iter().map(|relay| (*relay).clone()))
        };
        let subscription =
            mocked.subscribe(closing(&filters, wanted(&[&r1, &r2]), Hooks::default()));
        until(|| mocked.transport.reqs().len() == 2 && asked(&subscription).is_empty()).await;

        // Only the scope the refresh is given changes, as a route would: the same filters.
        let refresh_for = |scope: &Scope| {
            let scope = SubscriptionScope::from_scope(scope);
            refresh(
                &filters.snapshot(),
                &scope,
                None,
                &mocked.owner.relay_for,
                &subscription.owner.demands,
                None,
            );
        };
        refresh_for(&wanted(&[&r1]));
        refresh_for(&wanted(&[&r1, &r2]));
        // Before any await: a wrongly reopened request must not have time to finish.
        assert!(asked(&subscription).is_empty());
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(
            mocked.transport.reqs().len(),
            2,
            "r2 finished these filters"
        );

        // Other filters are new work: both are asked.
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        until(|| mocked.transport.reqs().len() == 4 && asked(&subscription).is_empty()).await;
    }

    #[tokio::test]
    async fn a_finished_relay_narrowed_by_staleness_is_not_asked_or_skipped_by_a_later_refresh() {
        let (alice, bob, carol) = (key(1), key(2), key(3));
        let (r1, r2, r3) = (url("r1"), url("r2"), url("r3"));
        let (routing, placement) = routed(vec![
            (alice, vec![r1.clone()]),
            (bob, vec![r1.clone(), r2.clone()]),
            (carol, vec![]),
        ]);
        let mocked = Mocked::new(routing, false);
        let profile = |author| FilterSnapshot::new().kind(KIND_METADATA).author(author);
        mocked
            .owner
            .checks
            .record(&r1, &[profile(bob)], Instant::now());
        let filters = Value::new(vec![
            FilterSnapshot::new()
                .kind(KIND_METADATA)
                .authors([alice, bob, carol]),
        ]);
        let (heard, hooks) = listening();
        let subscription = mocked.subscribe(SubscribeInput {
            accepted_staleness: Some(Duration::from_secs(3600)),
            ..closing(&filters, Scope::default(), hooks)
        });
        until(|| mocked.transport.reqs().len() == 2 && asked(&subscription).is_empty()).await;
        let sent_to_r1 = mocked
            .transport
            .reqs()
            .into_iter()
            .find(|(to, _, _)| to == &r1)
            .unwrap()
            .2;
        assert_eq!(sent_to_r1[0].authors, Some(BTreeSet::from([alice])));

        // carol is routed to r3. r1 wants what it wanted: finished, so neither asked nor skipped.
        placement.set(vec![
            (alice, vec![r1.clone()]),
            (bob, vec![r1.clone(), r2.clone()]),
            (carol, vec![r3.clone()]),
        ]);
        until(|| mocked.transport.reqs().len() == 3 && asked(&subscription).is_empty()).await;
        assert_eq!((mocked.reqs_to(&r1), mocked.reqs_to(&r2)), (1, 1));
        assert!(
            heard
                .lock()
                .unwrap()
                .iter()
                .all(|line| !line.starts_with("skipped")),
            "{:?}",
            heard.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn reconnect_retries_an_unfinished_request_and_not_a_finished_one() {
        use fava_relay::RelayMessage;

        let relay = url("r1");
        // The relay holds every REQ until the test answers it.
        let transport = fava_transport_mock::MockTransport::new();
        let mock = transport.relay(&relay);
        mock.silent(true);
        // One connection both subscriptions share.
        let shared = Relay::builder(
            relay.clone(),
            Arc::new(transport.clone()),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .build();
        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(move |_, _| shared.clone()),
            Arc::new(|task| task()),
        )
        .build();
        let scope = Scope::default().with_exclusive_relays([relay.clone()]);
        let notes = notes();
        let metadata = Value::new(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
        // Each has a wire REQ of its own: groupable requests would share one.
        let finishing = owner.subscribe(
            SubscribeInput {
                groupable: false,
                ..closing(&notes, scope.clone(), Hooks::default())
            },
            &routing,
        );
        let staying = owner.subscribe(
            SubscribeInput {
                groupable: false,
                ..SubscribeInput::new(metadata.live(), scope)
            },
            &routing,
        );

        // The first session ends before any EOSE: both are unfinished and both are retried.
        until(|| transport.reqs().len() == 2).await;
        mock.disconnect();
        until(|| transport.reqs().len() == 4).await;

        // The closing one finishes on this connection; the other keeps its REQ.
        let notes_id = transport
            .reqs()
            .into_iter()
            .skip(2)
            .find(|(_, _, filters)| *filters == *notes.snapshot())
            .unwrap()
            .1;
        mock.reply(RelayMessage::Eose {
            subscription_id: notes_id,
        })
        .await;
        until(|| asked(&finishing).is_empty()).await;
        assert_eq!(asked(&staying), BTreeSet::from([relay.clone()]));

        // After a reconnect only the unfinished request is written again.
        mock.disconnect();
        until(|| transport.reqs().len() == 5).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let reqs = transport.reqs();
        assert_eq!(reqs.len(), 5, "{reqs:?}");
        assert_eq!(reqs[4].2, *metadata.snapshot());
        assert!(asked(&finishing).is_empty());
    }

    #[tokio::test]
    async fn relay_for_receives_scope_session_account_or_none() {
        let alice = fava_test_support::TestAccount::new("alice");
        let alice_key = alice.public_key();
        let (r1, r2) = (url("r1"), url("r2"));
        let transport = MockTransport::new();
        let seen = Arc::new(Mutex::new(Vec::<(RelayUrl, Option<PublicKey>)>::new()));
        let (routing, placement) = routed(vec![(alice_key, vec![r1.clone()])]);
        let owner = FavaSubscriptions::builder(
            {
                let seen = Arc::clone(&seen);
                let transport = transport.clone();
                Arc::new(move |relay, account| {
                    seen.lock().unwrap().push((relay.clone(), account));
                    Relay::builder(
                        relay.clone(),
                        Arc::new(transport.clone()),
                        fava_event_model::EventInput {
                            record: Arc::new(|_, _| {}),
                            settled: Arc::new(|task| task()),
                        },
                    )
                    .build()
                })
            },
            Arc::new(|task| task()),
        )
        .build();

        let filters = Value::new(vec![
            FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice_key),
        ]);

        // Signer session passes Some(alice), including on subsequent routed refreshes.
        let signer_scope = Scope::default().with_session(alice.signer());
        assert!(matches!(signer_scope.session(), Some(Session::Signer(_))));
        let signer_sub =
            owner.subscribe(SubscribeInput::new(filters.live(), signer_scope), &routing);
        assert_eq!(*seen.lock().unwrap(), vec![(r1.clone(), Some(alice_key))]);
        placement.set(vec![(alice_key, vec![r1.clone(), r2.clone()])]);
        until(|| seen.lock().unwrap().len() == 2).await;
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(r1.clone(), Some(alice_key)), (r2.clone(), Some(alice_key))]
        );
        signer_sub.close();

        // ReadOnly session passes Some(alice).
        seen.lock().unwrap().clear();
        let readonly_scope = Scope::default()
            .with_exclusive_relays([r1.clone()])
            .with_session(Session::ReadOnly(alice_key));
        let readonly_sub = owner.subscribe(
            SubscribeInput::new(filters.live(), readonly_scope),
            &routing,
        );
        assert_eq!(*seen.lock().unwrap(), vec![(r1.clone(), Some(alice_key))]);
        readonly_sub.close();

        // Unscoped passes None.
        seen.lock().unwrap().clear();
        let unscoped = Scope::default().with_exclusive_relays([r1.clone()]);
        let unscoped_sub = owner.subscribe(SubscribeInput::new(filters.live(), unscoped), &routing);
        assert_eq!(*seen.lock().unwrap(), vec![(r1, None)]);
        unscoped_sub.close();
    }

    struct FnPolicy<F>(F);

    impl<F, Fut> fava_relay::AuthenticationPolicy for FnPolicy<F>
    where
        F: Fn(fava_relay::AuthenticationChallenge) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Option<fava_relay::AuthenticationDecision>>
            + Send
            + 'static,
    {
        fn decide(
            &self,
            challenge: fava_relay::AuthenticationChallenge,
        ) -> fava_relay::AuthenticationDecisionFuture {
            Box::pin((self.0)(challenge))
        }
    }

    #[tokio::test]
    async fn subscription_with_signer_session_authenticates_on_auth_required_and_receives_events_and_eose()
     {
        use fava_relay::{AuthenticationDecision, ClientMessage, RelayMessage};

        let alice = fava_test_support::TestAccount::new("alice");
        let alice_pk = alice.public_key();
        let protected = alice.note("protected content", 1).await;
        let relay_url = url("auth-sub");

        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);

        let policy_signer = alice.signer();
        let policy: Arc<dyn fava_relay::AuthenticationPolicy> = Arc::new(FnPolicy(
            move |challenge: fava_relay::AuthenticationChallenge| {
                let signer = Arc::clone(&policy_signer);
                async move {
                    assert_eq!(challenge.account, Some(alice_pk));
                    Some(AuthenticationDecision::Authenticate { signer })
                }
            },
        ));

        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            fava_event_model::EventInput {
                record: Arc::new(|arrival, after| {
                    if let Some(after) = after {
                        after(Some(arrival.event));
                    }
                }),
                settled: Arc::new(|task| task()),
            },
        )
        .auth_policies(vec![policy])
        .build();

        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(move |_, _| relay.clone()),
            Arc::new(|task| task()),
        )
        .build();

        let seen_events = Arc::new(Mutex::new(Vec::new()));
        let seen_eose = Arc::new(Mutex::new(Vec::new()));
        let seen_closed = Arc::new(Mutex::new(Vec::new()));
        let events_capture = Arc::clone(&seen_events);
        let eose_capture = Arc::clone(&seen_eose);
        let closed_capture = Arc::clone(&seen_closed);

        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default()
            .with_session(alice.signer())
            .with_exclusive_relays([relay_url.clone()]);
        let sub = owner.subscribe(
            SubscribeInput {
                hooks: Hooks {
                    on_event_seen: Some(Arc::new(move |_, event, relay| {
                        events_capture
                            .lock()
                            .unwrap()
                            .push((relay.clone(), event.id));
                    })),
                    on_eose: Some(Arc::new(move |_, relay| {
                        eose_capture.lock().unwrap().push(relay.clone());
                    })),
                    on_closed: Some(Arc::new(move |_, relay, message| {
                        closed_capture
                            .lock()
                            .unwrap()
                            .push((relay.clone(), message.to_owned()));
                    })),
                    on_skipped: None,
                },
                ..SubscribeInput::new(filters.live(), scope)
            },
            &routing,
        );

        mock.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id: first_id,
            ..
        } = mock.next_write().await.finish()
        else {
            panic!("expected initial REQ");
        };

        mock.reply(RelayMessage::Auth {
            challenge: "sub-challenge".into(),
        })
        .await;
        mock.reply(RelayMessage::Closed {
            subscription_id: first_id,
            message: "auth-required: login first".into(),
        })
        .await;

        let ClientMessage::Auth(auth_event) = mock.next_write().await.finish() else {
            panic!("expected AUTH response");
        };
        assert_eq!(auth_event.pubkey, alice_pk);
        assert!(auth_event.verify().is_ok());

        mock.reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;

        let ClientMessage::Req {
            subscription_id: second_id,
            ..
        } = mock.next_write().await.finish()
        else {
            panic!("expected rewritten REQ after AUTH OK");
        };

        mock.reply(RelayMessage::Event {
            subscription_id: second_id.clone(),
            event: protected.clone(),
        })
        .await;
        mock.reply(RelayMessage::Eose {
            subscription_id: second_id,
        })
        .await;

        until(|| !seen_eose.lock().unwrap().is_empty()).await;
        assert_eq!(
            *seen_events.lock().unwrap(),
            vec![(relay_url.clone(), protected.id)]
        );
        assert_eq!(*seen_eose.lock().unwrap(), vec![relay_url.clone()]);
        assert!(
            seen_closed.lock().unwrap().is_empty(),
            "auth-required close should be handled seamlessly without calling on_closed"
        );
        assert!(sub.requests().snapshot()[0].progress.snapshot().eose);
        sub.close();
        mock.disconnect();
    }

    #[tokio::test]
    async fn subscription_forwards_read_only_and_anonymous_auth_identity() {
        use fava_relay::{AuthenticationDecision, ClientMessage, RelayMessage};

        let alice = fava_test_support::TestAccount::new("alice");
        let alice_pk = alice.public_key();

        for (name, scope, expected_account) in [
            (
                "readonly",
                Scope::default()
                    .with_session(Session::ReadOnly(alice_pk))
                    .with_exclusive_relays([url("ro-auth")]),
                Some(alice_pk),
            ),
            (
                "anonymous",
                Scope::default().with_exclusive_relays([url("anon-auth")]),
                None,
            ),
        ] {
            let relay_url = scope.work_relays().iter().next().unwrap().clone();
            let transport = MockTransport::new();
            let mock = transport.relay(&relay_url);
            mock.stepped(true);

            let observed = Arc::new(Mutex::new(None::<Option<PublicKey>>));
            let observed_capture = Arc::clone(&observed);
            let policy: Arc<dyn fava_relay::AuthenticationPolicy> = Arc::new(FnPolicy(
                move |challenge: fava_relay::AuthenticationChallenge| {
                    let observed_capture = Arc::clone(&observed_capture);
                    async move {
                        *observed_capture.lock().unwrap() = Some(challenge.account);
                        Some(AuthenticationDecision::Decline)
                    }
                },
            ));

            let relay = Relay::builder(
                relay_url.clone(),
                Arc::new(transport.clone()),
                fava_event_model::EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .auth_policies(vec![policy])
            .build();

            let routing = FavaRouting::new();
            let owner = FavaSubscriptions::builder(
                Arc::new(move |_, _| relay.clone()),
                Arc::new(|task| task()),
            )
            .build();

            let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
            let sub = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);

            mock.next_connect().await.accept();
            let ClientMessage::Req { .. } = mock.next_write().await.finish() else {
                panic!("expected REQ for {name}");
            };
            mock.reply(RelayMessage::Auth {
                challenge: format!("challenge-{name}"),
            })
            .await;

            until(|| observed.lock().unwrap().is_some()).await;
            assert_eq!(
                *observed.lock().unwrap(),
                Some(expected_account),
                "case {name}"
            );
            sub.close();
            mock.disconnect();
        }
    }

    #[tokio::test]
    async fn subscribe_unrouted_ignores_routing_and_uses_explicit_relays_and_refilter() {
        let transport = MockTransport::new();
        let owner =
            FavaSubscriptions::builder(relays_over(&transport), Arc::new(|task| task())).build();
        let r1 = url("r1");

        // Default scope (`uses_routers() == true`) with no explicit relays opens zero requests
        // and stays empty across refilters.
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let default_sub =
            owner.subscribe_unrouted(SubscribeInput::new(filters.live(), Scope::default()));
        assert!(default_sub.requests().snapshot().is_empty());
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        tokio::task::yield_now().await;
        assert!(default_sub.requests().snapshot().is_empty());

        // `on_relays([r1])` asks `r1` and refilters through the shared implementation.
        let explicit_filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let explicit_scope = Scope::default().with_on_relays([r1.clone()]);
        let explicit_sub =
            owner.subscribe_unrouted(SubscribeInput::new(explicit_filters.live(), explicit_scope));
        let requests = explicit_sub.requests();
        assert_eq!(asked(&explicit_sub), BTreeSet::from([r1.clone()]));
        let mut changes = requests.changes();
        explicit_filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        changes.changed().await.unwrap();
        assert_eq!(
            requests.snapshot()[0].filters.as_ref(),
            &[FilterSnapshot::new().kind(KIND_METADATA)]
        );
    }

    #[tokio::test]
    async fn fixed_relay_subscribe_does_not_retain_routing_in_refilter_task() {
        struct DropTracker(Arc<()>);
        impl fava_routing::Router for DropTracker {
            fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
                let _ = &self.0;
                panic!("fixed-relay subscription must never consult routers");
            }
        }

        let marker = Arc::new(());
        let weak_marker = Arc::downgrade(&marker);
        let routing = FavaRouting::new();
        routing.install(fava_routing::Routers::new().with(DropTracker(marker)));

        let transport = MockTransport::new();
        let owner =
            FavaSubscriptions::builder(relays_over(&transport), Arc::new(|task| task())).build();
        let relay = url("r1");
        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default().with_exclusive_relays([relay]);
        let subscription = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);

        // Drop the caller's FavaRouting handle while the subscription and its refilter task stay alive.
        drop(routing);
        assert!(
            weak_marker.upgrade().is_none(),
            "fixed-relay refilter task must not retain FavaRouting"
        );
        // The subscription keeps refiltering cleanly without FavaRouting.
        let mut changes = subscription.requests().changes();
        filters
            .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
            .unwrap();
        changes.changed().await.unwrap();
        assert_eq!(
            subscription.requests().snapshot()[0].filters.as_ref(),
            &[FilterSnapshot::new().kind(KIND_METADATA)]
        );
    }

    #[tokio::test]
    async fn subscription_with_ephemeral_signer_drops_signer_immediately_while_open() {
        use fava_relay::{AuthenticationDecision, ClientMessage, RelayMessage};

        let relay_url = url("ephemeral-sub");
        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);

        let observed = Arc::new(Mutex::new(None::<Option<PublicKey>>));
        let observed_capture = Arc::clone(&observed);
        let policy: Arc<dyn fava_relay::AuthenticationPolicy> = Arc::new(FnPolicy(
            move |challenge: fava_relay::AuthenticationChallenge| {
                let observed_capture = Arc::clone(&observed_capture);
                async move {
                    *observed_capture.lock().unwrap() = Some(challenge.account);
                    Some(AuthenticationDecision::Decline)
                }
            },
        ));

        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .auth_policies(vec![policy])
        .build();

        let routing = FavaRouting::new();
        let owner = FavaSubscriptions::builder(
            Arc::new(move |_, _| relay.clone()),
            Arc::new(|task| task()),
        )
        .build();

        let ephemeral_account = fava_test_support::TestAccount::new("ephemeral-sub-signer");
        let ephemeral_pk = ephemeral_account.public_key();
        let ephemeral = ephemeral_account.signer();
        drop(ephemeral_account);
        let weak = Arc::downgrade(&ephemeral);

        let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let scope = Scope::default()
            .with_session(ephemeral)
            .with_exclusive_relays([relay_url.clone()]);
        let sub = owner.subscribe(SubscribeInput::new(filters.live(), scope), &routing);

        assert_eq!(
            weak.strong_count(),
            0,
            "fava-subscriptions must drop any signer from Scope immediately while subscription remains open"
        );

        // Account is still forwarded to fava-relay on NIP-42 AUTH even though signer is dropped.
        mock.next_connect().await.accept();
        let ClientMessage::Req { .. } = mock.next_write().await.finish() else {
            panic!("expected REQ");
        };
        mock.reply(RelayMessage::Auth {
            challenge: "ephemeral-sub-auth".into(),
        })
        .await;
        until(|| observed.lock().unwrap().is_some()).await;
        assert_eq!(*observed.lock().unwrap(), Some(Some(ephemeral_pk)));

        sub.close();
        mock.disconnect();
    }

    #[tokio::test]
    async fn fixed_filters_still_observe_async_router_updates_and_complete_backfill() {
        use fava_routing::{Destination, Router, RouterObservation, RouterWork, Routers};

        struct DynamicRouter(Live<Vec<RelayUrl>>);
        impl Router for DynamicRouter {
            fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
                let filters = request
                    .as_read()
                    .map(|read| read.filters().to_vec())
                    .unwrap_or_default();
                Box::new(DynamicWork {
                    relays: self.0.clone(),
                    filters,
                })
            }
        }
        struct DynamicWork {
            relays: Live<Vec<RelayUrl>>,
            filters: Vec<FilterSnapshot>,
        }
        impl RouterWork for DynamicWork {
            fn routes(&self, _: &[Destination]) -> RouterObservation {
                let relays = self.relays.snapshot();
                let finished = !relays.is_empty();
                RouterObservation {
                    destinations: relays
                        .iter()
                        .map(|relay| Destination {
                            relay: relay.clone(),
                            filters: self.filters.clone(),
                            covers: BTreeSet::new(),
                        })
                        .collect(),
                    finished,
                }
            }
            fn changes(&self) -> Option<fava_live::Changes> {
                Some(self.relays.changes())
            }
        }

        let later_relay = RelayUrl::parse("wss://late-route.example").unwrap();
        let transport = MockTransport::new();
        let transport_for_relay = transport.clone();
        let owner = FavaSubscriptions::builder(
            Arc::new(move |url: &RelayUrl, _| {
                fava_relay::Relay::builder(
                    url.clone(),
                    Arc::new(transport_for_relay.clone()),
                    fava_event_model::EventInput {
                        record: Arc::new(|_, _| {}),
                        settled: Arc::new(|task| task()),
                    },
                )
                .build()
            }),
            Arc::new(|task| task()),
        )
        .build();

        let picks = Value::new(Vec::<RelayUrl>::new());
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(DynamicRouter(picks.live())));

        // Closed/fixed filter input: filter_changes is immediately closed, yet route updates
        // must still be observed by the refilter task.
        let fixed_filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        let live_filters = fixed_filters.live();
        fixed_filters.close();
        assert!(live_filters.is_closed());

        let mut input = SubscribeInput::new(live_filters, Scope::default());
        input.close_on_eose = true;
        let sub = owner.subscribe(input, &routing);
        assert_eq!(*sub.backfill().snapshot(), Backfill::Pending);

        picks
            .set(vec![later_relay.clone()])
            .expect("dynamic router picks stay open");
        until(|| *sub.backfill().snapshot() == Backfill::Complete).await;
        assert!(
            transport
                .sent()
                .iter()
                .any(|sent| matches!(sent, fava_transport_mock::Sent::Req { relay, .. } if relay == &later_relay)),
            "late routed relay must be queried even when filter input is fixed/closed"
        );
    }
}
