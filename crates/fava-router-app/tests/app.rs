use std::collections::BTreeSet;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{FilterSnapshot, Kind, RelayUrl};
use fava_router_app::AppRelays;
use fava_routing::{FavaRouting, RouteRequest, Routers};
use fava_test_support::TestAccount;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

fn routing(relays: impl IntoIterator<Item = RelayUrl>) -> FavaRouting {
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(AppRelays::new(relays)));
    routing
}

#[tokio::test(flavor = "current_thread")]
async fn a_read_gets_every_relay_with_all_its_filters() {
    let alice = TestAccount::new("alice").public_key();
    let filters = [
        FilterSnapshot::new().kind(Kind::TEXT_NOTE).authors([alice]),
        FilterSnapshot::new().kind(Kind::METADATA).limit(3),
    ];
    let route = routing([relay("a"), relay("b")]).route(RouteRequest::read(filters.clone()));
    let state = route.snapshot();
    assert!(state.finished());
    let relays: BTreeSet<_> = state
        .destinations()
        .iter()
        .map(|d| d.relay().clone())
        .collect();
    assert_eq!(relays, BTreeSet::from([relay("a"), relay("b")]));
    for destination in state.destinations() {
        assert_eq!(destination.filters().len(), filters.len());
        assert!(
            filters
                .iter()
                .all(|filter| destination.filters().contains(filter))
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_publication_gets_every_relay_without_filters() {
    let author = TestAccount::new("author").public_key();
    let event = EventBuilder::new()
        .kind(Kind::TEXT_NOTE)
        .set_content("hi")
        .finalize(author)
        .unwrap();
    let route = routing([relay("a"), relay("b")]).route(RouteRequest::publication(event));
    let state = route.snapshot();
    assert_eq!(state.destinations().len(), 2);
    assert!(state.destinations().iter().all(|d| d.filters().is_empty()));
}

#[tokio::test(flavor = "current_thread")]
async fn no_relays_pick_nothing() {
    let route = routing([]).route(RouteRequest::read([
        FilterSnapshot::new().kind(Kind::TEXT_NOTE)
    ]));
    let state = route.snapshot();
    assert!(state.destinations().is_empty());
    assert!(state.finished());
}
