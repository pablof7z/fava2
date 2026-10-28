//! Relay demand for an observation's live filters.
#![doc = include_str!("../README.md")]

use fava_live::{Live, Value};
use fava_primitives::{Filter, PublicKey, RelayUrl};
use fava_relay::{Relay, Req, ReqProgress, ReqState};
use fava_routing::{FavaRouting, Route, RouteRequest};
use fava_scope::ResolvedScope;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// One relay a subscription currently asks something of: the connection holding the REQ, the
/// filters sent there, and that REQ's own progress.
///
/// `relay` is the `fava_relay::Relay` the REQ was opened on, so `relay.connected()` and
/// `relay.connect_error()` are the status of that exact connection (the pool keys connections by
/// URL and account) and `relay.url()` is its URL. A `Pending` `progress` while `connected()` is
/// false is a REQ waiting for the relay to come online. Holding `relay` keeps the connection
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
    /// The filters actually sent to `relay`.
    pub filters: Arc<[Filter]>,
    /// This relay's own `fava_relay::Req` progress.
    pub progress: Live<ReqProgress>,
}
type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync;
struct HeldRequest {
    relay: Relay,
    filters: Arc<[Filter]>,
    request: Arc<Req>,
}
struct Requests {
    /// `None` once closed.
    held: Mutex<Option<BTreeMap<RelayUrl, HeldRequest>>>,
    live: Value<Arc<[RelayRequest]>>,
}

/// The owner of relay demand for every subscription an app opens.
///
/// A cheap, `Clone` handle onto a shared `fava_routing::FavaRouting` and a relay factory callback
/// supplied at construction, called to get or create a relay for one `(relay, account)` pair
/// whenever demand needs it — whether that factory pools relays or builds a fresh one each time
/// is entirely its own choice, not this crate's.
///
/// `FavaSubscriptions` holds no subscription state itself: each call to `subscribe` creates and owns
/// its own demand.
#[derive(Clone)]
pub struct FavaSubscriptions {
    routing: FavaRouting,
    relay_for: Arc<RelayFor>,
}

impl FavaSubscriptions {
    /// Creates a subscription owner over `routing` (shared across every subscription it opens)
    /// and `relay_for`, called to get or create the `fava_relay::Relay` for one `(relay,
    /// account)` pair whenever a subscription actually needs to ask that relay for something.
    ///
    /// See [`FavaSubscriptions::subscribe`]'s example, which constructs a `FavaSubscriptions` this way
    /// before using it.
    pub fn new(routing: FavaRouting, relay_for: Arc<RelayFor>) -> Self {
        Self { routing, relay_for }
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
    /// # use fava_scope::{ResolvedScope, Scope};
    /// # use fava_subscriptions::FavaSubscriptions;
    /// # use fava_primitives::{Filter, Kind, RelayUrl};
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
    ///     Arc::new(|url, _| Relay::new(url.clone(), Arc::new(Offline), Arc::new(|_| {}))),
    /// );
    /// let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
    /// let scope = ResolvedScope::from(Scope::new().with_exclusive_relays([relay.clone()]));
    ///
    /// let subscription = subscriptions.subscribe(filters.live(), scope);
    /// let requests = subscription.requests();
    /// assert_eq!(requests.snapshot()[0].relay.url(), &relay);
    /// assert_eq!(requests.snapshot()[0].filters.as_ref(), &[Filter::new().kind(Kind::TEXT_NOTE)]);
    ///
    /// // Refiltering moves the relay's held REQ to the new filters.
    /// let mut changes = requests.changes();
    /// filters.set(vec![Filter::new().kind(Kind::METADATA)]).unwrap();
    /// changes.changed().await.unwrap();
    /// assert_eq!(
    ///     requests.snapshot()[0].filters.as_ref(),
    ///     &[Filter::new().kind(Kind::METADATA)]
    /// );
    /// # }
    /// ```
    pub fn subscribe(&self, filters: Live<Vec<Filter>>, scope: ResolvedScope) -> RelayRequests {
        let mut filter_changes = filters.changes();
        let current = (*filters.snapshot()).clone();
        let mut route = (scope.uses_routers() && !current.is_empty())
            .then(|| self.routing.route(RouteRequest::read(current.clone())));
        let demands = Arc::new(Requests {
            held: Mutex::new(Some(BTreeMap::new())),
            live: Value::new(Arc::from([])),
        });
        refresh(&current, &scope, route.as_ref(), &self.relay_for, &demands);
        let mut route_changes = route.as_ref().map(|route| route.live().changes());
        let routing = self.routing.clone();
        let relay_for = Arc::clone(&self.relay_for);
        let retained = Arc::clone(&demands);
        let task = scope.uses_relays().then(|| tokio::spawn(async move {
            loop {
                let inputs_changed = tokio::select! {
                    result = filter_changes.changed() => if result.is_err() { return; } else { true },
                    result = async { match &mut route_changes { Some(changes) => changes.changed().await, None => std::future::pending().await } } => if result.is_err() { return; } else { false },
                };
                let current = (*filters.snapshot()).clone();
                if inputs_changed && scope.uses_routers() {
                    route = (!current.is_empty()).then(|| routing.route(RouteRequest::read(current.clone())));
                    route_changes = route.as_ref().map(|route| route.live().changes());
                }
                refresh(&current, &scope, route.as_ref(), &relay_for, &retained);
            }
        }));
        RelayRequests {
            owner: Arc::new(Owner {
                demands,
                task: Mutex::new(task),
            }),
        }
    }
}

fn refresh(
    filters: &[Filter],
    scope: &ResolvedScope,
    route: Option<&Route>,
    relay_for: &Arc<RelayFor>,
    demand_set: &Requests,
) {
    let mut wanted = BTreeMap::<RelayUrl, Vec<Filter>>::new();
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
    // A relay no longer wanted drops its REQ; a held relay's REQ is moved to its new filters by
    // `fava-relay`, which decides what that means on the wire.
    held.retain(|relay, _| wanted.contains_key(relay));
    for (relay, filters) in wanted {
        if let Some(existing) = held.get_mut(&relay) {
            existing.request.set_filters(filters.clone());
            existing.filters = filters.into();
        } else {
            let connection = relay_for(&relay, scope.account());
            let request = connection.request(filters.clone());
            held.insert(
                relay,
                HeldRequest {
                    relay: connection,
                    filters: filters.into(),
                    request: Arc::new(request),
                },
            );
        }
    }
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
}
fn add_filters(
    wanted: &mut BTreeMap<RelayUrl, Vec<Filter>>,
    relay: RelayUrl,
    filters: Vec<Filter>,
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
        drop(held.take());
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
pub struct RelayRequests {
    owner: Arc<Owner>,
}
impl RelayRequests {
    /// Releases this subscription's relay demand now, however many values from it an app still
    /// holds.
    ///
    /// Every held `fava_relay::Req` is dropped (its relay is told to close the REQ), the refilter
    /// task ends, and `requests()` publishes an empty set and closes; `eose()` reads `Waiting` and
    /// closes. A refilter already running cannot open a REQ afterwards. Calling it again does
    /// nothing; dropping the last holder closes the same way.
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

    /// Whether this subscription's relays have caught up, folded from [`Self::requests`] and
    /// each request's `progress`, live.
    ///
    /// `Closed` names the first relay, in URL order, that closed its request, and wins over the
    /// others; `Received` needs at least one request and every request's EOSE; anything else,
    /// including holding no request at all, is `Waiting`. A reconnect resets a relay's progress,
    /// so `Received` and `Closed` can return to `Waiting`. The returned value retains this
    /// demand like `requests()` does. After [`Self::close`] it reads `Waiting` and is closed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::sync::Arc;
    /// # use fava_live::Value;
    /// # use fava_routing::FavaRouting;
    /// # use fava_scope::{ResolvedScope, Scope};
    /// # use fava_subscriptions::{Eose, FavaSubscriptions};
    /// # use fava_primitives::{Filter, Kind};
    /// let subscriptions = FavaSubscriptions::new(
    ///     FavaRouting::new(),
    ///     Arc::new(|_, _| unreachable!("local-only scope must not create a relay")),
    /// );
    /// let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
    /// let local = ResolvedScope::from(Scope::new().with_use_relays(false));
    /// // No relay request: there is no relay to catch up with.
    /// let demand = subscriptions.subscribe(filters.live(), local);
    /// assert_eq!(*demand.eose().snapshot(), Eose::Waiting);
    /// ```
    pub fn eose(&self) -> Live<Eose> {
        self.requests()
            .map(|requests| {
                requests
                    .iter()
                    .map(|request| {
                        let relay = request.relay.url().clone();
                        request
                            .progress
                            .map(move |progress| (relay.clone(), progress.clone()))
                    })
                    .collect::<Vec<_>>()
            })
            .all()
            .map(|progress| {
                if let Some((relay, message)) =
                    progress.iter().find_map(|request| match &request.1.state {
                        ReqState::Closed(message) => Some((request.0.clone(), message.clone())),
                        _ => None,
                    })
                {
                    Eose::Closed { relay, message }
                } else if !progress.is_empty() && progress.iter().all(|request| request.1.eose) {
                    Eose::Received
                } else {
                    Eose::Waiting
                }
            })
    }
}

/// Whether a subscription's relays have caught up: [`RelayRequests::eose`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Eose {
    /// The subscription holds no relay request, or a request still waits for its relay's EOSE.
    Waiting,
    /// Every relay request has received its relay's EOSE.
    Received,
    /// `relay` closed its request with a `CLOSED` message, carried here.
    Closed {
        /// The relay that closed the request.
        relay: RelayUrl,
        /// The relay's `CLOSED` message.
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_primitives::Kind;
    use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
    use fava_scope::Scope;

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
            Arc::new(|_, _| panic!("local read created relay")),
        );
        let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
        let scope = ResolvedScope::from(Scope::new().with_use_relays(false));
        assert!(
            owner
                .subscribe(filters.live(), scope)
                .requests()
                .snapshot()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn request_names_the_connection_the_factory_returned() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let made = Relay::new(relay.clone(), Arc::new(Offline), Arc::new(|_| {}));
        let handed_out = made.clone();
        let owner =
            FavaSubscriptions::new(FavaRouting::new(), Arc::new(move |_, _| handed_out.clone()));
        let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
        let scope = ResolvedScope::from(Scope::new().with_exclusive_relays([relay.clone()]));
        let subscription = owner.subscribe(filters.live(), scope);
        let requests = subscription.requests();
        let request = requests.snapshot()[0].clone();
        assert_eq!(request.relay.url(), &relay);
        assert!(request.relay.connected().ptr_eq(&made.connected()));
        assert!(!*request.relay.connected().snapshot());
        assert_eq!(request.progress.snapshot().state, ReqState::Pending);
    }

    #[tokio::test]
    async fn refilter_moves_held_req_and_empty_filters_release_demand() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(|url, _| Relay::new(url.clone(), Arc::new(Offline), Arc::new(|_| {}))),
        );
        let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
        let scope = ResolvedScope::from(Scope::new().with_exclusive_relays([relay.clone()]));
        let subscription = owner.subscribe(filters.live(), scope);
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
            .set(vec![Filter::new().kind(Kind::METADATA)])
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
            &[Filter::new().kind(Kind::METADATA)]
        );
        filters.set(vec![]).unwrap();
        changes.changed().await.unwrap();
        assert!(requests.snapshot().is_empty());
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

    struct Writer(tokio::sync::mpsc::UnboundedSender<fava_relay::OutboundFrame>);
    impl fava_relay::TransportWriter for Writer {
        fn write(&self, frame: fava_relay::OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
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
        tokio::sync::mpsc::Sender<Result<fava_relay::InboundFrame, TransportError>>,
    ) {
        let (relay, session) = connections.recv().await.unwrap();
        let (written, mut outbound) = tokio::sync::mpsc::unbounded_channel();
        let (replies, incoming) = tokio::sync::mpsc::channel(4);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(Writer(written)),
                    incoming,
                })
                .is_ok()
        );
        match outbound.recv().await.unwrap() {
            fava_relay::OutboundFrame::Req {
                subscription_id, ..
            } => (relay, subscription_id, replies),
            frame => panic!("expected a REQ, got {frame:?}"),
        }
    }

    async fn until(eose: &mut Live<Eose>, wanted: &Eose) {
        while *eose.snapshot() != *wanted {
            eose.changed().await.unwrap();
        }
    }

    #[tokio::test]
    async fn eose_is_received_from_every_relay_and_closed_wins() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let transport = Arc::new(Answered(connect));
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |url, _| Relay::new(url.clone(), transport.clone(), Arc::new(|_| {}))),
        );
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let second = RelayUrl::parse("wss://second.example").unwrap();
        let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
        let scope = ResolvedScope::from(
            Scope::new().with_exclusive_relays([first.clone(), second.clone()]),
        );
        let subscription = owner.subscribe(filters.live(), scope);
        let mut eose = subscription.eose();
        assert_eq!(*eose.snapshot(), Eose::Waiting);

        let one = accept(&mut connections).await;
        let other = accept(&mut connections).await;
        let eose_frame = |id: &String| {
            Ok(fava_relay::InboundFrame::Eose {
                subscription_id: id.clone(),
            })
        };
        one.2.send(eose_frame(&one.1)).await.unwrap();
        let mut progress = subscription
            .requests()
            .snapshot()
            .iter()
            .find(|request| request.relay.url() == &one.0)
            .unwrap()
            .progress
            .clone();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
        assert_eq!(*eose.snapshot(), Eose::Waiting, "one relay still owes EOSE");

        other.2.send(eose_frame(&other.1)).await.unwrap();
        until(&mut eose, &Eose::Received).await;

        other
            .2
            .send(Ok(fava_relay::InboundFrame::Closed {
                subscription_id: other.1.clone(),
                message: "rate-limited: slow down".into(),
            }))
            .await
            .unwrap();
        until(
            &mut eose,
            &Eose::Closed {
                relay: other.0.clone(),
                message: "rate-limited: slow down".into(),
            },
        )
        .await;
    }
    #[tokio::test]
    async fn close_releases_the_req_while_values_are_held_and_is_idempotent() {
        let (connect, mut connections) = tokio::sync::mpsc::unbounded_channel();
        let transport = Arc::new(Answered(connect));
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(move |url, _| Relay::new(url.clone(), transport.clone(), Arc::new(|_| {}))),
        );
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
        let scope = ResolvedScope::from(Scope::new().with_exclusive_relays([relay.clone()]));
        let subscription = owner.subscribe(filters.live(), scope);
        let requests = subscription.requests();
        let eose = subscription.eose();
        let held = requests.snapshot()[0].clone();

        // Accept the connection by hand to read the frames written after the REQ.
        let (connected, session) = connections.recv().await.unwrap();
        assert_eq!(connected, relay);
        let (written, mut outbound) = tokio::sync::mpsc::unbounded_channel();
        let (_replies, incoming) = tokio::sync::mpsc::channel(4);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(Writer(written)),
                    incoming,
                })
                .is_ok()
        );
        let id = match outbound.recv().await.unwrap() {
            fava_relay::OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected a REQ, got {frame:?}"),
        };

        subscription.close();
        match outbound.recv().await.unwrap() {
            fava_relay::OutboundFrame::Close { subscription_id } => assert_eq!(subscription_id, id),
            frame => panic!("expected a CLOSE, got {frame:?}"),
        }
        assert!(requests.snapshot().is_empty());
        assert!(
            requests.changes().changed().await.is_err(),
            "requests() is closed"
        );
        assert_eq!(*eose.snapshot(), Eose::Waiting);
        assert!(eose.changes().changed().await.is_err(), "eose() is closed");
        assert_eq!(held.relay.url(), &relay);

        // A refilter after close opens nothing.
        filters
            .set(vec![Filter::new().kind(Kind::METADATA)])
            .unwrap();
        tokio::task::yield_now().await;
        assert!(subscription.owner.demands.held.lock().unwrap().is_none());
        subscription.close();
        drop(requests);
    }
}
