use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_live::{Live, Value};
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, RoutedRead};
use fava_relays::{
    InboundFrame, OutboundFrame, Relays,
    channel_transport::{ChannelConnection, ChannelTransport},
};
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_router_hints::RelayHints;
use fava_router_outbox::Outbox;
use fava_routing::{Route, RouteRequest, RouteState, Routers, Routing};
use fava_subscriptions::{ReadDemand, Subscriptions, SupportError, SupportingSubscription};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag};

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn setup(
    events: Events<MemoryEventStore>,
) -> (
    Routing,
    Subscriptions<MemoryEventStore>,
    Relays,
    fava_relays::channel_transport::Control,
) {
    let (transport, control) = ChannelTransport::new();
    let relays = Relays::with_events(transport, events.clone());
    let routing = Routing::new();
    let subscriptions =
        Subscriptions::with_relays_and_routing(events, relays.clone(), routing.clone());
    (routing, subscriptions, relays, control)
}
async fn wait_route(route: &Route, predicate: impl Fn(&RouteState) -> bool) -> Arc<RouteState> {
    let mut live = route.live();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let state = live.snapshot();
            if predicate(&state) {
                return state;
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .expect("route selected expected destinations")
}
async fn wait_demand(
    subscriptions: &Subscriptions<MemoryEventStore>,
    predicate: impl Fn(&[ReadDemand]) -> bool,
) -> Vec<ReadDemand> {
    let mut changes = subscriptions.subscribe_demand_changes();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let demand = subscriptions.read_demand();
            if predicate(&demand) {
                return demand;
            }
            changes.changed().await.unwrap();
        }
    })
    .await
    .expect("expected retained demand")
}
async fn req(connection: &mut ChannelConnection) -> (String, Vec<Filter>) {
    let write = tokio::time::timeout(Duration::from_secs(2), connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    let frame = write.frame.clone();
    write.complete();
    match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => (subscription_id, filters),
        other => panic!("expected REQ, got {other:?}"),
    }
}
fn relay_list(keys: &Keys, destination: &RelayUrl, direction: &str) -> Event {
    EventBuilder::new(Kind::RelayList, "")
        .tag(Tag::parse(["r", destination.as_str(), direction]).unwrap())
        .finalize(keys)
        .unwrap()
}

#[tokio::test]
async fn cached_results_and_exact_per_author_routes_precede_connectivity() {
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
    events
        .accept(relay_list(&alice, &relay("alice"), "write"), None)
        .unwrap();
    let (routing, subscriptions, relays, mut transport) = setup(events);
    routing
        .install(
            Routers::new()
                .with(Outbox::new(&subscriptions, [relay("indexer")]))
                .fallback(Fallback::new([relay("fallback")])),
        )
        .unwrap();
    let app = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::Metadata)
            .authors([alice.public_key(), bob.public_key()])]))
        .unwrap();
    assert_eq!(
        app.snapshot().accepted().values().len(),
        2,
        "cache delivery does not wait for routing or transport"
    );
    let demands = subscriptions.read_demand();
    let metadata: Vec<_> = demands
        .iter()
        .filter(|demand| demand.filter.kinds == Some(BTreeSet::from([Kind::Metadata])))
        .collect();
    assert_eq!(metadata.len(), 1);
    assert_eq!(metadata[0].relay, relay("alice"));
    assert_eq!(
        metadata[0].filter.authors,
        Some(BTreeSet::from([alice.public_key()]))
    );
    assert!(
        !demands
            .iter()
            .any(|demand| demand.relay == relay("fallback"))
    );
    let first = transport.connects.recv().await.unwrap();
    let second = transport.connects.recv().await.unwrap();
    assert_eq!(
        BTreeSet::from([first.relay.clone(), second.relay.clone()]),
        BTreeSet::from([relay("indexer"), relay("alice")])
    );
    // Deliberately never satisfy either connection: cached results are already public.
    drop(app);
    subscriptions.shutdown().await;
    routing.shutdown().await;
    relays.shutdown().await;
}

#[tokio::test]
async fn processed_empty_enables_fallback_and_post_eose_list_adds_without_withdrawing_it() {
    let bob = Keys::generate();
    let (routing, subscriptions, relays, mut transport) =
        setup(Events::new(MemoryEventStore::new()).unwrap());
    routing
        .install(
            Routers::new()
                .with(Outbox::new(&subscriptions, [relay("indexer")]))
                .fallback(Fallback::new([relay("fallback")])),
        )
        .unwrap();
    let app = subscriptions
        .subscribe(Query::events([Filter::new()
            .kind(Kind::Metadata)
            .author(bob.public_key())]))
        .unwrap();
    let route = app.snapshot().sources()[0].route().unwrap();
    assert!(route.snapshot().destinations().is_empty());
    let connect = transport.connects.recv().await.unwrap();
    assert_eq!(connect.relay, relay("indexer"));
    let mut indexer = connect.succeed();
    let (provider, filters) = req(&mut indexer).await;
    assert_eq!(
        filters,
        vec![Filter::new().kind(Kind::RelayList).author(bob.public_key())]
    );
    indexer
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: provider.clone(),
        }))
        .await
        .unwrap();
    wait_demand(&subscriptions, |demands| {
        demands
            .iter()
            .any(|demand| demand.relay == relay("fallback"))
    })
    .await;
    let connect = transport.connects.recv().await.unwrap();
    assert_eq!(connect.relay, relay("fallback"));
    let mut fallback = connect.succeed();
    let (_, filters) = req(&mut fallback).await;
    assert_eq!(
        filters,
        vec![Filter::new().kind(Kind::Metadata).author(bob.public_key())]
    );
    indexer
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: provider,
            event: relay_list(&bob, &relay("ordinary"), "write"),
        }))
        .await
        .unwrap();
    wait_demand(&subscriptions, |demands| {
        demands
            .iter()
            .any(|demand| demand.relay == relay("ordinary"))
    })
    .await;
    let state = wait_route(&route, |state| state.destinations().len() == 2).await;
    assert_eq!(
        state
            .destinations()
            .iter()
            .map(|destination| destination.relay().clone())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([relay("fallback"), relay("ordinary")])
    );
    let connect = transport.connects.recv().await.unwrap();
    assert_eq!(connect.relay, relay("ordinary"));
    let mut ordinary = connect.succeed();
    let (_, filters) = req(&mut ordinary).await;
    assert_eq!(
        filters,
        vec![Filter::new().kind(Kind::Metadata).author(bob.public_key())]
    );
    assert!(
        fallback.writes.try_recv().is_err(),
        "later route does not CLOSE fallback"
    );
    drop(state);
    drop(route);
    drop(app);
    assert!(subscriptions.read_demand().is_empty());
    subscriptions.shutdown().await;
    routing.shutdown().await;
    relays.shutdown().await;
    assert!(indexer.closed.try_recv().is_ok());
    assert!(fallback.closed.try_recv().is_ok());
    assert!(ordinary.closed.try_recv().is_ok());
}

#[tokio::test]
async fn nonapplicable_cached_list_finishes_without_waiting_for_eose() {
    let bob = Keys::generate();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    events
        .accept(relay_list(&bob, &relay("read-only"), "read"), None)
        .unwrap();
    let (routing, subscriptions, relays, _) = setup(events);
    routing
        .install(
            Routers::new()
                .with(Outbox::new(&subscriptions, [relay("indexer")]))
                .fallback(Fallback::new([relay("fallback")])),
        )
        .unwrap();
    let route = routing.route(RouteRequest::read(
        [Filter::new().author(bob.public_key())],
        &RoutedRead::default(),
    ));
    assert_eq!(
        route.snapshot().destinations()[0].relay(),
        &relay("fallback")
    );
    routing.shutdown().await;
    subscriptions.shutdown().await;
    relays.shutdown().await;
}

#[tokio::test]
async fn hint_router_owns_local_occurrence_lookup_and_uses_reference_hints() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let event = EventBuilder::new(Kind::TextNote, "reference")
        .finalize(&Keys::generate())
        .unwrap();
    events
        .accept(event.clone(), Some(relay("observed")))
        .unwrap();
    let (routing, subscriptions, relays, _) = setup(events);
    routing
        .install(Routers::new().with(RelayHints::new(&subscriptions, [])))
        .unwrap();
    let app = subscriptions
        .subscribe(Query::routed_with_event_references(
            [Filter::new().id(event.id)],
            [Nip19Event::new(event.id).relays([relay("hint")])],
        ))
        .unwrap();
    let route = app.snapshot().sources()[0].route().unwrap();
    assert_eq!(
        route
            .snapshot()
            .destinations()
            .iter()
            .map(|destination| destination.relay().clone())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([relay("hint"), relay("observed")])
    );
    drop(route);
    drop(app);
    assert_eq!(subscriptions.active_nodes(), 0);
    routing.shutdown().await;
    subscriptions.shutdown().await;
    relays.shutdown().await;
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
async fn wait_support_failed(support: &SupportingSubscription<Event>) {
    let mut changes = support.changes();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !support.snapshot().failed() {
            changes.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn static_initial_dynamic_and_later_dynamic_routed_support_is_rejected_before_io() {
    let (routing, subscriptions, relays, mut transport) =
        setup(Events::new(MemoryEventStore::new()).unwrap());
    routing
        .install(Routers::new().with(AppRelays::new([relay("forbidden")])))
        .unwrap();
    assert!(matches!(
        subscriptions.support(Query::events([Filter::new()])),
        Err(SupportError::RoutedSource)
    ));
    let initial = Value::new(true);
    let initial_support = subscriptions
        .support(dynamic_support(initial.live()))
        .unwrap();
    assert!(initial_support.snapshot().failed());
    let later = Value::new(false);
    let later_support = subscriptions
        .support(dynamic_support(later.live()))
        .unwrap();
    assert!(!later_support.snapshot().failed());
    later.set(true).unwrap();
    wait_support_failed(&later_support).await;
    assert!(subscriptions.read_demand().is_empty());
    assert!(transport.connects.try_recv().is_err());
    // Positive transport barrier proves a live executor, not an unpolled queue.
    let probe = relays.read(relay("probe"), [Filter::new().kind(Kind::TextNote)]);
    let connect = transport.connects.recv().await.unwrap();
    assert_eq!(connect.relay, relay("probe"));
    drop(probe);
    drop(initial_support);
    drop(later_support);
    subscriptions.shutdown().await;
    routing.shutdown().await;
    relays.shutdown().await;
}

#[tokio::test]
async fn app_and_support_share_evaluator_in_both_attachment_orders() {
    for app_first in [true, false] {
        let subscriptions = Subscriptions::new(Events::new(MemoryEventStore::new()).unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let observed = count.clone();
        let query = Query::fixed("shared".to_owned()).filter_map(move |value| {
            observed.fetch_add(1, Ordering::SeqCst);
            Some(value.clone())
        });
        let (app, support) = if app_first {
            let app = subscriptions.subscribe(query.clone()).unwrap();
            let support = subscriptions.support(query).unwrap();
            (app, support)
        } else {
            let support = subscriptions.support(query.clone()).unwrap();
            let app = subscriptions.subscribe(query).unwrap();
            (app, support)
        };
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(support.snapshot().result().values()[0].value(), "shared");
        assert_eq!(subscriptions.active_nodes(), 1);
        drop(support);
        assert_eq!(subscriptions.active_nodes(), 1);
        drop(app);
        assert_eq!(subscriptions.active_nodes(), 0);
        subscriptions.shutdown().await;
    }
}

#[tokio::test]
async fn configured_and_active_router_graph_does_not_keep_subscriptions_owner_alive() {
    for active in [false, true] {
        let (routing, subscriptions, relays, _) =
            setup(Events::new(MemoryEventStore::new()).unwrap());
        let access = subscriptions.execution_clone();
        routing
            .install(
                Routers::new()
                    .with(Outbox::new(&subscriptions, [relay("indexer")]))
                    .with(RelayHints::new(&subscriptions, [])),
            )
            .unwrap();
        let route = active.then(|| {
            routing.route(RouteRequest::read(
                [Filter::new().author(Keys::generate().public_key())],
                &RoutedRead::default(),
            ))
        });
        let support = subscriptions
            .support(Query::fixed("retained".to_owned()))
            .unwrap();
        drop(subscriptions);
        assert!(
            support.snapshot().failed(),
            "retained support sees owner closure synchronously"
        );
        assert_eq!(access.active_nodes(), 0);
        assert!(access.read_demand().is_empty());
        let mut completion = Box::pin(routing.shutdown());
        tokio::time::timeout(Duration::from_secs(2), &mut completion)
            .await
            .unwrap();
        if let Some(route) = route {
            assert!(route.live().is_closed());
        }
        drop(support);
        relays.shutdown().await;
    }
}

#[tokio::test]
async fn final_route_release_keeps_unrelated_shared_provider_live_before_and_after_eose() {
    for eose in [false, true] {
        let bob = Keys::generate();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let (routing, subscriptions, relays, mut transport) = setup(events);
        routing
            .install(Routers::new().with(Outbox::new(&subscriptions, [relay("indexer")])))
            .unwrap();
        let app = subscriptions
            .subscribe(Query::from(
                [Filter::new().kind(Kind::RelayList).author(bob.public_key())],
                [relay("indexer")],
            ))
            .unwrap();
        let route = routing.route(RouteRequest::read(
            [Filter::new().kind(Kind::Metadata).author(bob.public_key())],
            &RoutedRead::default(),
        ));
        assert_eq!(
            subscriptions.read_demand().len(),
            1,
            "app and discovery share the same fixed-source query node"
        );
        let mut connection = transport.connects.recv().await.unwrap().succeed();
        let (provider, filters) = req(&mut connection).await;
        assert_eq!(
            filters,
            vec![Filter::new().kind(Kind::RelayList).author(bob.public_key())]
        );
        if eose {
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: provider.clone(),
                }))
                .await
                .unwrap();
            let mut view = app.live();
            tokio::time::timeout(Duration::from_secs(2), async {
                while !view.snapshot().accepted().sources().iter().any(|source| {
                    matches!(
                        source.initial_response(),
                        InitialResponse::Processed {
                            outcome: InitialResponseOutcome::Succeeded,
                            ..
                        }
                    )
                }) {
                    view.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
        }
        drop(route);
        assert_eq!(subscriptions.read_demand().len(), 1);
        let list = relay_list(&bob, &relay("ordinary"), "write");
        let mut view = app.live();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: provider,
                event: list.clone(),
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !view
                .snapshot()
                .accepted()
                .values()
                .iter()
                .any(|value| value.value().id == list.id)
            {
                view.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(
            connection.writes.try_recv().is_err(),
            "releasing discovery cannot CLOSE the app's shared provider"
        );
        drop(view);
        drop(app);
        assert!(subscriptions.read_demand().is_empty());
        subscriptions.shutdown().await;
        routing.shutdown().await;
        relays.shutdown().await;
        assert!(connection.closed.try_recv().is_ok());
    }
}
