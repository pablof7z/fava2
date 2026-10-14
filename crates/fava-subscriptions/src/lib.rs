//! One retained Events observation and its relay demand.

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::ThreadId;

use fava_event_model::EventRecord;
use fava_events::{Events, Observation, Occurrences as EventOccurrences};
use fava_live::{Changes, Level, Live, Value};
use fava_relay::{Relay, Req, ReqProgress};
use fava_routing::{Route, RouteRequest, Routing};
use fava_scope::ResolvedScope;
use nostr::prelude::{Filter, PublicKey, RelayUrl};
use tokio_util::task::TaskTracker;

/// The filters of one read. A live request changes its existing observation
/// and relay demand; it does not create a second read path.
#[derive(Clone)]
pub enum Request {
    Fixed(Arc<[Filter]>),
    Live(Live<Vec<Filter>>),
}

impl Request {
    pub fn live(filters: Live<Vec<Filter>>) -> Self {
        Self::Live(filters)
    }
    fn filters(&self) -> Vec<Filter> {
        match self {
            Self::Fixed(filters) => filters.to_vec(),
            Self::Live(filters) => (*filters.snapshot()).clone(),
        }
    }
    fn changes(&self) -> Option<Changes> {
        match self {
            Self::Fixed(_) => None,
            Self::Live(filters) => Some(filters.changes()),
        }
    }
}

impl From<Filter> for Request {
    fn from(filter: Filter) -> Self {
        Self::Fixed(Arc::from([filter]))
    }
}
impl From<Vec<Filter>> for Request {
    fn from(filters: Vec<Filter>) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}
impl<const N: usize> From<[Filter; N]> for Request {
    fn from(filters: [Filter; N]) -> Self {
        Self::Fixed(Arc::from(filters))
    }
}

/// A relay demand currently held by a subscription.
#[derive(Clone)]
pub struct Demand {
    pub relay: RelayUrl,
    pub filters: Arc<[Filter]>,
    pub progress: Live<ReqProgress>,
}

type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Option<Relay> + Send + Sync;

struct HeldDemand {
    filters: Arc<[Filter]>,
    request: Arc<Req>,
}

struct Demands {
    held: Mutex<BTreeMap<RelayUrl, HeldDemand>>,
    live: Value<Arc<[Demand]>>,
    #[cfg(test)]
    refresh_pause: Mutex<Option<RefreshPause>>,
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum RefreshPoint {
    AfterRefilter,
    AfterDemandPublication,
}

#[cfg(test)]
struct RefreshPause {
    point: RefreshPoint,
    reached: std::sync::mpsc::Sender<()>,
    resume: std::sync::mpsc::Receiver<()>,
}

#[cfg(test)]
impl Demands {
    fn pause(&self, point: RefreshPoint) {
        let pause = {
            let mut pause = self
                .refresh_pause
                .lock()
                .expect("subscription refresh pause poisoned");
            if pause.as_ref().is_some_and(|pause| pause.point == point) {
                pause.take()
            } else {
                None
            }
        };
        if let Some(pause) = pause {
            let _ = pause.reached.send(());
            let _ = pause.resume.recv();
        }
    }
}

#[derive(Clone)]
pub struct Subscriptions {
    events: Events,
    routing: Routing,
    relay_for: Arc<RelayFor>,
    owner: Arc<Owner>,
}

struct Owner {
    admission: Admission,
    state: Mutex<OwnerState>,
    tasks: TaskTracker,
}

#[derive(Default)]
struct Admission {
    state: Mutex<AdmissionState>,
    available: Condvar,
}

#[derive(Default)]
struct AdmissionState {
    owner: Option<ThreadId>,
    depth: usize,
}

struct AdmissionGuard<'a> {
    admission: &'a Admission,
    owner: ThreadId,
}

impl Admission {
    fn lock(&self) -> AdmissionGuard<'_> {
        let owner = std::thread::current().id();
        let mut state = self.state.lock().expect("subscriptions admission poisoned");
        while state.owner.as_ref().is_some_and(|held| *held != owner) {
            state = self
                .available
                .wait(state)
                .expect("subscriptions admission poisoned");
        }
        state.owner = Some(owner);
        state.depth += 1;
        AdmissionGuard {
            admission: self,
            owner,
        }
    }
}

impl Drop for AdmissionGuard<'_> {
    fn drop(&mut self) {
        let mut state = self
            .admission
            .state
            .lock()
            .expect("subscriptions admission poisoned");
        assert_eq!(state.owner, Some(self.owner));
        state.depth -= 1;
        if state.depth == 0 {
            state.owner = None;
            self.admission.available.notify_one();
        }
    }
}

struct OwnerState {
    closed: bool,
    subscriptions: Vec<std::sync::Weak<SubscriptionOwner>>,
}

impl Subscriptions {
    pub fn new(events: Events, routing: Routing, relay_for: Arc<RelayFor>) -> Self {
        Self {
            events,
            routing,
            relay_for,
            owner: Arc::new(Owner {
                admission: Admission::default(),
                state: Mutex::new(OwnerState {
                    closed: false,
                    subscriptions: Vec::new(),
                }),
                tasks: TaskTracker::new(),
            }),
        }
    }

    pub fn subscribe(&self, request: impl Into<Request>, scope: ResolvedScope) -> Subscription {
        // Routers may synchronously open their own scoped subscriptions while
        // this admission is held. Nested calls on this thread share the gate;
        // shutdown and other threads still wait for the whole construction.
        let _admission = self.owner.admission.lock();
        let request = request.into();
        let filters = request.filters();
        let observation = Arc::new(self.events.observe(
            filters.clone(),
            scope.cache(),
            scope.admitted_relays(),
        ));
        let route = (scope.uses_routers() && !filters.is_empty())
            .then(|| self.routing.route(RouteRequest::read(filters, [])));
        let demands = Arc::new(Demands {
            held: Mutex::new(BTreeMap::new()),
            live: Value::new(Arc::from([])),
            #[cfg(test)]
            refresh_pause: Mutex::new(None),
        });
        let closed = self
            .owner
            .state
            .lock()
            .expect("subscriptions owner lock poisoned")
            .closed;
        if !closed {
            refresh(
                &request,
                observation.as_ref(),
                &scope,
                route.as_ref(),
                &self.relay_for,
                &demands,
            );
        }
        let mut request_changes = request.changes();
        let mut route = route;
        let mut route_changes = route.as_ref().map(|route| route.live().changes());
        let task = (!closed && (request_changes.is_some() || route_changes.is_some())).then(|| {
            let request = request.clone();
            let scope = scope.clone();
            let observation = Arc::clone(&observation);
            let routing = self.routing.clone();
            let relay_for = Arc::clone(&self.relay_for);
            let demands = Arc::clone(&demands);
            let ticket = self.owner.tasks.token();
            tokio::spawn(async move {
                let _ticket = ticket;
                loop {
                    let inputs_changed = tokio::select! {
                        result = async { match &mut request_changes { Some(changes) => changes.changed().await, None => std::future::pending().await } } => if result.is_err() { return; } else { true },
                        result = async { match &mut route_changes { Some(changes) => changes.changed().await, None => std::future::pending().await } } => if result.is_err() { return; } else { false },
                    };
                    if inputs_changed && scope.uses_routers() {
                        let filters = request.filters();
                        route = (!filters.is_empty())
                            .then(|| routing.route(RouteRequest::read(filters, [])));
                        route_changes = route.as_ref().map(|route| route.live().changes());
                    }
                    refresh(&request, observation.as_ref(), &scope, route.as_ref(), &relay_for, &demands);
                }
            })
        });
        let owner = Arc::new(SubscriptionOwner {
            observation,
            demands,
            task: Mutex::new(task),
        });
        let stopped = {
            let mut state = self
                .owner
                .state
                .lock()
                .expect("subscriptions owner lock poisoned");
            state
                .subscriptions
                .retain(|subscription| subscription.strong_count() != 0);
            state.subscriptions.push(Arc::downgrade(&owner));
            state.closed
        };
        if stopped {
            owner.stop();
        }
        Subscription { owner }
    }

    /// Stops every retained subscription and waits for its live request work.
    pub fn shutdown(&self) -> impl std::future::Future<Output = ()> + Send + 'static + use<> {
        let _admission = self.owner.admission.lock();
        let subscriptions = {
            let mut state = self
                .owner
                .state
                .lock()
                .expect("subscriptions owner lock poisoned");
            state.closed = true;
            std::mem::take(&mut state.subscriptions)
        };
        self.owner.tasks.close();
        for subscription in subscriptions
            .into_iter()
            .filter_map(|subscription| subscription.upgrade())
        {
            subscription.stop();
        }
        let tasks = self.owner.tasks.clone();
        async move { tasks.wait().await }
    }
}

fn refresh(
    request: &Request,
    observation: &Observation,
    scope: &ResolvedScope,
    route: Option<&Route>,
    relay_for: &Arc<RelayFor>,
    demand_set: &Arc<Demands>,
) {
    let filters = request.filters();
    let mut demands = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
    observation.refilter(filters.clone(), scope.cache(), scope.admitted_relays());
    #[cfg(test)]
    demand_set.pause(RefreshPoint::AfterRefilter);
    let mut wanted = BTreeMap::<RelayUrl, Vec<Filter>>::new();
    if scope.relays() && !filters.is_empty() {
        for relay in scope.work_relays() {
            add_filters(&mut wanted, relay.clone(), filters.clone());
        }
        if scope.uses_routers() {
            if let Some(route) = route {
                for destination in route.snapshot().destinations() {
                    add_filters(
                        &mut wanted,
                        destination.relay().clone(),
                        destination.filters().to_vec(),
                    );
                }
            }
        }
    }
    let mut held = std::mem::take(&mut *demands);
    let mut next = BTreeMap::new();
    let mut displaced = Vec::new();
    for (relay, filters) in wanted {
        match held.remove(&relay) {
            Some(existing) if existing.filters.as_ref() == filters.as_slice() => {
                next.insert(relay, existing);
            }
            Some(existing) => {
                if let Some(owner) = relay_for(&relay, scope.account()) {
                    // Take the replacement before the previous REQ is released.
                    next.insert(
                        relay,
                        HeldDemand {
                            filters: Arc::from(filters.clone()),
                            request: Arc::new(owner.request(filters)),
                        },
                    );
                    displaced.push(existing);
                } else {
                    next.insert(relay, existing);
                }
            }
            None => {
                if let Some(owner) = relay_for(&relay, scope.account()) {
                    next.insert(
                        relay,
                        HeldDemand {
                            filters: Arc::from(filters.clone()),
                            request: Arc::new(owner.request(filters)),
                        },
                    );
                }
            }
        }
    }
    // Both displaced and no-longer-wanted demands stay alive until every
    // desired replacement or addition has been acquired.
    *demands = next;
    let current = demands
        .iter()
        .map(|(relay, held)| Demand {
            relay: relay.clone(),
            filters: Arc::clone(&held.filters),
            // A demand outlives a replacement snapshot only while its progress
            // is observed. Retain its REQ directly: retaining the subscription
            // owner here would cycle through the live demand projection.
            progress: held
                .request
                .progress()
                .retain_registration(Arc::clone(&held.request)),
        })
        .collect::<Arc<[_]>>();
    let _ = demand_set.live.set(current);
    #[cfg(test)]
    demand_set.pause(RefreshPoint::AfterDemandPublication);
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

struct SubscriptionOwner {
    observation: Arc<Observation>,
    demands: Arc<Demands>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for SubscriptionOwner {
    fn drop(&mut self) {
        self.stop();
    }
}

impl SubscriptionOwner {
    fn stop(&self) {
        if let Some(task) = self
            .task
            .lock()
            .expect("subscription task lock poisoned")
            .take()
        {
            task.abort();
        }
        self.demands
            .held
            .lock()
            .expect("subscription demands lock poisoned")
            .clear();
        self.demands.live.close();
        self.observation.close();
    }
}

pub struct Subscription {
    owner: Arc<SubscriptionOwner>,
}

impl Subscription {
    pub fn records(&self) -> Live<Arc<[EventRecord]>> {
        self.owner
            .observation
            .records()
            .retain_registration(Arc::clone(&self.owner))
    }
    pub fn occurrences(&self) -> Occurrences {
        Occurrences {
            occurrences: self.owner.observation.occurrences(),
            _owner: Arc::clone(&self.owner),
        }
    }
    /// The current relay demands. A live request or route update replaces this
    /// value before releasing displaced REQs, so consumers can resample it.
    pub fn demands(&self) -> Live<Arc<[Demand]>> {
        self.owner
            .demands
            .live
            .live()
            .retain_registration(Arc::clone(&self.owner))
    }

    /// Captures records, demands and each demand's progress from one applied
    /// subscription transition. Progress cursors are armed before their
    /// frozen levels are read so a later change cannot be missed by a waiter.
    pub fn current(
        &self,
    ) -> (
        Level<Arc<[EventRecord]>>,
        Arc<[Demand]>,
        Vec<(Live<ReqProgress>, Level<ReqProgress>)>,
    ) {
        let _transition = self
            .owner
            .demands
            .held
            .lock()
            .expect("subscription demands lock poisoned");
        let records = self.owner.observation.records().level();
        let demands = (*self.owner.demands.live.live().snapshot()).clone();
        let progress = demands
            .iter()
            .map(|demand| {
                let progress = demand.progress.clone();
                let level = progress.level();
                (progress, level)
            })
            .collect();
        (records, demands, progress)
    }

    #[cfg(test)]
    fn pause_next_refresh(
        &self,
        point: RefreshPoint,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (reached, wait_for_reached) = std::sync::mpsc::channel();
        let (resume, wait_for_resume) = std::sync::mpsc::channel();
        *self
            .owner
            .demands
            .refresh_pause
            .lock()
            .expect("subscription refresh pause poisoned") = Some(RefreshPause {
            point,
            reached,
            resume: wait_for_resume,
        });
        (wait_for_reached, resume)
    }
}

/// Transient matching records that retain the subscription until dropped.
pub struct Occurrences {
    occurrences: EventOccurrences,
    _owner: Arc<SubscriptionOwner>,
}

impl Occurrences {
    pub fn next(&self) -> Option<EventRecord> {
        self.occurrences.next()
    }

    pub fn changes(&self) -> Changes {
        self.occurrences.changes()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Mutex, mpsc as std_mpsc};
    use std::time::Duration;

    use fava_event_model::{Event, EventRecord};
    use fava_live::Value;
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Relay, ReqState, Transport, TransportError,
        TransportSession, TransportWriter,
    };
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};
    use tokio::sync::{mpsc, oneshot};

    use fava_scope::{Scope, Sources, Update};

    use super::{Events, RefreshPoint, Request, ResolvedScope, Routing, Subscriptions};

    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    fn observed_record(keys: &Keys, content: &str, relay: &RelayUrl) -> EventRecord {
        let event: Event = EventBuilder::new(Kind::TextNote, content)
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(
            Arc::new(event),
            BTreeMap::from([(relay.clone(), Some(Timestamp::from_secs(1)))]),
        )
    }

    fn relay_scope(relay: RelayUrl) -> ResolvedScope {
        ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                ..Default::default()
            },
            ..Default::default()
        })
    }

    fn subscriptions_with_relay() -> (
        Events,
        Subscriptions,
        Relay,
        RelayUrl,
        mpsc::UnboundedReceiver<oneshot::Sender<TransportSession>>,
    ) {
        let events = Events::new(None);
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let (connects, awaiting_connection) = mpsc::unbounded_channel();
        let sink_events = events.clone();
        let relay = Relay::new(
            relay_url.clone(),
            Arc::new(TestTransport { connects }),
            Arc::new(move |record| sink_events.update(record)),
        );
        let owned_relay = relay.clone();
        let subscriptions = Subscriptions::new(
            events.clone(),
            Routing::new(),
            Arc::new(move |_, _| Some(owned_relay.clone())),
        );
        (events, subscriptions, relay, relay_url, awaiting_connection)
    }

    async fn connect(
        awaiting: &mut mpsc::UnboundedReceiver<oneshot::Sender<TransportSession>>,
    ) -> (
        mpsc::UnboundedReceiver<OutboundFrame>,
        mpsc::Sender<Result<InboundFrame, TransportError>>,
    ) {
        let session = tokio::time::timeout(Duration::from_secs(1), awaiting.recv())
            .await
            .unwrap()
            .unwrap();
        let (writes, written) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                    completion: Box::pin(async {}),
                })
                .is_ok()
        );
        (written, incoming)
    }

    async fn next_request(outbound: &mut mpsc::UnboundedReceiver<OutboundFrame>) -> String {
        loop {
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Req {
                    subscription_id, ..
                } => return subscription_id,
                OutboundFrame::Close { .. } => {}
                frame => panic!("expected REQ, got {frame:?}"),
            }
        }
    }

    async fn reach_eose(
        subscription: &super::Subscription,
        incoming: &mpsc::Sender<Result<InboundFrame, TransportError>>,
        subscription_id: String,
    ) {
        let (_, _, mut progress) = subscription.current();
        assert_eq!(progress.len(), 1);
        incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        while !progress[0].0.snapshot().eose {
            tokio::time::timeout(Duration::from_secs(1), progress[0].0.changed())
                .await
                .unwrap()
                .unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn current_blocks_old_eose_from_pairing_with_refiltered_records() {
        let (events, subscriptions, relay, relay_url, mut awaiting) = subscriptions_with_relay();
        let old = Keys::generate();
        let replacement = Keys::generate();
        let old_record = observed_record(&old, "old", &relay_url);
        let replacement_record = observed_record(&replacement, "replacement", &relay_url);
        events.update(old_record.clone());
        events.update(replacement_record.clone());
        let inputs = Value::new(vec![
            Filter::new().kind(Kind::TextNote).author(old.public_key()),
        ]);
        let subscription =
            Arc::new(subscriptions.subscribe(Request::live(inputs.live()), relay_scope(relay_url)));
        let (mut outbound, incoming) = connect(&mut awaiting).await;
        let request = next_request(&mut outbound).await;
        reach_eose(&subscription, &incoming, request).await;

        let (reached, resume) = subscription.pause_next_refresh(RefreshPoint::AfterRefilter);
        inputs
            .set(vec![
                Filter::new()
                    .kind(Kind::TextNote)
                    .author(replacement.public_key()),
            ])
            .unwrap();
        reached.recv_timeout(Duration::from_secs(1)).unwrap();

        let (started, wait_for_started) = std_mpsc::channel();
        let (read, wait_for_read) = std_mpsc::channel();
        let reader = Arc::clone(&subscription);
        std::thread::spawn(move || {
            started.send(()).unwrap();
            let (records, demands, progress) = reader.current();
            read.send((records, demands, progress)).unwrap();
        });
        wait_for_started
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        let premature = wait_for_read.try_recv();
        resume.send(()).unwrap();
        assert!(matches!(premature, Err(std_mpsc::TryRecvError::Empty)));
        let (records, demands, progress) =
            wait_for_read.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(
            records
                .value()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            vec![replacement_record.event().id]
        );
        assert_eq!(
            demands[0].filters.as_ref(),
            &[Filter::new()
                .kind(Kind::TextNote)
                .author(replacement.public_key())]
        );
        assert!(!progress[0].1.value().eose);
        relay.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn current_never_pairs_an_already_eose_shared_request_with_old_records() {
        let (events, subscriptions, relay, relay_url, mut awaiting) = subscriptions_with_relay();
        let old = Keys::generate();
        let replacement = Keys::generate();
        let old_record = observed_record(&old, "old", &relay_url);
        let replacement_record = observed_record(&replacement, "replacement", &relay_url);
        events.update(old_record);
        events.update(replacement_record.clone());

        let replacement_filter = Filter::new()
            .kind(Kind::TextNote)
            .author(replacement.public_key());
        let shared =
            subscriptions.subscribe(replacement_filter.clone(), relay_scope(relay_url.clone()));
        let (mut outbound, incoming) = connect(&mut awaiting).await;
        let request = next_request(&mut outbound).await;
        reach_eose(&shared, &incoming, request).await;

        let old_filter = Filter::new().kind(Kind::TextNote).author(old.public_key());
        let inputs = Value::new(vec![old_filter]);
        let subscription =
            Arc::new(subscriptions.subscribe(Request::live(inputs.live()), relay_scope(relay_url)));
        let request = next_request(&mut outbound).await;
        reach_eose(&subscription, &incoming, request).await;

        let (reached, resume) =
            subscription.pause_next_refresh(RefreshPoint::AfterDemandPublication);
        inputs.set(vec![replacement_filter.clone()]).unwrap();
        reached.recv_timeout(Duration::from_secs(1)).unwrap();

        let (started, wait_for_started) = std_mpsc::channel();
        let (read, wait_for_read) = std_mpsc::channel();
        let reader = Arc::clone(&subscription);
        std::thread::spawn(move || {
            started.send(()).unwrap();
            let (records, demands, progress) = reader.current();
            read.send((records, demands, progress)).unwrap();
        });
        wait_for_started
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        let premature = wait_for_read.try_recv();
        resume.send(()).unwrap();
        assert!(matches!(premature, Err(std_mpsc::TryRecvError::Empty)));
        let (records, demands, progress) =
            wait_for_read.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(
            records
                .value()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            vec![replacement_record.event().id]
        );
        assert_eq!(demands[0].filters.as_ref(), &[replacement_filter]);
        assert!(progress[0].1.value().eose);
        drop(shared);
        relay.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn current_progress_cursor_keeps_a_change_after_its_frozen_level() {
        let (_events, subscriptions, relay, relay_url, mut awaiting) = subscriptions_with_relay();
        let subscription =
            subscriptions.subscribe(Filter::new().kind(Kind::TextNote), relay_scope(relay_url));
        let (mut outbound, incoming) = connect(&mut awaiting).await;
        let request = next_request(&mut outbound).await;
        let (_, _, mut active) = subscription.current();
        while !matches!(active[0].0.snapshot().state, ReqState::Active) {
            tokio::time::timeout(Duration::from_secs(1), active[0].0.changed())
                .await
                .unwrap()
                .unwrap();
        }
        let (_, _, mut progress) = subscription.current();
        assert_eq!(progress.len(), 1);
        let (mut changes, frozen) = progress.pop().unwrap();
        assert!(!frozen.value().eose);

        incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: request,
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changes.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(changes.snapshot().eose);
        relay.shutdown().await;
    }

    #[test]
    fn relay_demand_uses_the_scope_account() {
        let events = Events::new(None);
        let account = Keys::generate().public_key();
        let requested_as = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&requested_as);
        let subscriptions = Subscriptions::new(
            events,
            Routing::new(),
            Arc::new(move |_, account| {
                seen.lock().unwrap().push(account);
                None
            }),
        );
        let relay = nostr::prelude::RelayUrl::parse("wss://relay.example").unwrap();

        let _subscription = subscriptions.subscribe(
            nostr::prelude::Filter::new().kind(Kind::TextNote),
            ResolvedScope::from(Scope {
                account: Update::set(Some(account)),
                sources: Sources {
                    exclusive_relays: Update::set(Some(std::collections::BTreeSet::from([relay]))),
                    ..Default::default()
                },
            }),
        );

        assert_eq!(*requested_as.lock().unwrap(), vec![Some(account)]);
    }

    #[test]
    fn records_keep_the_subscription_open_after_its_handle_drops() {
        let events = Events::new(None);
        let subscriptions =
            Subscriptions::new(events.clone(), Routing::new(), Arc::new(|_, _| None));
        let subscription = subscriptions.subscribe(
            nostr::prelude::Filter::new().kind(Kind::TextNote),
            ResolvedScope::from(Scope {
                sources: Sources {
                    relays: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        let records = subscription.records();
        drop(subscription);

        let event: Event = EventBuilder::new(Kind::TextNote, "retained")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        events.update(EventRecord::new(Arc::new(event.clone()), BTreeMap::new()));

        let snapshot = records.snapshot();
        assert_eq!(
            snapshot.as_ref().as_ref(),
            &[EventRecord::new(Arc::new(event), BTreeMap::new())]
        );
    }

    #[test]
    fn occurrences_keep_the_subscription_open_after_its_handle_drops() {
        let events = Events::new(None);
        let subscriptions =
            Subscriptions::new(events.clone(), Routing::new(), Arc::new(|_, _| None));
        let subscription = subscriptions.subscribe(
            nostr::prelude::Filter::new().kind(Kind::Custom(20_001)),
            ResolvedScope::from(Scope {
                sources: Sources {
                    relays: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        let occurrences = subscription.occurrences();
        drop(subscription);

        let event: Event = EventBuilder::new(Kind::Custom(20_001), "transient")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let record = EventRecord::new(Arc::new(event), BTreeMap::new());
        events.update(record.clone());

        assert_eq!(occurrences.next(), Some(record));
    }

    #[tokio::test]
    async fn live_request_refilters_the_held_observation() {
        let events = Events::new(None);
        let subscriptions =
            Subscriptions::new(events.clone(), Routing::new(), Arc::new(|_, _| None));
        let inputs = Value::new(vec![nostr::prelude::Filter::new().kind(Kind::TextNote)]);
        let subscription = subscriptions.subscribe(
            Request::live(inputs.live()),
            ResolvedScope::from(Scope {
                sources: Sources {
                    relays: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        let records = subscription.records();
        let mut changes = records.changes();

        inputs
            .set(vec![
                nostr::prelude::Filter::new().kind(Kind::Custom(1_234)),
            ])
            .unwrap();
        changes.changed().await.unwrap();
        let event: Event = EventBuilder::new(Kind::Custom(1_234), "changed")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let record = EventRecord::new(Arc::new(event), BTreeMap::new());
        events.update(record.clone());

        assert_eq!(records.snapshot().as_ref().as_ref(), &[record]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn shutdown_waits_for_a_subscription_inside_admission_and_stops_its_live_task() {
        let events = Events::new(None);
        let (entered, admitted) = std_mpsc::channel();
        let (release, blocked) = std_mpsc::channel();
        let blocked = Arc::new(Mutex::new(blocked));
        let subscriptions = Subscriptions::new(
            events,
            Routing::new(),
            Arc::new(move |_, _| {
                entered.send(()).unwrap();
                blocked.lock().unwrap().recv().unwrap();
                None
            }),
        );
        let filters = Value::new(vec![nostr::prelude::Filter::new().kind(Kind::TextNote)]);
        let relay = nostr::prelude::RelayUrl::parse("wss://relay.example").unwrap();
        let subscribing_owner = subscriptions.clone();
        let subscribing = tokio::spawn(async move {
            subscribing_owner.subscribe(
                Request::live(filters.live()),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        exclusive_relays: Update::set(Some(std::collections::BTreeSet::from([
                            relay,
                        ]))),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
        });
        admitted.recv_timeout(Duration::from_secs(1)).unwrap();

        let stopping_owner = subscriptions.clone();
        let mut stopping = tokio::spawn(async move { stopping_owner.shutdown().await });
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut stopping)
                .await
                .is_err()
        );
        release.send(()).unwrap();
        let subscription = subscribing.await.unwrap();
        let mut record_changes = subscription.records().changes();
        let mut demand_changes = subscription.demands().changes();
        stopping.await.unwrap();
        assert!(record_changes.changed().await.is_err());
        assert!(demand_changes.changed().await.is_err());

        let subscription = subscriptions.subscribe(
            nostr::prelude::Filter::new().kind(Kind::TextNote),
            ResolvedScope::default(),
        );
        let demands = subscription.demands();
        let mut changes = demands.changes();
        assert!(demands.snapshot().is_empty());
        assert!(changes.changed().await.is_err());
    }
}
