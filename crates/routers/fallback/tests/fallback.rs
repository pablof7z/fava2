use std::sync::Arc;

use fava_event_builder::{Draft, EventBuilder};
use fava_live::{Changes, Value};
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Tags};
use fava_router_fallback::FallbackRouter;
use fava_routing::{
    Destination, FavaRouting, Route, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};
use fava_test_support::TestAccount;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

fn fallback(name: &str) -> FallbackRouter {
    let fallback = FallbackRouter::new();
    fallback.add(relay(name));
    fallback
}

fn filter(authors: impl IntoIterator<Item = PublicKey>) -> FilterSnapshot {
    FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors(authors)
}

fn destination(name: &str, authors: impl IntoIterator<Item = PublicKey> + Clone) -> Destination {
    Destination {
        relay: relay(name),
        filters: vec![filter(authors.clone())],
        covers: authors.into_iter().collect(),
    }
}

fn filters_on(route: &Route, relay: &RelayUrl) -> Vec<FilterSnapshot> {
    route
        .snapshot()
        .destinations()
        .iter()
        .find(|destination| destination.relay() == relay)
        .map(|destination| destination.filters().to_vec())
        .unwrap_or_default()
}

#[derive(Clone)]
struct Earlier(Arc<Value<Vec<Destination>>>);

impl Router for Earlier {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(EarlierWork(Arc::clone(&self.0)))
    }
}

struct EarlierWork(Arc<Value<Vec<Destination>>>);

impl RouterWork for EarlierWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.snapshot().as_ref().clone(),
            finished: true,
        }
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.0.live().changes())
    }
}

struct FixedEarlier(Vec<Destination>);

impl Router for FixedEarlier {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FixedEarlierWork(self.0.clone()))
    }
}

struct FixedEarlierWork(Vec<Destination>);

impl RouterWork for FixedEarlierWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.clone(),
            finished: true,
        }
    }
}

#[tokio::test]
async fn later_coverage_narrows_the_fallback_to_what_is_still_uncovered() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let earlier = Arc::new(Value::new(Vec::new()));
    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(Earlier(Arc::clone(&earlier)))
            .with(fallback("fallback")),
    );

    let route = routing.route(RouteRequest::read([filter([alice, bob])]));
    assert_eq!(
        filters_on(&route, &relay("fallback")),
        vec![filter([alice, bob])]
    );

    let mut changes = route.live().changes();
    earlier.set(vec![destination("alice", [alice])]).unwrap();
    changes.changed().await.unwrap();

    assert!(filters_on(&route, &relay("fallback")).contains(&filter([bob])));
}

#[tokio::test]
async fn authorless_reads_only_go_to_fallback_when_no_earlier_destination_carries_them() {
    let filter = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(fallback("fallback")));
    let route = routing.route(RouteRequest::read([filter.clone()]));
    assert_eq!(filters_on(&route, &relay("fallback")), vec![filter.clone()]);

    let carried = FavaRouting::new();
    carried.install(
        Routers::new()
            .with(FixedEarlier(vec![Destination {
                relay: relay("app"),
                filters: vec![filter.clone()],
                covers: Default::default(),
            }]))
            .with(fallback("fallback")),
    );
    let route = carried.route(RouteRequest::read([filter]));
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("fallback"))
    );
}

#[tokio::test]
async fn limited_reads_stay_whole_when_only_some_authors_are_covered() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let limited = filter([alice, bob]).limit(5);
    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(vec![destination("alice", [alice])]))
            .with(fallback("fallback")),
    );

    let route = routing.route(RouteRequest::read([limited.clone()]));
    assert_eq!(filters_on(&route, &relay("fallback")), vec![limited]);
}

#[tokio::test]
async fn publications_go_to_fallback_only_while_author_or_recipient_is_uncovered() {
    let author = TestAccount::new("author").public_key();
    let recipient = TestAccount::new("recipient").public_key();
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("hello")
        .add_tags(Tags::from_list(vec![
            Tag::parse(["p", recipient.to_hex().as_str()]).unwrap(),
        ]))
        .finalize(author)
        .unwrap();

    let partially_covered = FavaRouting::new();
    partially_covered.install(
        Routers::new()
            .with(FixedEarlier(vec![destination("recipient", [recipient])]))
            .with(fallback("fallback")),
    );
    let partial = partially_covered.route(RouteRequest::publication(event.clone()));
    assert!(
        partial
            .snapshot()
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &relay("fallback"))
    );

    let fully_covered = FavaRouting::new();
    fully_covered.install(
        Routers::new()
            .with(FixedEarlier(vec![destination(
                "known",
                [author, recipient],
            )]))
            .with(fallback("fallback")),
    );
    let full = fully_covered.route(RouteRequest::publication(event));
    assert!(
        full.snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("fallback"))
    );
}

#[tokio::test]
async fn an_added_relay_joins_an_open_route() {
    let alice = TestAccount::new("alice").public_key();
    let installed = FallbackRouter::new();
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(installed.clone()));

    let route = routing.route(RouteRequest::read([filter([alice])]));
    assert!(route.snapshot().destinations().is_empty());
    assert!(installed.relays().snapshot().is_empty());

    let mut changes = route.live().changes();
    installed.add(relay("late"));
    changes.changed().await.unwrap();

    assert_eq!(filters_on(&route, &relay("late")), vec![filter([alice])]);
    assert_eq!(
        installed.relays().snapshot().as_ref(),
        &std::collections::BTreeSet::from([relay("late")])
    );
}

#[tokio::test]
async fn remove_affects_only_routes_opened_later() {
    let alice = TestAccount::new("alice").public_key();
    let installed = FallbackRouter::new();
    installed.set([relay("a"), relay("b")]);
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(installed.clone()));

    let open = routing.route(RouteRequest::read([filter([alice])]));
    installed.remove(&relay("a"));
    let later = routing.route(RouteRequest::read([filter([alice])]));

    assert!(filters_on(&later, &relay("a")).is_empty());
    assert_eq!(filters_on(&later, &relay("b")), vec![filter([alice])]);
    assert_eq!(filters_on(&open, &relay("a")), vec![filter([alice])]);
}

#[tokio::test]
async fn set_adds_to_open_routes_and_replaces_for_later_ones() {
    let alice = TestAccount::new("alice").public_key();
    let installed = FallbackRouter::new();
    installed.add(relay("a"));
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(installed.clone()));

    let open = routing.route(RouteRequest::read([filter([alice])]));
    let mut changes = open.live().changes();
    installed.set([relay("b")]);
    changes.changed().await.unwrap();

    assert_eq!(filters_on(&open, &relay("b")), vec![filter([alice])]);
    assert_eq!(filters_on(&open, &relay("a")), vec![filter([alice])]);
    let later = routing.route(RouteRequest::read([filter([alice])]));
    assert!(filters_on(&later, &relay("a")).is_empty());
    assert_eq!(
        installed.relays().snapshot().as_ref(),
        &std::collections::BTreeSet::from([relay("b")])
    );
}
