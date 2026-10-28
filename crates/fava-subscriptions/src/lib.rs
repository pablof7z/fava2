//! Relay demand for an observation's live filters.
#![doc = include_str!("../README.md")]

use fava_live::{Live, Value};
use fava_primitives::{Filter, PublicKey, RelayUrl};
use fava_relay::{Relay, Req, ReqProgress, ReqState};
use fava_routing::{FavaRouting, Route, RouteRequest};
use fava_scope::ResolvedScope;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// One relay a subscription currently asks something of: the filters sent there, and that
/// relay's own REQ progress.
///
/// `filters` can be narrower than the subscription's own filters, when routing narrowed what one
/// relay in particular needs to be asked. Keeping `progress` (or any clone of it) retains that
/// relay's underlying `fava_relay::Req` until the last such view is dropped or the producer
/// closes it, even after the subscription that created this `RelayRequest` is itself dropped.
///
/// See [`FavaSubscriptions::subscribe`]'s example, which reads a `RelayRequest` out of the
/// `RelayRequests` it returns.
#[derive(Clone)]
pub struct RelayRequest {
    /// The relay this demand names.
    pub relay: RelayUrl,
    /// The filters actually sent to `relay`.
    pub filters: Arc<[Filter]>,
    /// This relay's own `fava_relay::Req` progress.
    pub progress: Live<ReqProgress>,
}
type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync;
struct HeldRequest {
    filters: Arc<[Filter]>,
    request: Arc<Req>,
}
struct Requests {
    held: Mutex<BTreeMap<RelayUrl, HeldRequest>>,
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
    /// let scope = ResolvedScope::from(Scope::new().exclusive_relays([relay.clone()]));
    ///
    /// let subscription = subscriptions.subscribe(filters.live(), scope);
    /// let requests = subscription.requests();
    /// assert_eq!(requests.snapshot()[0].relay, relay);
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
            held: Mutex::new(BTreeMap::new()),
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
            owner: Arc::new(Owner { demands, task }),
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
    let mut held = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
    // A relay no longer wanted drops its REQ; a held relay's REQ is moved to its new filters by
    // `fava-relay`, which decides what that means on the wire.
    held.retain(|relay, _| wanted.contains_key(relay));
    for (relay, filters) in wanted {
        if let Some(existing) = held.get_mut(&relay) {
            existing.request.set_filters(filters.clone());
            existing.filters = filters.into();
        } else {
            let request = relay_for(&relay, scope.account()).request(filters.clone());
            held.insert(
                relay,
                HeldRequest {
                    filters: filters.into(),
                    request: Arc::new(request),
                },
            );
        }
    }
    let current = held
        .iter()
        .map(|(relay, held)| RelayRequest {
            relay: relay.clone(),
            filters: Arc::clone(&held.filters),
            progress: held
                .request
                .progress()
                .keep_alive(Arc::clone(&held.request)),
        })
        .collect::<Arc<[RelayRequest]>>();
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
    task: Option<tokio::task::JoinHandle<()>>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
        self.demands
            .held
            .lock()
            .expect("subscription demands lock poisoned")
            .clear();
        self.demands.live.close();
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
    /// Returns the relays this subscription is currently asking something of, and the exact
    /// filters sent to each.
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
    /// demand like `requests()` does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::sync::Arc;
    /// # use fava_live::Value;
    /// # use fava_routing::FavaRouting;
    /// # use fava_scope::{ResolvedScope, Scope, Sources};
    /// # use fava_subscriptions::{Eose, FavaSubscriptions};
    /// # use fava_primitives::{Filter, Kind};
    /// let subscriptions = FavaSubscriptions::new(
    ///     FavaRouting::new(),
    ///     Arc::new(|_, _| unreachable!("local-only scope must not create a relay")),
    /// );
    /// let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
    /// let local = ResolvedScope::from(Scope {
    ///     sources: Sources { use_relays: Some(false), ..Default::default() },
    ///     ..Default::default()
    /// });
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
                        let relay = request.relay.clone();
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
        let scope = ResolvedScope::from(Scope::new().use_relays(false));
        assert!(
            owner
                .subscribe(filters.live(), scope)
                .requests()
                .snapshot()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn refilter_moves_held_req_and_empty_filters_release_demand() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let owner = FavaSubscriptions::new(
            FavaRouting::new(),
            Arc::new(|url, _| Relay::new(url.clone(), Arc::new(Offline), Arc::new(|_| {}))),
        );
        let filters = Value::new(vec![Filter::new().kind(Kind::TEXT_NOTE)]);
        let scope = ResolvedScope::from(Scope::new().exclusive_relays([relay.clone()]));
        let subscription = owner.subscribe(filters.live(), scope);
        let requests = subscription.requests();
        assert_eq!(requests.snapshot()[0].relay, relay);
        let before = Arc::as_ptr(&subscription.owner.demands.held.lock().unwrap()[&relay].request);
        let mut changes = requests.changes();
        filters
            .set(vec![Filter::new().kind(Kind::METADATA)])
            .unwrap();
        changes.changed().await.unwrap();
        let after = Arc::as_ptr(&subscription.owner.demands.held.lock().unwrap()[&relay].request);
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
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some([first.clone(), second.clone()].into())),
                ..Default::default()
            },
            ..Default::default()
        });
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
            .find(|request| request.relay == one.0)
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
}
