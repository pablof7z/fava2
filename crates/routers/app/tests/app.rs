use std::collections::BTreeSet;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
use fava_router_app::AppRouter;
use fava_routing::{FavaRouting, RouteRequest, Routers};
use fava_test_support::TestAccount;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

fn routing(relays: impl IntoIterator<Item = RelayUrl>) -> FavaRouting {
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(AppRouter::new(relays)));
    routing
}

#[tokio::test(flavor = "current_thread")]
async fn a_read_gets_every_relay_with_all_its_filters() {
    let alice = TestAccount::new("alice").public_key();
    let filters = [
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors([alice]),
        FilterSnapshot::new().kind(KIND_METADATA).limit(3),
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
        .kind(KIND_TEXT_NOTE)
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
        FilterSnapshot::new().kind(KIND_TEXT_NOTE)
    ]));
    let state = route.snapshot();
    assert!(state.destinations().is_empty());
    assert!(state.finished());
}

fn relays_of(route: &fava_routing::Route) -> BTreeSet<RelayUrl> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|d| d.relay().clone())
        .collect()
}

fn installed(app: &AppRouter) -> FavaRouting {
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(app.clone()));
    routing
}

#[tokio::test(flavor = "current_thread")]
async fn add_reaches_an_open_route() {
    let app = AppRouter::new([relay("a")]);
    let route = installed(&app).route(RouteRequest::read([FilterSnapshot::new()]));
    let mut live = route.live();
    app.add(relay("b"));
    tokio::time::timeout(std::time::Duration::from_secs(1), live.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(relays_of(&route), BTreeSet::from([relay("a"), relay("b")]));
    assert_eq!(
        *app.relays().snapshot(),
        BTreeSet::from([relay("a"), relay("b")])
    );
}

#[tokio::test(flavor = "current_thread")]
async fn remove_affects_only_routes_opened_later() {
    let app = AppRouter::new([relay("a"), relay("b")]);
    let routing = installed(&app);
    let open = routing.route(RouteRequest::read([FilterSnapshot::new()]));
    app.remove(&relay("a"));
    let later = routing.route(RouteRequest::read([FilterSnapshot::new()]));
    assert_eq!(relays_of(&later), BTreeSet::from([relay("b")]));
    tokio::task::yield_now().await;
    assert_eq!(relays_of(&open), BTreeSet::from([relay("a"), relay("b")]));
}

#[tokio::test(flavor = "current_thread")]
async fn set_adds_to_open_routes_and_replaces_for_later_ones() {
    let app = AppRouter::new([relay("a")]);
    let routing = installed(&app);
    let open = routing.route(RouteRequest::read([FilterSnapshot::new()]));
    let mut live = open.live();
    app.set([relay("b"), relay("c")]);
    tokio::time::timeout(std::time::Duration::from_secs(1), live.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        relays_of(&open),
        BTreeSet::from([relay("a"), relay("b"), relay("c")])
    );
    let later = routing.route(RouteRequest::read([FilterSnapshot::new()]));
    assert_eq!(relays_of(&later), BTreeSet::from([relay("b"), relay("c")]));
}

#[tokio::test(flavor = "current_thread")]
async fn clones_share_one_list() {
    let app = AppRouter::new([]);
    let clone = app.clone();
    clone.add(relay("a"));
    assert_eq!(*app.relays().snapshot(), BTreeSet::from([relay("a")]));
}

#[tokio::test(flavor = "current_thread")]
async fn routing_hands_back_the_installed_handle() {
    let app = AppRouter::new([]);
    let routing = installed(&app);
    routing.router::<AppRouter>().add(relay("a"));
    assert_eq!(*app.relays().snapshot(), BTreeSet::from([relay("a")]));
}
