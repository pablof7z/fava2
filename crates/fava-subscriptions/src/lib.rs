//! One retained Events observation and its relay demand.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_event_model::EventRecord;
use fava_events::{Events, Observation, Occurrences as EventOccurrences};
use fava_live::{Changes, Live, Value};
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
}

#[derive(Clone)]
pub struct Subscriptions {
    events: Events,
    routing: Routing,
    relay_for: Arc<RelayFor>,
    owner: Arc<Owner>,
}

struct Owner {
    admission: Mutex<()>,
    state: Mutex<OwnerState>,
    tasks: TaskTracker,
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
                admission: Mutex::new(()),
                state: Mutex::new(OwnerState {
                    closed: false,
                    subscriptions: Vec::new(),
                }),
                tasks: TaskTracker::new(),
            }),
        }
    }

    pub fn subscribe(&self, request: impl Into<Request>, scope: ResolvedScope) -> Subscription {
        let _admission = self
            .owner
            .admission
            .lock()
            .expect("subscriptions admission lock poisoned");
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
        let _admission = self
            .owner
            .admission
            .lock()
            .expect("subscriptions admission lock poisoned");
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
    observation.refilter(filters.clone(), scope.cache(), scope.admitted_relays());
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
    let mut demands = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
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
    drop(demands);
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
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex, mpsc as std_mpsc};
    use std::time::Duration;

    use fava_event_model::{Event, EventRecord};
    use fava_live::Value;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

    use fava_scope::{Scope, Sources, Update};

    use super::{Events, Request, ResolvedScope, Routing, Subscriptions};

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
        let mut changes = subscription.records().changes();
        stopping.await.unwrap();
        assert!(changes.changed().await.is_err());
    }
}
