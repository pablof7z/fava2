use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::{Draft, EventBuilder};
use fava_live::{Changes, Live, Value};
use fava_primitives::{Event, FilterSnapshot, KIND_METADATA, PublicKey, RelayUrl, Tag};
use fava_routing::{
    Destination, FavaRouting, Route, RouteRequest, RouteRevision, RouteState, Router,
    RouterObservation, RouterWork, Routers, WeakRoute, recipients,
};
use fava_test_support::TestAccount;

fn key(name: &str) -> PublicKey {
    TestAccount::new(name).public_key()
}

fn parse_authors(list: &str) -> BTreeSet<PublicKey> {
    list.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(key)
        .collect()
}

fn relay(url: &str) -> RelayUrl {
    RelayUrl::parse(url).expect("valid relay URL")
}

fn read_filter(authors: impl IntoIterator<Item = PublicKey>) -> FilterSnapshot {
    FilterSnapshot::new().kind(KIND_METADATA).authors(authors)
}

fn resolve_placeholders(text: &str) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed placeholder");
        resolved.push_str(&rest[..start]);
        resolved.push_str(&key(&rest[start + 1..end]).to_hex());
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

/// Parses a JSON-like array of double-quoted strings such as `["p", "{bob}"]`.
fn parse_tag(cell: &str) -> Tag {
    let resolved = resolve_placeholders(cell);
    let inner = resolved
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .expect("a tag cell must be a bracketed array");
    let values: Vec<String> = inner
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .expect("tag elements must be double-quoted strings")
                .to_owned()
        })
        .collect();
    Tag::parse(values).expect("valid tag")
}

fn table_tags(step: &Step) -> Vec<Tag> {
    step.table
        .as_ref()
        .expect("step requires a tag table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("each tag row must contain one cell");
            };
            parse_tag(cell)
        })
        .collect()
}

type EventLog = Arc<Mutex<Vec<Event>>>;

fn record_if_publication(log: &EventLog, request: &RouteRequest) {
    if let Some(event) = request.as_publication() {
        log.lock().unwrap().push(event.clone());
    }
}

/// Always includes its relay for the whole request, covering no specific pubkeys.
#[derive(Clone)]
struct IncludeRouter {
    relay: RelayUrl,
    seen_publications: EventLog,
}

struct IncludeWork(Destination);

impl RouterWork for IncludeWork {
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![self.0.clone()],
            finished: true,
        }
    }
}

impl Router for IncludeRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        record_if_publication(&self.seen_publications, request);
        let filters = request
            .as_read()
            .map(|read| read.filters().to_vec())
            .unwrap_or_default();
        Box::new(IncludeWork(Destination {
            relay: self.relay.clone(),
            filters,
            covers: BTreeSet::new(),
        }))
    }
}

/// Covers a fixed set of pubkeys on one relay.
#[derive(Clone)]
struct StaticCoverRouter {
    relay: RelayUrl,
    covers: BTreeSet<PublicKey>,
    seen_publications: EventLog,
}

struct StaticCoverWork(Destination);

impl RouterWork for StaticCoverWork {
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![self.0.clone()],
            finished: true,
        }
    }
}

impl Router for StaticCoverRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        record_if_publication(&self.seen_publications, request);
        let filters = match request {
            RouteRequest::Read(read) => read
                .filters()
                .iter()
                .map(|filter| {
                    let mut narrow = filter.clone();
                    narrow.authors = Some(self.covers.clone());
                    narrow
                })
                .collect(),
            RouteRequest::Publication(_) => Vec::new(),
        };
        Box::new(StaticCoverWork(Destination {
            relay: self.relay.clone(),
            filters,
            covers: self.covers.clone(),
        }))
    }
}

/// Fallback-style router: covers whatever authors (reads) or author+recipients (publications)
/// earlier routers left uncovered.
#[derive(Clone)]
struct CoverRestRouter {
    relay: RelayUrl,
    seen_publications: EventLog,
}

struct CoverRestWork {
    relay: RelayUrl,
    request: RouteRequest,
}

impl RouterWork for CoverRestWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        let covered: BTreeSet<PublicKey> = earlier
            .iter()
            .flat_map(|dest| dest.covers.iter().copied())
            .collect();
        let destinations = match &self.request {
            RouteRequest::Read(read) => read
                .filters()
                .iter()
                .filter_map(|filter| {
                    let rest: BTreeSet<PublicKey> = filter
                        .authors
                        .iter()
                        .flatten()
                        .filter(|author| !covered.contains(author))
                        .copied()
                        .collect();
                    (!rest.is_empty()).then(|| {
                        let mut narrow = filter.clone();
                        narrow.authors = Some(rest.clone());
                        Destination {
                            relay: self.relay.clone(),
                            filters: vec![narrow],
                            covers: rest,
                        }
                    })
                })
                .collect(),
            RouteRequest::Publication(event) => {
                let mut wanted = recipients(event);
                wanted.insert(event.pubkey);
                let rest: BTreeSet<PublicKey> = wanted.difference(&covered).copied().collect();
                if rest.is_empty() {
                    Vec::new()
                } else {
                    vec![Destination {
                        relay: self.relay.clone(),
                        filters: Vec::new(),
                        covers: rest,
                    }]
                }
            }
        };
        RouterObservation {
            destinations,
            finished: true,
        }
    }
}

impl Router for CoverRestRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        record_if_publication(&self.seen_publications, request);
        Box::new(CoverRestWork {
            relay: self.relay.clone(),
            request: request.clone(),
        })
    }
}

/// Asynchronous router driven by scenario steps through `fava_live::Value`.
#[derive(Clone)]
struct DynamicRouter {
    state: Value<RouterObservation>,
}

impl DynamicRouter {
    fn new() -> Self {
        Self {
            state: Value::new(RouterObservation {
                destinations: Vec::new(),
                finished: false,
            }),
        }
    }

    fn set_observation(&self, destinations: Vec<Destination>, finished: bool) {
        self.state
            .set(RouterObservation {
                destinations,
                finished,
            })
            .expect("dynamic router state open");
    }
}

struct DynamicWork {
    live: Live<RouterObservation>,
}

impl RouterWork for DynamicWork {
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        self.live.snapshot().as_ref().clone()
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.live.changes())
    }
}

impl Router for DynamicRouter {
    fn open(&self, _request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(DynamicWork {
            live: self.state.live(),
        })
    }
}

/// Counts dropped `RouterWork` instances to verify per-route teardown.
#[derive(Clone)]
struct TrackingRouter {
    dropped: Arc<AtomicUsize>,
    signal: Value<u64>,
}

impl TrackingRouter {
    fn new() -> Self {
        Self {
            dropped: Arc::new(AtomicUsize::new(0)),
            signal: Value::new(0),
        }
    }

    fn dropped_count(&self) -> usize {
        self.dropped.load(Ordering::SeqCst)
    }
}

struct TrackingWork {
    live: Live<u64>,
    dropped: Arc<AtomicUsize>,
}

impl Drop for TrackingWork {
    fn drop(&mut self) {
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

impl RouterWork for TrackingWork {
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        let _ = self.live.snapshot();
        RouterObservation {
            destinations: Vec::new(),
            finished: true,
        }
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.live.changes())
    }
}

impl Router for TrackingRouter {
    fn open(&self, _request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(TrackingWork {
            live: self.signal.live(),
            dropped: self.dropped.clone(),
        })
    }
}

/// Shared-state router for verifying `FavaRouting::router::<R>()` lookup and runtime updates.
#[derive(Clone)]
struct SharedRelayRouter {
    id: usize,
    relays: Value<Vec<RelayUrl>>,
}

impl SharedRelayRouter {
    fn new(id: usize) -> Self {
        Self {
            id,
            relays: Value::new(Vec::new()),
        }
    }

    fn add(&self, url: RelayUrl) {
        let mut next = self.relays.snapshot().as_ref().clone();
        next.push(url);
        self.relays.set(next).expect("shared router open");
    }
}

struct SharedRelayWork {
    live: Live<Vec<RelayUrl>>,
    filters: Vec<FilterSnapshot>,
}

impl RouterWork for SharedRelayWork {
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        let destinations = self
            .live
            .snapshot()
            .iter()
            .map(|relay| Destination {
                relay: relay.clone(),
                filters: self.filters.clone(),
                covers: BTreeSet::new(),
            })
            .collect();
        RouterObservation {
            destinations,
            finished: true,
        }
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.live.changes())
    }
}

impl Router for SharedRelayRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(SharedRelayWork {
            live: self.relays.live(),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
        })
    }
}

/// Marker router type that is never installed, used to test `FavaRouting::router` returning `None`.
#[derive(Clone)]
struct UninstalledRouter;

impl Router for UninstalledRouter {
    fn open(&self, _request: &RouteRequest) -> Box<dyn RouterWork> {
        unreachable!("UninstalledRouter is never installed")
    }
}

#[derive(Default, World)]
struct W {
    engine: FavaRouting,
    dynamics: BTreeMap<String, DynamicRouter>,
    tracker: Option<TrackingRouter>,
    seen_publications: EventLog,
    published_event: Option<Event>,
    route: Option<Route>,
    second_route: Option<Route>,
    live: Option<Live<RouteState>>,
    weak: Option<WeakRoute>,
    recorded_revision: Option<RouteRevision>,
    looked_up: Option<SharedRelayRouter>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("has_route", &self.route.is_some())
            .field("recorded_revision", &self.recorded_revision)
            .finish()
    }
}

fn active_route(w: &W) -> &Route {
    w.route.as_ref().expect("open a route first")
}

#[given("a routing engine configured with routers")]
fn configure_routers(w: &mut W, step: &Step) {
    let table = step.table.as_ref().expect("router table required");
    let mut routers = Routers::new();
    w.engine = FavaRouting::new();
    w.dynamics.clear();
    w.tracker = None;
    w.seen_publications = EventLog::default();

    for row in table.rows.iter().skip(1) {
        let [kind, name, relay_cell, authors_cell] = row.as_slice() else {
            panic!("router row must have columns: kind | name | relay | authors");
        };
        match kind.trim() {
            "include" => {
                routers = routers.with(IncludeRouter {
                    relay: relay(relay_cell.trim()),
                    seen_publications: w.seen_publications.clone(),
                });
            }
            "static-cover" => {
                routers = routers.with(StaticCoverRouter {
                    relay: relay(relay_cell.trim()),
                    covers: parse_authors(authors_cell),
                    seen_publications: w.seen_publications.clone(),
                });
            }
            "cover-rest" => {
                routers = routers.with(CoverRestRouter {
                    relay: relay(relay_cell.trim()),
                    seen_publications: w.seen_publications.clone(),
                });
            }
            "dynamic" => {
                let router = DynamicRouter::new();
                w.dynamics.insert(name.trim().to_owned(), router.clone());
                routers = routers.with(router);
            }
            "tracking" => {
                let router = TrackingRouter::new();
                w.tracker = Some(router.clone());
                routers = routers.with(router);
            }
            other => panic!("unknown test router kind: {other}"),
        }
    }
    w.engine.install(routers);
}

#[given("a routing engine installed with no routers")]
fn empty_router_list(w: &mut W) {
    w.engine = FavaRouting::new();
    w.engine.install(Routers::new());
}

#[given("a routing engine installed with two shared routers and an include router")]
fn shared_routers_setup(w: &mut W) {
    w.engine = FavaRouting::new();
    let include = IncludeRouter {
        relay: relay("wss://app.example"),
        seen_publications: w.seen_publications.clone(),
    };
    let first = SharedRelayRouter::new(1);
    let second = SharedRelayRouter::new(2);
    w.engine
        .install(Routers::new().with(include).with(first).with(second));
}

#[when(expr = "a read route opens for authors {string}")]
fn open_read_route(w: &mut W, authors: String) {
    let route = w
        .engine
        .route(RouteRequest::read([read_filter(parse_authors(&authors))]));
    w.live = Some(route.live());
    w.route = Some(route);
}

#[when(expr = "two read routes open for author {string}")]
fn open_two_read_routes(w: &mut W, author: String) {
    let request = RouteRequest::read([read_filter([key(&author)])]);
    w.route = Some(w.engine.route(request.clone()));
    w.second_route = Some(w.engine.route(request));
}

#[when(expr = "a publication route opens for a kind {int} event by {word} with tags")]
fn open_publication_route_with_tags(w: &mut W, kind: u16, author: String, step: &Step) {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content("hello")
        .add_tags(table_tags(step))
        .finalize(key(&author))
        .expect("valid test event");
    let route = w.engine.route(RouteRequest::publication(event.clone()));
    w.published_event = Some(event);
    w.live = Some(route.live());
    w.route = Some(route);
}

#[when(expr = "a publication route opens for a kind {int} event by {word} with no tags")]
fn open_publication_route_no_tags(w: &mut W, kind: u16, author: String) {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content("custom")
        .finalize(key(&author))
        .expect("valid test event");
    let route = w.engine.route(RouteRequest::publication(event.clone()));
    w.published_event = Some(event);
    w.live = Some(route.live());
    w.route = Some(route);
}

fn parse_picks(step: &Step) -> Vec<Destination> {
    let table = step.table.as_ref().expect("picks table required");
    table
        .rows
        .iter()
        .skip(1)
        .map(|row| {
            let [relay_cell, authors_cell] = row.as_slice() else {
                panic!("pick row must have columns: relay | authors");
            };
            let authors = parse_authors(authors_cell);
            Destination {
                relay: relay(relay_cell.trim()),
                filters: vec![read_filter(authors.clone())],
                covers: authors,
            }
        })
        .collect()
}

#[when(expr = "dynamic router {string} updates while still unfinished with picks")]
fn dynamic_update_unfinished(w: &mut W, name: String, step: &Step) {
    let router = w.dynamics.get(&name).expect("dynamic router must exist");
    router.set_observation(parse_picks(step), false);
}

#[when(expr = "dynamic router {string} finishes with picks")]
fn dynamic_finish_with_picks(w: &mut W, name: String, step: &Step) {
    let router = w.dynamics.get(&name).expect("dynamic router must exist");
    router.set_observation(parse_picks(step), true);
}

#[when(expr = "dynamic router {string} finishes with no picks")]
fn dynamic_finish_empty(w: &mut W, name: String) {
    let router = w.dynamics.get(&name).expect("dynamic router must exist");
    router.set_observation(Vec::new(), true);
}

#[when("the route receives a live update")]
async fn await_live_update(w: &mut W) {
    let live = w.live.as_mut().expect("route live view must exist");
    tokio::time::timeout(Duration::from_secs(2), live.changed())
        .await
        .expect("timed out waiting for live route update")
        .expect("live route closed unexpectedly");
}

#[when("the current route revision is recorded")]
fn record_revision(w: &mut W) {
    w.recorded_revision = Some(active_route(w).snapshot().revision());
}

#[when("a weak reference and live view are taken from the first route")]
fn take_weak_and_live(w: &mut W) {
    let weak = active_route(w).downgrade();
    let live = active_route(w).live();
    w.weak = Some(weak);
    w.live = Some(live);
}

#[when("the first route handle is dropped")]
fn drop_first_route(w: &mut W) {
    w.route = None;
}

#[when("the first route's live view is dropped")]
fn drop_first_live(w: &mut W) {
    w.live = None;
}

#[when("the second route handle is dropped")]
fn drop_second_route(w: &mut W) {
    w.second_route = None;
}

#[when(expr = "relay {string} is added through the looked-up router handle")]
fn add_relay_via_lookup(w: &mut W, url: String) {
    w.looked_up
        .as_ref()
        .expect("look up router handle first")
        .add(relay(&url));
}

#[then("the route is finished")]
fn assert_finished(w: &mut W) {
    assert!(active_route(w).snapshot().finished());
}

#[then("the route is not finished")]
fn assert_not_finished(w: &mut W) {
    assert!(!active_route(w).snapshot().finished());
}

#[then("the route revision has increased")]
fn assert_revision_increased(w: &mut W) {
    let before = w.recorded_revision.expect("record revision first");
    let after = active_route(w).snapshot().revision();
    assert!(
        after.get() > before.get(),
        "expected {after:?} > {before:?}"
    );
}

#[then("the route selects relays")]
fn assert_selected_relays(w: &mut W, step: &Step) {
    let expected: Vec<RelayUrl> = step
        .table
        .as_ref()
        .expect("relays table required")
        .rows
        .iter()
        .skip(1)
        .map(|row| relay(row[0].trim()))
        .collect();
    let actual: Vec<RelayUrl> = active_route(w)
        .snapshot()
        .destinations()
        .iter()
        .map(|dest| dest.relay().clone())
        .collect();
    assert_eq!(actual, expected);
}

#[then("the route selects no relays")]
fn assert_no_relays(w: &mut W) {
    assert!(active_route(w).snapshot().destinations().is_empty());
}

#[then(expr = "relay {string} receives read filters for author sets")]
fn assert_relay_read_filters(w: &mut W, url: String, step: &Step) {
    let expected: BTreeSet<FilterSnapshot> = step
        .table
        .as_ref()
        .expect("author sets table required")
        .rows
        .iter()
        .skip(1)
        .map(|row| read_filter(parse_authors(&row[0])))
        .collect();
    let target = relay(&url);
    let snapshot = active_route(w).snapshot();
    let destination = snapshot
        .destinations()
        .iter()
        .find(|dest| dest.relay() == &target)
        .unwrap_or_else(|| panic!("relay {target} not selected"));
    let actual: BTreeSet<FilterSnapshot> = destination.filters().iter().cloned().collect();
    assert_eq!(actual, expected);
}

#[then(expr = "relay {string} receives no read filters")]
fn assert_relay_no_filters(w: &mut W, url: String) {
    let target = relay(&url);
    let snapshot = active_route(w).snapshot();
    let destination = snapshot
        .destinations()
        .iter()
        .find(|dest| dest.relay() == &target)
        .unwrap_or_else(|| panic!("relay {target} not selected"));
    assert!(destination.filters().is_empty());
}

#[then(expr = "extracting publication recipients returns {string}")]
fn assert_publication_recipients(w: &mut W, expected: String) {
    let event = w.published_event.as_ref().expect("publish event first");
    assert_eq!(recipients(event), parse_authors(&expected));
}

#[then("the routers received the publication event untouched")]
fn assert_event_untouched(w: &mut W) {
    let expected = w.published_event.as_ref().expect("publish event first");
    let seen = w.seen_publications.lock().unwrap();
    assert!(
        !seen.is_empty(),
        "expected at least one router to see the event"
    );
    assert!(seen.iter().all(|event| event == expected));
}

#[then(regex = r"^the tracker router has dropped (\d+) works?$")]
fn assert_tracker_drops(w: &mut W, expected: usize) {
    let tracker = w
        .tracker
        .as_ref()
        .expect("tracking router must be installed");
    assert_eq!(tracker.dropped_count(), expected);
}

#[then("the first route's weak reference cannot be upgraded")]
fn assert_weak_dead(w: &mut W) {
    assert!(
        w.weak
            .as_ref()
            .expect("take weak reference first")
            .upgrade()
            .is_none()
    );
}

#[then("looking up the shared router type returns the first installed instance")]
fn assert_router_lookup_first(w: &mut W) {
    let found = w
        .engine
        .router::<SharedRelayRouter>()
        .expect("SharedRelayRouter should be installed");
    assert_eq!(found.id, 1);
    w.looked_up = Some(found);
}

#[then("looking up an uninstalled router type returns none")]
fn assert_router_lookup_none(w: &mut W) {
    assert!(w.engine.router::<UninstalledRouter>().is_none());
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
