use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_live::Live;
use fava_publications::{MemoryPublicationStore, Publications};
use fava_relay::{
    Decline, InboundFrame, OutboundFrame,
    channel_transport::{ChannelConnection, ChannelTransport, Control},
};
use fava_router_fallback::Fallback;
use fava_router_hints::RelayHints;
use fava_router_outbox::Outbox;
use fava_routing::{RouteRequest, RoutedRead, Routers, Routing};
use fava_subscriptions::{Request, Subscriptions};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag};

type App = Fava<MemoryPublicationStore, MemoryEventStore>;

const BOUND: Duration = Duration::from_secs(2);

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn app(events: Events<MemoryEventStore>) -> (App, Control) {
    let accounts = Accounts::new();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let (transport, control) = ChannelTransport::new();
    let fava = Fava::with_transport_and_authentication(
        accounts,
        events,
        publications,
        transport,
        Arc::new(Decline),
    );
    (fava, control)
}
/// Subscriptions over the app's cache and relays, routed by `routing`.
fn subscriptions(fava: &App, routing: Option<Routing>) -> Subscriptions {
    Subscriptions::new(fava.events().clone()).with_relays(routing, fava.relays().clone())
}
async fn req(connection: &mut ChannelConnection) -> (String, Vec<Filter>) {
    let write = tokio::time::timeout(BOUND, connection.writes.recv())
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
    let (fava, mut transport) = app(events);
    let routing = Routing::new();
    routing
        .install(
            Routers::new()
                .with(Outbox::new(&fava, [relay("indexer")]))
                .with(Fallback::new([relay("fallback")])),
        )
        .unwrap();
    let subscription = subscriptions(&fava, Some(routing.clone()))
        .subscribe(
            Filter::new()
                .kind(Kind::Metadata)
                .authors([alice.public_key(), bob.public_key()]),
        )
        .unwrap();
    assert_eq!(
        subscription.live().snapshot().events.len(),
        2,
        "cache delivery does not wait for routing or transport"
    );
    let mut connections = BTreeMap::new();
    for _ in 0..3 {
        let request = tokio::time::timeout(BOUND, transport.connects.recv())
            .await
            .unwrap()
            .unwrap();
        connections.insert(request.relay.clone(), request);
    }
    assert_eq!(
        connections.keys().cloned().collect::<BTreeSet<_>>(),
        BTreeSet::from([relay("indexer"), relay("alice"), relay("fallback")])
    );
    let mut metadata = BTreeSet::new();
    for name in ["alice", "fallback"] {
        let mut connection = connections.remove(&relay(name)).unwrap().succeed();
        let (_, filters) = req(&mut connection).await;
        metadata.insert((relay(name), filters[0].authors.clone()));
    }
    assert_eq!(
        metadata,
        BTreeSet::from([
            (relay("alice"), Some(BTreeSet::from([alice.public_key()]))),
            (relay("fallback"), Some(BTreeSet::from([bob.public_key()]))),
        ]),
        "each author's own filter goes to their relay; Bob, not yet known, goes to fallback"
    );
    drop(subscription);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn hint_router_reads_only_the_local_cache_and_uses_reference_hints() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let event = EventBuilder::new(Kind::TextNote, "reference")
        .finalize(&Keys::generate())
        .unwrap();
    events
        .accept(event.clone(), Some(relay("observed")))
        .unwrap();
    let (fava, mut transport) = app(events);
    let routing = Routing::new();
    routing
        .install(Routers::new().with(RelayHints::new(&fava, [])))
        .unwrap();
    let route = routing.route(RouteRequest::read(
        [Filter::new().id(event.id)],
        &RoutedRead::with_event_references([Nip19Event::new(event.id).relays([relay("hint")])]),
    ));
    assert_eq!(
        route
            .snapshot()
            .destinations()
            .iter()
            .map(|destination| destination.relay().clone())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([relay("hint"), relay("observed")])
    );
    assert!(
        transport.connects.try_recv().is_err(),
        "looking up where the event was seen opens no relay connection"
    );
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn releasing_a_route_keeps_the_req_it_shared_with_the_app() {
    for eose in [false, true] {
        let bob = Keys::generate();
        let (fava, mut transport) = app(Events::new(MemoryEventStore::new()).unwrap());
        let routing = Routing::new();
        routing
            .install(Routers::new().with(Outbox::new(&fava, [relay("indexer")])))
            .unwrap();
        let lists = subscriptions(&fava, None)
            .subscribe(
                Request::new([Filter::new().kind(Kind::RelayList).author(bob.public_key())])
                    .only_from(Live::fixed(BTreeSet::from([relay("indexer")]))),
            )
            .unwrap();
        let mut connection = tokio::time::timeout(BOUND, transport.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();
        let (provider, filters) = req(&mut connection).await;
        assert_eq!(
            filters,
            vec![Filter::new().kind(Kind::RelayList).author(bob.public_key())]
        );
        // Outbox asks the indexer the same thing: it joins the app's REQ.
        let route = routing.route(RouteRequest::read(
            [Filter::new().kind(Kind::Metadata).author(bob.public_key())],
            &RoutedRead::default(),
        ));
        if eose {
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: provider.clone(),
                }))
                .await
                .unwrap();
            let results = lists.live();
            tokio::time::timeout(BOUND, async {
                while !results
                    .snapshot()
                    .relays
                    .get(&relay("indexer"))
                    .is_some_and(|reply| reply.eose)
                {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
        }
        drop(route);
        let list = relay_list(&bob, &relay("ordinary"), "write");
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: provider,
                event: list.clone(),
            }))
            .await
            .unwrap();
        let results = lists.live();
        tokio::time::timeout(BOUND, async {
            while !results.snapshot().events.contains_key(&list.id) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(
            connection.writes.try_recv().is_err(),
            "releasing the route cannot CLOSE the app's shared REQ"
        );
        drop(results);
        drop(lists);
        tokio::time::timeout(BOUND, &mut connection.closed)
            .await
            .expect("the indexer stayed connected with no users")
            .ok();
        routing.shutdown().await;
        fava.shutdown().await;
    }
}
