use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::Fava;
use fava_event_builder::{Draft, EventBuilder};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_live::Changes;
use fava_primitives::{FilterSnapshot, PublicKey, RelayUrl, Tag};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay_pools::FavaRelayPools;
use fava_router_app::AppRouter;
use fava_routing::{
    Destination, FavaRouting, Route, RouteRequest, Router, RouterObservation, RouterWork, Routers,
    recipients,
};
use fava_transport_mock::MockTransport;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Minimal downstream fallback router used to verify that `AppRouter` leaves `covers` empty and
/// does not suppress later routers from covering uncovered pubkeys.
#[derive(Clone)]
struct FallbackProbe {
    relay: RelayUrl,
    seen_earlier: Arc<Mutex<Vec<Destination>>>,
    seen_uncovered: Arc<Mutex<BTreeSet<PublicKey>>>,
}

impl FallbackProbe {
    fn new(relay: RelayUrl) -> Self {
        Self {
            relay,
            seen_earlier: Arc::new(Mutex::new(Vec::new())),
            seen_uncovered: Arc::new(Mutex::new(BTreeSet::new())),
        }
    }
}

impl Router for FallbackProbe {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FallbackProbeWork {
            probe: self.clone(),
            request: request.clone(),
        })
    }
}

struct FallbackProbeWork {
    probe: FallbackProbe,
    request: RouteRequest,
}

impl RouterWork for FallbackProbeWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        *self.probe.seen_earlier.lock().unwrap() = earlier.to_vec();
        let covered: BTreeSet<PublicKey> = earlier
            .iter()
            .flat_map(|destination| destination.covers.iter().copied())
            .collect();

        let mut uncovered = BTreeSet::new();
        let mut destinations = Vec::new();
        match &self.request {
            RouteRequest::Read(read) => {
                for filter in read.filters() {
                    if let Some(authors) = &filter.authors {
                        let remaining: BTreeSet<_> =
                            authors.difference(&covered).copied().collect();
                        if !remaining.is_empty() {
                            uncovered.extend(remaining.iter().copied());
                            let mut narrowed = filter.clone();
                            if filter.limit.is_none() {
                                narrowed.authors = Some(remaining.clone());
                            }
                            destinations.push(Destination {
                                relay: self.probe.relay.clone(),
                                filters: vec![narrowed],
                                covers: remaining,
                            });
                        }
                    }
                }
            }
            RouteRequest::Publication(event) => {
                let mut pubkeys = recipients(event);
                pubkeys.insert(event.pubkey);
                let remaining: BTreeSet<_> = pubkeys.difference(&covered).copied().collect();
                if !remaining.is_empty() {
                    uncovered.extend(remaining.iter().copied());
                    destinations.push(Destination {
                        relay: self.probe.relay.clone(),
                        filters: Vec::new(),
                        covers: remaining,
                    });
                }
            }
        }

        *self.probe.seen_uncovered.lock().unwrap() = uncovered;
        RouterObservation {
            destinations,
            finished: true,
        }
    }

    fn changes(&self) -> Option<Changes> {
        None
    }
}

#[derive(Default, World)]
struct W {
    temp_dir: Option<PathBuf>,
    fava: Option<Fava>,
    first_handle: Option<AppRouter>,
    second_handle: Option<AppRouter>,
    fallback_probe: Option<FallbackProbe>,
    routing: Option<FavaRouting>,
    requested_filters: Vec<FilterSnapshot>,
    route: Option<Route>,
    later_route: Option<Route>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("first_handle", &self.first_handle)
            .field("requested_filters", &self.requested_filters)
            .finish_non_exhaustive()
    }
}

impl Drop for W {
    fn drop(&mut self) {
        self.route.take();
        self.later_route.take();
        self.routing.take();
        self.first_handle.take();
        self.second_handle.take();
        self.fava.take();
        if let Some(dir) = self.temp_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

fn relay(url: &str) -> RelayUrl {
    RelayUrl::parse(url).expect("valid relay url")
}

fn table_relays(step: &Step) -> Vec<RelayUrl> {
    step.table
        .as_ref()
        .expect("step needs a relay table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("relay table expects one URL per row");
            };
            relay(cell)
        })
        .collect()
}

fn table_pubkeys(step: &Step) -> BTreeSet<PublicKey> {
    step.table
        .as_ref()
        .expect("step needs a pubkey table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("pubkey table expects one name per row");
            };
            key(cell)
        })
        .collect()
}

fn route_relays(route: &Route) -> BTreeSet<RelayUrl> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|destination| destination.relay().clone())
        .collect()
}

fn build_app_router(w: &mut W, initial: Vec<RelayUrl>) {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("fava-router-app-bdd-{}-{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(1000).unwrap(),
    )));
    let fava = Fava::builder(
        JsonPublicationStore::new(dir.clone()),
        cache,
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
    .routers([AppRouter::build(initial)])
    .build()
    .expect("Fava::builder with AppRouter::build succeeds");
    let handle = fava
        .router::<AppRouter>()
        .expect("Fava::router::<AppRouter>() returns the installed handle");
    w.temp_dir = Some(dir);
    w.fava = Some(fava);
    w.first_handle = Some(handle);
    w.routing = None;
}

fn ensure_routing(w: &mut W) -> FavaRouting {
    if let Some(routing) = &w.routing {
        return routing.clone();
    }
    let handle = w.first_handle.clone().expect("build an app router first");
    let mut routers = Routers::new().with(handle);
    if let Some(probe) = &w.fallback_probe {
        routers = routers.with(probe.clone());
    }
    let routing = FavaRouting::new();
    routing.install(routers);
    w.routing = Some(routing.clone());
    routing
}

#[given("an app router built with relays")]
fn given_app_router_with_relays(w: &mut W, step: &Step) {
    build_app_router(w, table_relays(step));
}

#[given("an app router built with no relays")]
fn given_app_router_with_no_relays(w: &mut W) {
    build_app_router(w, Vec::new());
}

#[given(expr = "a fallback router for {string} is installed after it")]
fn given_fallback_router(w: &mut W, url: String) {
    w.fallback_probe = Some(FallbackProbe::new(relay(&url)));
    w.routing = None;
}

#[given(expr = "an open read route for kind {int} by {word}")]
fn given_open_read_route(w: &mut W, kind: u16, author: String) {
    let filter = FilterSnapshot::new().kind(kind).authors([key(&author)]);
    let routing = ensure_routing(w);
    w.requested_filters = vec![filter.clone()];
    w.route = Some(routing.route(RouteRequest::read([filter])));
}

#[when("a read is routed with filters")]
fn when_read_routed(w: &mut W, step: &Step) {
    let rows = &step
        .table
        .as_ref()
        .expect("read step needs a filter table")
        .rows;
    let filters: Vec<FilterSnapshot> = rows
        .iter()
        .skip(1)
        .map(|row| {
            let [kind_cell, author_cell, limit_cell] = row.as_slice() else {
                panic!("filter table expects columns: kind | author | limit");
            };
            let mut filter = FilterSnapshot::new();
            if !kind_cell.trim().is_empty() {
                let kind: u16 = kind_cell.trim().parse().expect("valid kind");
                filter = filter.kind(kind);
            }
            if !author_cell.trim().is_empty() {
                filter = filter.authors([key(author_cell.trim())]);
            }
            if !limit_cell.trim().is_empty() {
                let limit: usize = limit_cell.trim().parse().expect("valid limit");
                filter = filter.limit(limit);
            }
            filter
        })
        .collect();
    let routing = ensure_routing(w);
    w.requested_filters = filters.clone();
    w.route = Some(routing.route(RouteRequest::read(filters)));
}

#[when(expr = "a kind {int} publication by {word} tagging {word} is routed")]
fn when_publication_routed(w: &mut W, kind: u16, author: String, recipient: String) {
    let tag = Tag::parse(["p".to_owned(), key(&recipient).to_hex()]).expect("valid p tag");
    let event = EventBuilder::new()
        .kind(kind)
        .add_tags([tag])
        .set_content("hello")
        .finalize(key(&author))
        .expect("event finalizes");
    let routing = ensure_routing(w);
    w.requested_filters.clear();
    w.route = Some(routing.route(RouteRequest::publication(event)));
}

#[when("a second handle is retrieved from Fava")]
fn when_second_handle(w: &mut W) {
    let fava = w.fava.as_ref().expect("Fava instance exists");
    w.second_handle = Some(
        fava.router::<AppRouter>()
            .expect("Fava::router::<AppRouter>() returns handle"),
    );
}

#[when(expr = "{string} is added through the first handle")]
fn when_added_first_handle(w: &mut W, url: String) {
    w.first_handle
        .as_ref()
        .expect("first handle exists")
        .add(relay(&url));
}

#[when(expr = "{string} is added at runtime")]
fn when_added_at_runtime(w: &mut W, url: String) {
    w.first_handle
        .as_ref()
        .expect("first handle exists")
        .add(relay(&url));
}

#[when(expr = "{string} is removed at runtime")]
fn when_removed_at_runtime(w: &mut W, url: String) {
    w.first_handle
        .as_ref()
        .expect("first handle exists")
        .remove(&relay(&url));
}

#[when("the app relays are replaced with")]
fn when_replaced_with(w: &mut W, step: &Step) {
    let replacement = table_relays(step);
    w.first_handle
        .as_ref()
        .expect("first handle exists")
        .set(replacement);
}

#[when(expr = "a later read route is opened for kind {int} by {word}")]
fn when_later_read_route(w: &mut W, kind: u16, author: String) {
    let filter = FilterSnapshot::new().kind(kind).authors([key(&author)]);
    let routing = ensure_routing(w);
    w.later_route = Some(routing.route(RouteRequest::read([filter])));
}

#[then("the route finishes immediately")]
fn then_route_finishes_immediately(w: &mut W) {
    let route = w.route.as_ref().expect("route opened");
    assert!(
        route.snapshot().finished(),
        "route should finish immediately"
    );
}

#[then("the route has no destinations")]
fn then_route_empty(w: &mut W) {
    let route = w.route.as_ref().expect("route opened");
    assert!(
        route.snapshot().destinations().is_empty(),
        "expected no destinations, got {:?}",
        route_relays(route)
    );
}

#[then("the route destinations are")]
fn then_route_destinations_are(w: &mut W, step: &Step) {
    let route = w.route.as_ref().expect("route opened");
    let expected: BTreeSet<_> = table_relays(step).into_iter().collect();
    assert_eq!(route_relays(route), expected);
}

#[then("every route destination carries all requested read filters unnarrowed")]
fn then_every_destination_carries_filters(w: &mut W) {
    let route = w.route.as_ref().expect("route opened");
    let state = route.snapshot();
    assert!(!state.destinations().is_empty());
    for destination in state.destinations() {
        assert_eq!(destination.filters().len(), w.requested_filters.len());
        assert!(
            w.requested_filters
                .iter()
                .all(|filter| destination.filters().contains(filter))
        );
    }
}

#[then("no route destination carries read filters")]
fn then_no_destination_carries_filters(w: &mut W) {
    let route = w.route.as_ref().expect("route opened");
    let state = route.snapshot();
    assert!(!state.destinations().is_empty());
    assert!(
        state
            .destinations()
            .iter()
            .all(|destination| destination.filters().is_empty())
    );
}

#[then("the app router claimed no covers on earlier destinations")]
fn then_app_router_claimed_no_covers(w: &mut W) {
    let probe = w.fallback_probe.as_ref().expect("fallback probe installed");
    let earlier = probe.seen_earlier.lock().unwrap();
    assert!(
        !earlier.is_empty(),
        "expected AppRouter to emit at least one earlier destination"
    );
    assert!(
        earlier
            .iter()
            .all(|destination| destination.covers.is_empty()),
        "AppRouter destinations must leave covers empty"
    );
}

#[then("the fallback router saw uncovered pubkeys")]
fn then_fallback_saw_uncovered(w: &mut W, step: &Step) {
    let probe = w.fallback_probe.as_ref().expect("fallback probe installed");
    let actual = probe.seen_uncovered.lock().unwrap().clone();
    assert_eq!(actual, table_pubkeys(step));
}

#[then("the first handle reports relays")]
fn then_first_handle_relays(w: &mut W, step: &Step) {
    let expected: BTreeSet<_> = table_relays(step).into_iter().collect();
    let actual = w
        .first_handle
        .as_ref()
        .expect("first handle exists")
        .relays()
        .snapshot()
        .as_ref()
        .clone();
    assert_eq!(actual, expected);
}

#[then("the second handle reports relays")]
fn then_second_handle_relays(w: &mut W, step: &Step) {
    let expected: BTreeSet<_> = table_relays(step).into_iter().collect();
    let actual = w
        .second_handle
        .as_ref()
        .expect("second handle exists")
        .relays()
        .snapshot()
        .as_ref()
        .clone();
    assert_eq!(actual, expected);
}

#[then("the open route grows to destinations")]
async fn then_open_route_grows(w: &mut W, step: &Step) {
    let route = w.route.as_ref().expect("open route exists");
    let expected: BTreeSet<_> = table_relays(step).into_iter().collect();
    let mut live = route.live();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while route_relays(route) != expected {
        tokio::time::timeout_at(deadline, live.changed())
            .await
            .expect("open route should update after runtime relay addition")
            .expect("route live stream stays open");
    }
    assert_eq!(route_relays(route), expected);
}

#[then("the open route still has destinations")]
async fn then_open_route_keeps(w: &mut W, step: &Step) {
    tokio::task::yield_now().await;
    let route = w.route.as_ref().expect("open route exists");
    let expected: BTreeSet<_> = table_relays(step).into_iter().collect();
    assert_eq!(route_relays(route), expected);
}

#[then("the later route destinations are")]
fn then_later_route_destinations(w: &mut W, step: &Step) {
    let route = w.later_route.as_ref().expect("later route exists");
    let expected: BTreeSet<_> = table_relays(step).into_iter().collect();
    assert_eq!(route_relays(route), expected);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
