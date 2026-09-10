use std::collections::BTreeSet;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_live::{Live, Value};
use fava_queries::{
    EventSource, InitialResponse, InitialResponseOutcome, Query, QueryResult, RoutedRead,
    SourceFailure, SourceKind, SourceRecord,
};
use fava_relays::{
    BoxFuture, EventAcceptance, EventAcceptor, InboundFrame, OutboundFrame, Relays,
    channel_transport::ChannelTransport,
};
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_router_hints::RelayHints;
use fava_router_outbox::Outbox;
use fava_routing::{
    ContributionMode, ContributionOutcome, DestinationProposal, DestinationReason, Route,
    RouteFailure, RouteRequest, RouteState, Router, Routers, SupportingWork,
};
use fava_subscriptions::Subscriptions;
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag};

fn relay(value: &str) -> RelayUrl {
    RelayUrl::parse(value).expect("valid relay URL")
}

async fn wait_for_route(route: &Route, predicate: impl Fn(&RouteState) -> bool) -> Arc<RouteState> {
    let mut live = route.live();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let state = live.snapshot();
            if predicate(&state) {
                return state;
            }
            live.changed().await.expect("retained route remains open");
        }
    })
    .await
    .expect("route reached expected state")
}

async fn wait_for_demand(
    subscriptions: &Subscriptions<MemoryEventStore>,
    predicate: impl Fn(&[fava_subscriptions::ReadDemand]) -> bool,
) -> Vec<fava_subscriptions::ReadDemand> {
    let mut changes = subscriptions.subscribe_demand_changes();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let demand = subscriptions.read_demand();
            if predicate(&demand) {
                return demand;
            }
            changes.changed().await.expect("subscriptions remain open");
        }
    })
    .await
    .expect("relay demand reached expected state")
}

struct AcceptIntoEvents(Events<MemoryEventStore>);

impl EventAcceptor for AcceptIntoEvents {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
        let events = self.0.clone();
        Box::pin(async move {
            events.accept(event, Some(relay)).map_or_else(
                |error| EventAcceptance::Failed(format!("{error:?}")),
                |_| EventAcceptance::Accepted,
            )
        })
    }
}

#[tokio::test]
async fn builtins_expose_proposals_selection_and_merged_attribution() {
    let shared = relay("wss://shared.example");
    let fallback = relay("wss://fallback.example");
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(
        Routers::new()
            .with(AppRelays::new([shared.clone()]))
            .with(RelayHints::new([]))
            .with(Fallback::new([fallback.clone()])),
    );
    let referenced = Keys::generate();
    let event = EventBuilder::new(Kind::TextNote, "reference")
        .finalize(&referenced)
        .unwrap();
    let query = Query::routed_with_event_references(
        [Filter::new().id(event.id)],
        [Nip19Event::new(event.id).relays([shared.clone()])],
    );
    let subscription = subscriptions.subscribe(query).unwrap();
    let route = subscription.snapshot().sources()[0]
        .route()
        .expect("routed source exposes retained inspection");
    let state = route.snapshot();

    assert_eq!(state.routers().len(), 3);
    assert_eq!(
        state.routers()[0].contribution().mode(),
        ContributionMode::Ordinary
    );
    assert_eq!(
        state.routers()[1].contribution().mode(),
        ContributionMode::Ordinary
    );
    assert_eq!(
        state.routers()[2].contribution().mode(),
        ContributionMode::Fallback
    );
    assert_eq!(
        state.routers()[2].contribution().proposals()[0].relay(),
        &fallback
    );
    assert_eq!(state.destinations().len(), 1);
    assert_eq!(state.destinations()[0].relay(), &shared);
    assert_eq!(
        state.destinations()[0].reasons(),
        BTreeSet::from([DestinationReason::App, DestinationReason::Hint])
    );
    assert_eq!(state.destinations()[0].attributions().len(), 2);
    assert!(
        state
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &fallback)
    );
}

#[tokio::test]
async fn accepted_lists_distinguish_applicable_and_no_applicable_relay() {
    let indexer = relay("wss://indexer.example");
    let ordinary = relay("wss://ordinary.example");
    let fallback = relay("wss://fallback.example");
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    subscriptions.install_routing(
        Routers::new()
            .with(Outbox::new([indexer.clone()]))
            .with(Fallback::new([fallback.clone()])),
    );

    let applicable_author = Keys::generate();
    let applicable = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::TextNote)
            .author(applicable_author.public_key())]))
        .unwrap();
    let applicable_route = applicable.snapshot().sources()[0].route().unwrap();
    assert!(
        applicable_route.snapshot().destinations().is_empty(),
        "pending ordinary discovery blocks fallback"
    );
    let ordinary_url = ordinary.to_string();
    events
        .accept(
            EventBuilder::new(Kind::RelayList, "")
                .tag(Tag::parse(["r", ordinary_url.as_str(), "write"]).unwrap())
                .finalize(&applicable_author)
                .unwrap(),
            Some(indexer.clone()),
        )
        .unwrap();
    let state = wait_for_route(&applicable_route, |state| {
        state
            .destinations()
            .first()
            .map(|destination| destination.relay())
            == Some(&ordinary)
    })
    .await;
    assert_eq!(state.supporting_work(), SupportingWork::Pending);
    assert_eq!(
        state.routers()[0].contribution().outcome(),
        ContributionOutcome::Proposed
    );
    assert_eq!(state.routers()[0].inputs().len(), 1);
    assert!(
        state.routers()[0].inputs()[0]
            .associations()
            .iter()
            .filter_map(|association| association.accepted_record())
            .any(|record| record.occurrences() == &BTreeSet::from([indexer.clone()]))
    );
    assert_eq!(
        state.routers()[1].contribution().proposals()[0].relay(),
        &fallback
    );
    assert_eq!(
        state.destinations()[0]
            .attributions()
            .iter()
            .next()
            .unwrap()
            .router(),
        state.routers()[0].id()
    );

    let empty_author = Keys::generate();
    let empty = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::TextNote)
            .author(empty_author.public_key())]))
        .unwrap();
    let empty_route = empty.snapshot().sources()[0].route().unwrap();
    let ordinary_url = ordinary.to_string();
    events
        .accept(
            EventBuilder::new(Kind::RelayList, "")
                .tag(Tag::parse(["r", ordinary_url.as_str(), "read"]).unwrap())
                .finalize(&empty_author)
                .unwrap(),
            Some(indexer),
        )
        .unwrap();
    let state = wait_for_route(&empty_route, |state| {
        state.routers()[0].contribution().outcome() == ContributionOutcome::NoApplicableRelay
    })
    .await;
    assert_eq!(state.destinations()[0].relay(), &fallback);
}

#[tokio::test]
async fn cached_results_and_per_author_acquisition_are_independent() {
    let indexer = relay("wss://indexer.example");
    let alice_relay = relay("wss://alice.example");
    let bob_relay = relay("wss://bob.example");
    let fallback = relay("wss://fallback.example");
    let alice = Keys::generate();
    let bob = Keys::generate();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    for keys in [&alice, &bob] {
        events
            .accept(
                EventBuilder::new(Kind::Metadata, "{}")
                    .finalize(keys)
                    .unwrap(),
                None,
            )
            .unwrap();
    }
    let alice_relay_url = alice_relay.to_string();
    events
        .accept(
            EventBuilder::new(Kind::RelayList, "")
                .tag(Tag::parse(["r", alice_relay_url.as_str(), "write"]).unwrap())
                .finalize(&alice)
                .unwrap(),
            Some(indexer.clone()),
        )
        .unwrap();
    let bob_relay_url = bob_relay.to_string();
    events
        .accept(
            EventBuilder::new(Kind::RelayList, "")
                .tag(Tag::parse(["r", bob_relay_url.as_str(), "write"]).unwrap())
                .finalize(&bob)
                .unwrap(),
            Some(indexer.clone()),
        )
        .unwrap();

    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(
        Routers::new()
            .with(Outbox::new([indexer]))
            .with(Fallback::new([fallback.clone()])),
    );
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::Metadata)
            .authors([alice.public_key(), bob.public_key()])]))
        .unwrap();

    assert_eq!(subscription.snapshot().accepted().values().len(), 2);
    let routed: Vec<_> = subscriptions
        .read_demand()
        .into_iter()
        .filter(|demand| demand.reasons.contains(&DestinationReason::Outbox))
        .collect();
    assert_eq!(routed.len(), 2);
    let assignments: BTreeSet<_> = routed
        .iter()
        .map(|demand| (demand.filter.authors.clone().unwrap(), demand.relay.clone()))
        .collect();
    assert_eq!(
        assignments,
        BTreeSet::from([
            (BTreeSet::from([alice.public_key()]), alice_relay),
            (BTreeSet::from([bob.public_key()]), bob_relay),
        ])
    );
    assert!(
        subscriptions
            .read_demand()
            .iter()
            .all(|demand| demand.relay != fallback)
    );

    drop(subscription);
    assert!(subscriptions.read_demand().is_empty());
}

#[tokio::test]
async fn processed_empty_enables_retained_fallback_then_late_ordinary_adds() {
    let indexer = relay("wss://indexer.example");
    let fallback = relay("wss://fallback.example");
    let ordinary = relay("wss://ordinary.example");
    let bob = Keys::generate();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let (transport, mut fixture) = ChannelTransport::new();
    let relays = Relays::new(transport, Arc::new(AcceptIntoEvents(events.clone())));
    let subscriptions =
        Subscriptions::with_accounts_and_relays(events, fava_accounts::Accounts::new(), relays);
    subscriptions.install_routing(
        Routers::new()
            .with(Outbox::new([indexer.clone()]))
            .with(Fallback::new([fallback.clone()])),
    );
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::Metadata)
            .author(bob.public_key())]))
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    assert!(route.snapshot().destinations().is_empty());
    assert!(
        subscriptions
            .read_demand()
            .iter()
            .all(|demand| demand.relay != fallback)
    );

    let mut connection = fixture.connects.recv().await.unwrap().succeed();
    let request = connection.writes.recv().await.unwrap();
    let subscription_id = match &request.frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => {
            assert_eq!(filters[0].kinds, Some(BTreeSet::from([Kind::RelayList])));
            assert_eq!(filters[0].authors, Some(BTreeSet::from([bob.public_key()])));
            subscription_id.clone()
        }
        other => panic!("expected support REQ, got {other:?}"),
    };
    request.complete();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: subscription_id.clone(),
        }))
        .await
        .unwrap();

    let fallback_demand = wait_for_demand(&subscriptions, |demand| {
        demand.iter().any(|demand| {
            demand.relay == fallback && demand.reasons.contains(&DestinationReason::Fallback)
        })
    })
    .await;
    assert!(fallback_demand.iter().any(|demand| {
        demand.relay == fallback
            && demand.filter.authors == Some(BTreeSet::from([bob.public_key()]))
    }));

    let ordinary_url = ordinary.to_string();
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id,
            event: EventBuilder::new(Kind::RelayList, "")
                .tag(Tag::parse(["r", ordinary_url.as_str(), "write"]).unwrap())
                .finalize(&bob)
                .unwrap(),
        }))
        .await
        .unwrap();

    let accumulated = wait_for_demand(&subscriptions, |demand| {
        let routed: BTreeSet<_> = demand
            .iter()
            .filter(|demand| {
                demand.reasons.contains(&DestinationReason::Fallback)
                    || demand.reasons.contains(&DestinationReason::Outbox)
            })
            .map(|demand| demand.relay.clone())
            .collect();
        routed == BTreeSet::from([fallback.clone(), ordinary.clone()])
    })
    .await;
    assert_eq!(
        accumulated
            .iter()
            .filter(|demand| {
                demand.reasons.contains(&DestinationReason::Fallback)
                    || demand.reasons.contains(&DestinationReason::Outbox)
            })
            .count(),
        2
    );
    let current = wait_for_route(&route, |state| {
        state
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &ordinary)
    })
    .await;
    assert!(
        current
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &fallback)
    );

    drop(current);
    drop(route);
    drop(subscription);
    assert!(subscriptions.read_demand().is_empty());
}

#[test]
fn processed_no_list_is_not_an_absence_claim() {
    let indexer = relay("wss://indexer.example");
    let author = Keys::generate().public_key();
    let router = Outbox::new([indexer.clone()]);
    let request = RouteRequest::read(
        [Filter::new().kind(Kind::TextNote).author(author)],
        &RoutedRead::default(),
    );
    let query = router.reads(&request).remove(0);
    let result = QueryResult::new(
        Vec::new(),
        vec![SourceRecord::new(
            query.id(),
            7,
            SourceKind::Relay { relay: indexer },
            InitialResponse::Processed {
                provider: 11,
                filters: Arc::from([Filter::new().kind(Kind::RelayList).author(author)]),
                attempt: 3,
                accepted_events: 0,
                invalid_events: 0,
                outcome: InitialResponseOutcome::Succeeded,
            },
            None,
            None,
            false,
        )],
    );
    let contribution = router.choose(&request, &[result]);
    assert_eq!(
        contribution.outcome(),
        ContributionOutcome::NotSeenInResponses
    );
    assert!(contribution.proposals().is_empty());
}

struct RecursiveSupport;

impl Router for RecursiveSupport {
    type Input = Event;

    fn reads(&self, request: &RouteRequest) -> Vec<Query<Event>> {
        vec![Query::events(
            request.as_read().unwrap().filters().iter().cloned(),
        )]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        _: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        fava_routing::RouteContribution::ordinary([])
    }
}

#[tokio::test]
async fn recursive_support_is_rejected_before_opening_work() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(Routers::new().with(RecursiveSupport));
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new().kind(Kind::TextNote)]))
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    assert!(matches!(
        route.snapshot().failure(),
        Some(RouteFailure::RoutedSupport { .. })
    ));
    assert_eq!(subscriptions.active_nodes(), 1);
}

struct DynamicSupport {
    query: Query<Event>,
}

impl Router for DynamicSupport {
    type Input = Event;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<Event>> {
        vec![self.query.clone()]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        _: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            relay("wss://ordinary.example"),
            DestinationReason::App,
        )])
    }
}

fn dynamic_support(routed: Live<bool>) -> Query<Event> {
    Query::live(routed).query_map(|routed| {
        if *routed {
            Query::events([Filter::new().kind(Kind::Metadata)])
        } else {
            Query::from([Filter::new().kind(Kind::Metadata)], [])
        }
    })
}

#[tokio::test]
async fn query_map_routed_support_is_rejected_before_demand_acquisition() {
    let routed = Value::new(true);
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(Routers::new().with(DynamicSupport {
        query: dynamic_support(routed.live()),
    }));

    let route = subscriptions.route(RouteRequest::read([], &RoutedRead::default()));
    assert!(matches!(
        route.snapshot().failure(),
        Some(RouteFailure::RoutedSupport { .. })
    ));
    assert!(subscriptions.read_demand().is_empty());
    assert_eq!(subscriptions.active_nodes(), 1);
}

#[tokio::test]
async fn later_live_query_map_routed_support_is_rejected_before_demand_acquisition() {
    let routed = Value::new(false);
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(Routers::new().with(DynamicSupport {
        query: dynamic_support(routed.live()),
    }));
    let route = subscriptions.route(RouteRequest::read([], &RoutedRead::default()));
    assert!(route.snapshot().failure().is_none());

    routed.set(true).unwrap();
    let failed = wait_for_route(&route, |state| {
        matches!(state.failure(), Some(RouteFailure::RoutedSupport { .. }))
    })
    .await;
    assert!(matches!(
        failed.failure(),
        Some(RouteFailure::RoutedSupport { .. })
    ));
    assert!(subscriptions.read_demand().is_empty());
    assert_eq!(subscriptions.active_nodes(), 1);
}

struct SharedSupport {
    query: Query<String>,
}

impl Router for SharedSupport {
    type Input = String;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<String>> {
        vec![self.query.clone()]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<String>],
    ) -> fava_routing::RouteContribution {
        assert_eq!(results[0].values()[0].value(), "shared");
        fava_routing::RouteContribution::ordinary([])
    }
}

#[tokio::test]
async fn app_subscription_and_router_support_share_one_query_execution() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let evaluations = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&evaluations);
    let support = Query::fixed("shared".to_string()).filter_map(move |value| {
        observed.fetch_add(1, Ordering::SeqCst);
        Some(value.clone())
    });
    let app = subscriptions.subscribe(support.clone()).unwrap();
    subscriptions.install_routing(Routers::new().with(SharedSupport {
        query: support.clone(),
    }));
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new().kind(Kind::TextNote)]))
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    let state = route.snapshot();
    assert_eq!(state.routers()[0].inputs()[0].query(), support.id());
    assert_eq!(app.query().id(), support.id());
    assert_eq!(evaluations.load(Ordering::SeqCst), 1);
    assert_eq!(
        subscriptions.active_nodes(),
        2,
        "one primary node plus the app/router shared support executor"
    );
}

#[test]
fn app_attachment_to_existing_router_support_reuses_its_published_evaluation() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _entered = runtime.enter();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let evaluations = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&evaluations);
    let support = Query::fixed("shared".to_string()).filter_map(move |value| {
        observed.fetch_add(1, Ordering::SeqCst);
        Some(value.clone())
    });
    subscriptions.install_routing(Routers::new().with(SharedSupport {
        query: support.clone(),
    }));
    let route = subscriptions.route(RouteRequest::read([], &Default::default()));
    assert_eq!(evaluations.load(Ordering::SeqCst), 1);

    let app = subscriptions.subscribe(support).unwrap();

    assert_eq!(app.snapshot().accepted().values()[0].value(), "shared");
    assert_eq!(evaluations.load(Ordering::SeqCst), 1);
    drop(app);
    assert_eq!(evaluations.load(Ordering::SeqCst), 1);
    drop(route);
}

struct FailedDiscovery;

impl Router for FailedDiscovery {
    type Input = Event;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<Event>> {
        vec![Query::from(
            [Filter::new().kind(Kind::RelayList).search("unsupported")],
            [relay("wss://failed.example")],
        )]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        _: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        fava_routing::RouteContribution::unresolved(ContributionMode::Ordinary)
    }
}

#[tokio::test]
async fn failed_discovery_facts_block_unspecified_fallback_policy() {
    let fallback = relay("wss://fallback.example");
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(
        Routers::new()
            .with(FailedDiscovery)
            .with(Fallback::new([fallback.clone()])),
    );
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new().kind(Kind::TextNote)]))
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    let state = route.snapshot();
    assert!(state.destinations().is_empty());
    assert_eq!(
        state.routers()[0].contribution().outcome(),
        ContributionOutcome::Unresolved
    );
    assert!(
        state.routers()[0].inputs()[0]
            .sources()
            .iter()
            .any(|source| matches!(
                source.failure(),
                Some(SourceFailure::UnsupportedNativeConstraint { field: "search" })
            ))
    );
}

struct LiveTypedRouter {
    first: Live<String>,
    second: Live<String>,
}

struct EventTypedRouter {
    query: Query<Event>,
    destination: RelayUrl,
}

impl Router for EventTypedRouter {
    type Input = Event;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<Event>> {
        vec![self.query.clone()]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].values().len(), 1);
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            self.destination.clone(),
            DestinationReason::Hint,
        )])
    }
}

impl Router for LiveTypedRouter {
    type Input = String;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<String>> {
        vec![
            Query::live(self.first.clone()),
            Query::live(self.second.clone()),
        ]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<String>],
    ) -> fava_routing::RouteContribution {
        assert_eq!(results.len(), 2);
        fava_routing::RouteContribution::ordinary(results.iter().map(|result| {
            DestinationProposal::new(relay(result.values()[0].value()), DestinationReason::App)
        }))
    }
}

#[tokio::test]
async fn mixed_typed_support_retains_ordered_facts_and_shutdown_closes_views() {
    let first = Value::new("wss://first.example".to_string());
    let second = Value::new("wss://second.example".to_string());
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let author = Keys::generate();
    let metadata = EventBuilder::new(Kind::Metadata, "profile")
        .finalize(&author)
        .unwrap();
    events.accept(metadata.clone(), None).unwrap();
    let event_query = Query::from([Filter::new().id(metadata.id)], []);
    let event_destination = relay("wss://event.example");
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(
        Routers::new()
            .with(LiveTypedRouter {
                first: first.live(),
                second: second.live(),
            })
            .with(EventTypedRouter {
                query: event_query.clone(),
                destination: event_destination.clone(),
            })
            .with(Fallback::new([relay("wss://fallback.example")])),
    );
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new().kind(Kind::TextNote)]))
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    let initial = route.snapshot();
    assert_eq!(initial.routers()[0].inputs().len(), 2);
    assert_eq!(initial.routers()[0].inputs()[0].sources()[0].revision(), 0);
    assert_eq!(initial.routers()[0].inputs()[1].sources()[0].revision(), 0);
    assert_eq!(initial.routers()[1].inputs()[0].query(), event_query.id());
    assert!(matches!(
        initial.routers()[1].inputs()[0].sources()[0].kind(),
        SourceKind::Store
    ));
    assert!(matches!(
        initial.routers()[1].inputs()[0].associations()[0],
        fava_queries::ValueAssociation::Accepted { ref record, .. }
            if record.event().id == metadata.id
    ));
    assert!(
        initial
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &event_destination)
    );
    let mut one = route.live();
    let mut two = route.live();

    first.set("wss://changed.example".to_string()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), one.changed())
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), two.changed())
        .await
        .unwrap()
        .unwrap();
    let changed = route.snapshot();
    assert!(changed.revision() > initial.revision());
    assert_eq!(changed.routers()[0].inputs()[0].sources()[0].revision(), 1);
    assert_eq!(changed.routers()[0].inputs()[1].sources()[0].revision(), 0);
    assert!(
        changed
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &relay("wss://changed.example"))
    );

    drop(subscriptions);
    tokio::time::timeout(Duration::from_secs(1), one.changed())
        .await
        .unwrap()
        .expect_err("owner shutdown closes retained route observation");
    assert!(two.is_closed());
    assert_eq!(route.snapshot().id(), initial.id());
}

struct RequestRouter {
    first_author: PublicKey,
    first_relay: RelayUrl,
    second_relay: RelayUrl,
}

impl Router for RequestRouter {
    type Input = Event;

    fn choose(
        &self,
        request: &RouteRequest,
        _: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        let first = request.as_read().is_some_and(|read| {
            read.filters().iter().any(|filter| {
                filter
                    .authors
                    .as_ref()
                    .is_some_and(|authors| authors.contains(&self.first_author))
            })
        });
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            if first {
                self.first_relay.clone()
            } else {
                self.second_relay.clone()
            },
            DestinationReason::App,
        )])
    }
}

struct ChangingOrdinary {
    destinations: Query<Vec<String>>,
}

impl Router for ChangingOrdinary {
    type Input = Vec<String>;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<Vec<String>>> {
        vec![self.destinations.clone()]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<Vec<String>>],
    ) -> fava_routing::RouteContribution {
        let destinations = results[0].values()[0].value();
        if destinations.is_empty() {
            fava_routing::RouteContribution::no_applicable_relay(ContributionMode::Ordinary)
        } else {
            fava_routing::RouteContribution::ordinary(destinations.iter().map(|destination| {
                DestinationProposal::new(relay(destination), DestinationReason::App)
            }))
        }
    }
}

#[tokio::test]
async fn acquired_route_budget_is_independent_by_mode_and_stable_across_preference_churn() {
    let fallbacks = [
        relay("wss://fallback-1.example"),
        relay("wss://fallback-2.example"),
        relay("wss://fallback-3.example"),
    ];
    let first_ordinary = [
        relay("wss://ordinary-1.example"),
        relay("wss://ordinary-2.example"),
    ];
    let later_ordinary = [
        relay("wss://ordinary-3.example"),
        relay("wss://ordinary-4.example"),
    ];
    let destinations = Value::new(Vec::<String>::new());
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(
        Routers::new()
            .with(ChangingOrdinary {
                destinations: Query::live(destinations.live()),
            })
            .with(Fallback::new(fallbacks.iter().cloned())),
    );
    let subscription = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::TextNote)
            .author(Keys::generate().public_key())]))
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();

    let initial: BTreeSet<_> = subscriptions
        .read_demand()
        .into_iter()
        .filter(|demand| demand.reasons.contains(&DestinationReason::Fallback))
        .map(|demand| demand.relay)
        .collect();
    assert_eq!(initial, fallbacks[..2].iter().cloned().collect());

    destinations
        .set(first_ordinary.iter().map(ToString::to_string).collect())
        .unwrap();
    let acquired = wait_for_demand(&subscriptions, |demand| demand.len() == 4).await;
    let acquired_relays: BTreeSet<_> = acquired.iter().map(|demand| demand.relay.clone()).collect();
    assert_eq!(
        acquired_relays,
        fallbacks[..2]
            .iter()
            .chain(&first_ordinary)
            .cloned()
            .collect()
    );

    destinations
        .set(later_ordinary.iter().map(ToString::to_string).collect())
        .unwrap();
    let current = wait_for_route(&route, |state| {
        state
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &later_ordinary[0])
    })
    .await;
    assert_eq!(current.destinations().len(), 2);
    let still_acquired: BTreeSet<_> = subscriptions
        .read_demand()
        .into_iter()
        .map(|demand| demand.relay)
        .collect();
    assert_eq!(still_acquired, acquired_relays);
    assert!(
        later_ordinary
            .iter()
            .all(|relay| !still_acquired.contains(relay))
    );

    drop(current);
    drop(route);
    drop(subscription);
    assert!(subscriptions.read_demand().is_empty());
}

#[tokio::test]
async fn routed_request_replacement_keeps_identity_and_newest_generation() {
    let first_author = Keys::generate().public_key();
    let second_author = Keys::generate().public_key();
    let first_relay = relay("wss://first.example");
    let second_relay = relay("wss://second.example");
    let selected_author = Value::new(first_author);
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(Routers::new().with(RequestRouter {
        first_author,
        first_relay: first_relay.clone(),
        second_relay: second_relay.clone(),
    }));
    let subscription = subscriptions
        .subscribe(
            Query::events([Filter::new().kind(Kind::TextNote)])
                .authors([Query::live(selected_author.live())]),
        )
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    let initial = route.snapshot();
    assert_eq!(initial.destinations()[0].relay(), &first_relay);
    assert_eq!(subscriptions.read_demand()[0].relay, first_relay);
    let mut changes = route.live();
    let mut subscription_changes = subscription.live();
    let subscription_revision = subscription_changes.snapshot().revision();

    selected_author.set(second_author).unwrap();
    let replaced = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            changes.changed().await.unwrap();
            let current = changes.snapshot();
            if current.destinations()[0].relay() == &second_relay {
                break current;
            }
        }
    })
    .await
    .expect("new routed request generation became current");
    assert_eq!(replaced.id(), initial.id());
    assert!(replaced.revision() > initial.revision());
    assert!(
        replaced
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &first_relay)
    );
    tokio::time::timeout(Duration::from_secs(1), async {
        while subscription_changes.snapshot().revision() == subscription_revision {
            subscription_changes.changed().await.unwrap();
        }
    })
    .await
    .expect("replacement demand was admitted into the app subscription");
    let demand = subscriptions.read_demand();
    assert_eq!(demand.len(), 1);
    assert_eq!(demand[0].relay, second_relay);
    assert_eq!(
        demand[0].filter.authors,
        Some(BTreeSet::from([second_author]))
    );

    drop(replaced);
    drop(route);
    drop(changes);
    drop(subscription_changes);
    drop(subscription);
    assert!(subscriptions.read_demand().is_empty());
}

#[test]
fn supporting_source_introspection_preserves_explicit_and_local_only_sources() {
    let explicit = Query::from(
        [Filter::new().kind(Kind::Metadata)],
        [relay("wss://explicit.example")],
    );
    let local_only = Query::from([Filter::new().kind(Kind::ContactList)], []);
    assert!(matches!(
        explicit.declared_event_sources()[0],
        EventSource::From(_)
    ));
    assert!(matches!(
        local_only.declared_event_sources()[0],
        EventSource::From(_)
    ));
}

fn wait_until_released(release: &Arc<(Mutex<bool>, Condvar)>) {
    let (released, signal) = &**release;
    let mut released = released.lock().unwrap();
    while !*released {
        released = signal.wait(released).unwrap();
    }
}

fn release(release: &Arc<(Mutex<bool>, Condvar)>) {
    let (released, signal) = &**release;
    *released.lock().unwrap() = true;
    signal.notify_all();
}

struct BlockingInputRouter {
    query: Query<String>,
    entered: Mutex<Option<mpsc::SyncSender<()>>>,
    release: Arc<(Mutex<bool>, Condvar)>,
    exited: Mutex<Option<mpsc::SyncSender<()>>>,
}

impl Router for BlockingInputRouter {
    type Input = String;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<String>> {
        vec![self.query.clone()]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<String>],
    ) -> fava_routing::RouteContribution {
        let destination = results[0].values()[0].value();
        if destination == "wss://stale.example" {
            if let Some(entered) = self.entered.lock().unwrap().take() {
                entered.send(()).unwrap();
            }
            wait_until_released(&self.release);
            if let Some(exited) = self.exited.lock().unwrap().take() {
                exited.send(()).unwrap();
            }
        }
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            relay(destination),
            DestinationReason::App,
        )])
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn in_flight_route_input_is_rejected_when_its_captured_level_advances() {
    let input = Value::new("wss://initial.example".to_string());
    let query = Query::live(input.live());
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let release_choose = Arc::new((Mutex::new(false), Condvar::new()));
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let app = subscriptions.subscribe(query.clone()).unwrap();
    let mut app_live = app.live();
    subscriptions.install_routing(Routers::new().with(BlockingInputRouter {
        query,
        entered: Mutex::new(Some(entered_sender)),
        release: Arc::clone(&release_choose),
        exited: Mutex::new(None),
    }));
    let route = subscriptions.route(RouteRequest::read([], &RoutedRead::default()));
    let mut route_live = route.live();

    input.set("wss://stale.example".to_string()).unwrap();
    tokio::task::spawn_blocking(move || entered_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("stale calculation entered choose");
    input.set("wss://fresh.example".to_string()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            app_live.changed().await.unwrap();
            if app_live.snapshot().accepted().values()[0].value() == "wss://fresh.example" {
                break;
            }
        }
    })
    .await
    .expect("shared query published the fresh input before choose resumed");
    release(&release_choose);

    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            route_live.changed().await.unwrap();
            let state = route_live.snapshot();
            assert!(
                state
                    .destinations()
                    .iter()
                    .all(|destination| destination.relay() != &relay("wss://stale.example"))
            );
            if state
                .destinations()
                .iter()
                .any(|destination| destination.relay() == &relay("wss://fresh.example"))
            {
                break;
            }
        }
    })
    .await
    .expect("fresh support level became the next published route");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn owner_close_during_route_calculation_cannot_reacquire_the_closed_route() {
    let input = Value::new("wss://initial.example".to_string());
    let query = Query::live(input.live());
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let (exited_sender, exited_receiver) = mpsc::sync_channel(1);
    let release_choose = Arc::new((Mutex::new(false), Condvar::new()));
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let closed_access = subscriptions.execution_clone();
    subscriptions.install_routing(Routers::new().with(BlockingInputRouter {
        query,
        entered: Mutex::new(Some(entered_sender)),
        release: Arc::clone(&release_choose),
        exited: Mutex::new(Some(exited_sender)),
    }));
    let route = subscriptions.route(RouteRequest::read(
        [Filter::new().kind(Kind::TextNote)],
        &RoutedRead::default(),
    ));
    let before = route.snapshot();

    input.set("wss://stale.example".to_string()).unwrap();
    tokio::task::spawn_blocking(move || entered_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("route calculation entered choose");
    drop(subscriptions);
    assert!(route.live().is_closed());
    release(&release_choose);
    tokio::task::spawn_blocking(move || exited_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("closed route calculation returned");

    assert_eq!(route.snapshot().revision(), before.revision());
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("wss://stale.example"))
    );
    assert!(closed_access.read_demand().is_empty());
}

struct BlockingRequestRouter {
    query: Query<String>,
    first_author: PublicKey,
    entered: Mutex<Option<mpsc::SyncSender<()>>>,
    replacement_declared: Mutex<Option<mpsc::SyncSender<()>>>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl BlockingRequestRouter {
    fn is_first(&self, request: &RouteRequest) -> bool {
        request.as_read().is_some_and(|read| {
            read.filters().iter().any(|filter| {
                filter
                    .authors
                    .as_ref()
                    .is_some_and(|authors| authors.contains(&self.first_author))
            })
        })
    }
}

impl Router for BlockingRequestRouter {
    type Input = String;

    fn reads(&self, request: &RouteRequest) -> Vec<Query<String>> {
        if !self.is_first(request)
            && let Some(declared) = self.replacement_declared.lock().unwrap().take()
        {
            declared.send(()).unwrap();
        }
        vec![self.query.clone()]
    }

    fn choose(
        &self,
        request: &RouteRequest,
        results: &[QueryResult<String>],
    ) -> fava_routing::RouteContribution {
        if self.is_first(request) && results[0].values()[0].value() == "block" {
            if let Some(entered) = self.entered.lock().unwrap().take() {
                entered.send(()).unwrap();
            }
            wait_until_released(&self.release);
        }
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            if self.is_first(request) {
                relay("wss://first.example")
            } else {
                relay("wss://second.example")
            },
            DestinationReason::App,
        )])
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn in_flight_old_request_is_rejected_after_replacement_declaration() {
    let first_author = Keys::generate().public_key();
    let second_author = Keys::generate().public_key();
    let selected_author = Value::new(first_author);
    let trigger = Value::new("ready".to_string());
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let (declared_sender, declared_receiver) = mpsc::sync_channel(1);
    let release_choose = Arc::new((Mutex::new(false), Condvar::new()));
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(Routers::new().with(BlockingRequestRouter {
        query: Query::live(trigger.live()),
        first_author,
        entered: Mutex::new(Some(entered_sender)),
        replacement_declared: Mutex::new(Some(declared_sender)),
        release: Arc::clone(&release_choose),
    }));
    let subscription = subscriptions
        .subscribe(
            Query::events([Filter::new().kind(Kind::TextNote)])
                .authors([Query::live(selected_author.live())]),
        )
        .unwrap();
    let route = subscription.snapshot().sources()[0].route().unwrap();
    let mut route_live = route.live();
    let mut subscription_live = subscription.live();
    let subscription_revision = subscription_live.snapshot().revision();

    trigger.set("block".to_string()).unwrap();
    tokio::task::spawn_blocking(move || entered_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("old request calculation entered choose");
    selected_author.set(second_author).unwrap();
    tokio::task::spawn_blocking(move || declared_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("replacement request was declared after invalidating old work");
    release(&release_choose);

    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            route_live.changed().await.unwrap();
            let state = route_live.snapshot();
            assert!(
                state
                    .destinations()
                    .iter()
                    .all(|destination| destination.relay() != &relay("wss://first.example"))
            );
            if state
                .destinations()
                .iter()
                .any(|destination| destination.relay() == &relay("wss://second.example"))
            {
                break;
            }
        }
    })
    .await
    .expect("replacement request became the next published route");
    tokio::time::timeout(Duration::from_secs(1), async {
        while subscription_live.snapshot().revision() == subscription_revision {
            subscription_live.changed().await.unwrap();
        }
    })
    .await
    .expect("replacement request demand was admitted");
    let demand = subscriptions.read_demand();
    assert_eq!(demand.len(), 1);
    assert_eq!(demand[0].relay, relay("wss://second.example"));
    assert_eq!(
        demand[0].filter.authors,
        Some(BTreeSet::from([second_author]))
    );
    assert!(
        demand
            .iter()
            .all(|demand| demand.relay != relay("wss://first.example"))
    );
}

struct ReentrantDropRouter {
    subscriptions: Subscriptions<MemoryEventStore>,
    dropped: mpsc::SyncSender<()>,
}

impl Drop for ReentrantDropRouter {
    fn drop(&mut self) {
        self.subscriptions.install_routing(Routers::new());
        self.dropped.send(()).unwrap();
    }
}

impl Router for ReentrantDropRouter {
    type Input = Event;

    fn choose(
        &self,
        _: &RouteRequest,
        _: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        fava_routing::RouteContribution::unresolved(ContributionMode::Ordinary)
    }
}

#[test]
fn replaced_router_destructor_can_reenter_public_install_routing() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let (dropped_sender, dropped_receiver) = mpsc::sync_channel(1);
    subscriptions.install_routing(Routers::new().with(ReentrantDropRouter {
        subscriptions: subscriptions.execution_clone(),
        dropped: dropped_sender,
    }));
    let worker = subscriptions.clone();
    let thread = thread::spawn(move || worker.install_routing(Routers::new()));
    dropped_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("reentrant router destructor completed");
    thread.join().unwrap();
}

#[test]
fn shutdown_router_destructor_can_reenter_public_install_routing() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let (dropped_sender, dropped_receiver) = mpsc::sync_channel(1);
    subscriptions.install_routing(Routers::new().with(ReentrantDropRouter {
        subscriptions: subscriptions.execution_clone(),
        dropped: dropped_sender,
    }));
    let thread = thread::spawn(move || drop(subscriptions));
    dropped_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("shutdown dropped routing outside its mutex");
    thread.join().unwrap();
}

struct WakerRouter {
    query: Query<String>,
}

impl Router for WakerRouter {
    type Input = String;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<String>> {
        vec![self.query.clone()]
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<String>],
    ) -> fava_routing::RouteContribution {
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            relay(results[0].values()[0].value()),
            DestinationReason::App,
        )])
    }
}

struct ReentrantRouteWake {
    route: Route,
    completed: mpsc::SyncSender<()>,
    ran: AtomicBool,
}

impl ReentrantRouteWake {
    fn reenter(&self) {
        if self.ran.swap(true, Ordering::SeqCst) {
            return;
        }
        let snapshot = self.route.snapshot();
        assert!(snapshot.revision().get() > 0);
        assert_eq!(self.route.live().snapshot().id(), snapshot.id());
        self.completed.send(()).unwrap();
    }
}

impl std::task::Wake for ReentrantRouteWake {
    fn wake(self: Arc<Self>) {
        self.reenter();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.reenter();
    }
}

#[tokio::test]
async fn public_route_waker_can_reenter_snapshot_during_publication() {
    let input = Value::new("wss://initial.example".to_string());
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    subscriptions.install_routing(Routers::new().with(WakerRouter {
        query: Query::live(input.live()),
    }));
    let route = subscriptions.route(RouteRequest::read([], &RoutedRead::default()));
    let mut live = route.live();
    let (completed_sender, completed_receiver) = mpsc::sync_channel(1);
    let waker = Waker::from(Arc::new(ReentrantRouteWake {
        route: route.clone(),
        completed: completed_sender,
        ran: AtomicBool::new(false),
    }));
    let mut context = Context::from_waker(&waker);
    let mut changed = Box::pin(live.changed());
    assert_eq!(changed.as_mut().poll(&mut context), Poll::Pending);

    input.set("wss://updated.example".to_string()).unwrap();
    tokio::task::spawn_blocking(move || completed_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("custom route waker reentered public observation");
    assert_eq!(changed.as_mut().poll(&mut context), Poll::Ready(Ok(())));
}

struct BlockingCreationRouter {
    entered: mpsc::SyncSender<()>,
    release: Arc<(Mutex<bool>, Condvar)>,
    dropped: mpsc::SyncSender<()>,
}

impl Drop for BlockingCreationRouter {
    fn drop(&mut self) {
        self.dropped.send(()).unwrap();
    }
}

impl Router for BlockingCreationRouter {
    type Input = Event;

    fn choose(
        &self,
        _: &RouteRequest,
        _: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        self.entered.send(()).unwrap();
        wait_until_released(&self.release);
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            relay("wss://late.example"),
            DestinationReason::App,
        )])
    }
}

#[test]
fn route_created_during_final_owner_shutdown_closes_and_releases_its_work() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let access = subscriptions.execution_clone();
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let (dropped_sender, dropped_receiver) = mpsc::sync_channel(1);
    let release_choose = Arc::new((Mutex::new(false), Condvar::new()));
    subscriptions.install_routing(Routers::new().with(BlockingCreationRouter {
        entered: entered_sender,
        release: Arc::clone(&release_choose),
        dropped: dropped_sender,
    }));
    let (route_sender, route_receiver) = mpsc::sync_channel(1);
    let creator = thread::spawn(move || {
        let route = access.route(RouteRequest::read([], &RoutedRead::default()));
        route_sender.send(route).unwrap();
    });

    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("route creation entered router calculation");
    drop(subscriptions);
    release(&release_choose);
    let route = route_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("late route creation returned");
    creator.join().unwrap();

    assert!(route.live().is_closed());
    dropped_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("late route released its router work");
}

struct RejectingReplacementRouter {
    first_author: PublicKey,
    valid: Query<Event>,
}

impl Router for RejectingReplacementRouter {
    type Input = Event;

    fn reads(&self, request: &RouteRequest) -> Vec<Query<Event>> {
        if request.as_read().unwrap().filters().iter().any(|filter| {
            filter
                .authors
                .as_ref()
                .is_some_and(|authors| authors.contains(&self.first_author))
        }) {
            vec![self.valid.clone()]
        } else {
            // A routed supporting query is rejected before any supporting work
            // can be installed. The previously retained route must survive.
            vec![Query::events([Filter::new().kind(Kind::Metadata)])]
        }
    }

    fn choose(
        &self,
        _: &RouteRequest,
        results: &[QueryResult<Event>],
    ) -> fava_routing::RouteContribution {
        fava_routing::RouteContribution::ordinary([DestinationProposal::new(
            relay(&results[0].values()[0].value().content),
            DestinationReason::App,
        )])
    }
}

#[tokio::test]
async fn rejected_replacement_leaves_the_previously_retained_route_operational() {
    let keys = Keys::generate();
    let first_author = keys.public_key();
    let selected_author = Value::new(first_author);
    let destination = Value::new(
        EventBuilder::new(Kind::TextNote, "wss://before.example")
            .finalize(&keys)
            .unwrap(),
    );
    let subscriptions = Subscriptions::new(Events::new(MemoryEventStore::new()).unwrap());
    subscriptions.install_routing(Routers::new().with(RejectingReplacementRouter {
        first_author,
        valid: Query::live(destination.live()),
    }));
    let subscription = subscriptions
        .subscribe(
            Query::events([Filter::new().kind(Kind::TextNote)])
                .authors([Query::live(selected_author.live())]),
        )
        .unwrap();
    let retained = subscription.snapshot().sources()[0].route().unwrap();
    let original_id = retained.snapshot().id();
    let mut observed = subscription.live();
    selected_author.set(Keys::generate().public_key()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let snapshot = observed.snapshot();
            if snapshot.sources().iter().any(|source| {
                source.route().is_some_and(|route| {
                    matches!(
                        route.snapshot().failure(),
                        Some(RouteFailure::RoutedSupport { .. })
                    )
                })
            }) {
                break;
            }
            observed.changed().await.unwrap();
        }
    })
    .await
    .expect("replacement was explicitly rejected");
    destination
        .set(
            EventBuilder::new(Kind::TextNote, "wss://after.example")
                .finalize(&keys)
                .unwrap(),
        )
        .unwrap();
    let updated = wait_for_route(&retained, |state| {
        state
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &relay("wss://after.example"))
    })
    .await;
    assert_eq!(updated.id(), original_id);
    subscriptions.shutdown().await;
}
