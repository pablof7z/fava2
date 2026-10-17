//! Relay demand for an observation's live filters.
#![doc = include_str!("../README.md")]

use fava_live::{Live, Value};
use fava_relay::{Relay, Req, ReqProgress};
use fava_routing::{Route, RouteRequest, Routing};
use fava_scope::ResolvedScope;
use nostr::prelude::{Filter, PublicKey, RelayUrl};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Demand {
    pub relay: RelayUrl,
    pub filters: Arc<[Filter]>,
    pub progress: Live<ReqProgress>,
}
type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync;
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
    routing: Routing,
    relay_for: Arc<RelayFor>,
}

impl Subscriptions {
    pub fn new(routing: Routing, relay_for: Arc<RelayFor>) -> Self {
        Self { routing, relay_for }
    }

    pub fn subscribe(&self, filters: Live<Vec<Filter>>, scope: ResolvedScope) -> Subscription {
        let mut filter_changes = filters.changes();
        let current = (*filters.snapshot()).clone();
        let mut route = (scope.uses_routers() && !current.is_empty())
            .then(|| self.routing.route(RouteRequest::read(current.clone(), [])));
        let demands = Arc::new(Demands {
            held: Mutex::new(BTreeMap::new()),
            live: Value::new(Arc::from([])),
        });
        refresh(&current, &scope, route.as_ref(), &self.relay_for, &demands);
        let mut route_changes = route.as_ref().map(|route| route.live().changes());
        let routing = self.routing.clone();
        let relay_for = Arc::clone(&self.relay_for);
        let retained = Arc::clone(&demands);
        let task = scope.relays().then(|| tokio::spawn(async move {
            loop {
                let inputs_changed = tokio::select! {
                    result = filter_changes.changed() => if result.is_err() { return; } else { true },
                    result = async { match &mut route_changes { Some(changes) => changes.changed().await, None => std::future::pending().await } } => if result.is_err() { return; } else { false },
                };
                let current = (*filters.snapshot()).clone();
                if inputs_changed && scope.uses_routers() {
                    route = (!current.is_empty()).then(|| routing.route(RouteRequest::read(current.clone(), [])));
                    route_changes = route.as_ref().map(|route| route.live().changes());
                }
                refresh(&current, &scope, route.as_ref(), &relay_for, &retained);
            }
        }));
        Subscription {
            owner: Arc::new(Owner { demands, task }),
        }
    }
}

fn refresh(
    filters: &[Filter],
    scope: &ResolvedScope,
    route: Option<&Route>,
    relay_for: &Arc<RelayFor>,
    demand_set: &Demands,
) {
    let mut wanted = BTreeMap::<RelayUrl, Vec<Filter>>::new();
    if scope.relays() && !filters.is_empty() {
        for relay in scope.work_relays() {
            add_filters(&mut wanted, relay.clone(), filters.to_vec());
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
    let mut held = demand_set
        .held
        .lock()
        .expect("subscription demands lock poisoned");
    let mut previous = std::mem::take(&mut *held);
    let mut next = BTreeMap::new();
    let mut displaced = Vec::new();
    for (relay, filters) in wanted {
        if let Some(existing) = previous.remove(&relay) {
            if existing.filters.as_ref() == filters.as_slice() {
                next.insert(relay, existing);
                continue;
            }
            displaced.push(existing);
        }
        let request = relay_for(&relay, scope.account()).request(filters.clone());
        next.insert(
            relay,
            HeldDemand {
                filters: filters.into(),
                request: Arc::new(request),
            },
        );
    }
    // Acquire replacements before releasing displaced REQs.
    *held = next;
    let current = held
        .iter()
        .map(|(relay, held)| Demand {
            relay: relay.clone(),
            filters: Arc::clone(&held.filters),
            progress: held
                .request
                .progress()
                .retain_registration(Arc::clone(&held.request)),
        })
        .collect::<Arc<[_]>>();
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
    demands: Arc<Demands>,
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
/// Retains only routing and relay demand; event results live in Observations.
pub struct Subscription {
    owner: Arc<Owner>,
}
impl Subscription {
    pub fn demands(&self) -> Live<Arc<[Demand]>> {
        self.owner
            .demands
            .live
            .live()
            .retain_registration(Arc::clone(&self.owner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
    use fava_scope::{Scope, Sources, Update};
    use nostr::prelude::Kind;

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
        let owner = Subscriptions::new(
            Routing::new(),
            Arc::new(|_, _| panic!("local read created relay")),
        );
        let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        assert!(
            owner
                .subscribe(filters.live(), scope)
                .demands()
                .snapshot()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn refilter_replaces_and_empty_filters_release_demand() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let owner = Subscriptions::new(
            Routing::new(),
            Arc::new(|url, _| Relay::new(url.clone(), Arc::new(Offline), Arc::new(|_| {}))),
        );
        let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some([relay.clone()].into())),
                ..Default::default()
            },
            ..Default::default()
        });
        let subscription = owner.subscribe(filters.live(), scope);
        let demands = subscription.demands();
        assert_eq!(demands.snapshot()[0].relay, relay);
        let mut changes = demands.changes();
        filters
            .set(vec![Filter::new().kind(Kind::Metadata)])
            .unwrap();
        changes.changed().await.unwrap();
        assert_eq!(
            demands.snapshot()[0].filters.as_ref(),
            &[Filter::new().kind(Kind::Metadata)]
        );
        filters.set(vec![]).unwrap();
        changes.changed().await.unwrap();
        assert!(demands.snapshot().is_empty());
    }
}
