use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava::{Fava, PreparedRouter};
use fava_event_builder::{Draft, EventBuilder};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_live::{Changes, Value};
use fava_primitives::{Event, FilterSnapshot, PublicKey, RelayUrl, Tag, Tags};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay_pools::FavaRelayPools;
use fava_router_fallback::FallbackRouter;
use fava_routing::{
    Destination, FavaRouting, Route, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// Controlled earlier router standing in for routers listed before `FallbackRouter`.
#[derive(Clone)]
struct EarlierRouter(Arc<Value<Vec<Destination>>>);

impl Router for EarlierRouter {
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

#[derive(Default, World)]
struct W {
    temp_dir: Option<PathBuf>,
    fava: Option<Fava>,
    routing: Option<FavaRouting>,
    earlier: Option<Arc<Value<Vec<Destination>>>>,
    fallback: Option<FallbackRouter>,
    event: Option<Event>,
    open_route: Option<Route>,
    second_route: Option<Route>,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W")
            .field("has_fava", &self.fava.is_some())
            .field("has_fallback", &self.fallback.is_some())
            .field("has_open_route", &self.open_route.is_some())
            .field("has_second_route", &self.second_route.is_some())
            .finish()
    }
}

impl Drop for W {
    fn drop(&mut self) {
        if let Some(dir) = self.temp_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn parse_relay(url: &str) -> RelayUrl {
    RelayUrl::parse(url.trim()).expect("valid relay URL")
}

fn parse_relays(list: &str) -> Vec<RelayUrl> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(parse_relay)
        .collect()
}

fn key(name: &str) -> PublicKey {
    TestAccount::new(name.trim()).public_key()
}

fn parse_keys(list: &str) -> Vec<PublicKey> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(key)
        .collect()
}

fn author_filter(kind: u16, authors: impl IntoIterator<Item = PublicKey>) -> FilterSnapshot {
    FilterSnapshot::new().kind(kind).authors(authors)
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

fn selected_relays(route: &Route) -> BTreeSet<RelayUrl> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|destination| destination.relay().clone())
        .collect()
}

fn setup(w: &mut W, with_earlier: bool) {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "fava-router-fallback-bdd-{}-{id}",
        std::process::id()
    ));
    let store = JsonPublicationStore::new(&temp_dir);
    let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(1000).unwrap(),
    )));
    let pool = FavaRelayPools::builder(Arc::new(MockTransport::new()));

    let earlier = with_earlier.then(|| Arc::new(Value::new(Vec::new())));
    let mut prepared: Vec<PreparedRouter> = Vec::new();
    if let Some(earlier_value) = &earlier {
        let shared = Arc::clone(earlier_value);
        prepared.push(PreparedRouter::new(move |_| {
            EarlierRouter(Arc::clone(&shared))
        }));
    }
    prepared.push(FallbackRouter::build([]));

    let fava = Fava::builder(store, cache, pool)
        .routers(prepared)
        .build()
        .expect("build Fava with FallbackRouter");
    let fallback = fava
        .router::<FallbackRouter>()
        .expect("Fava::router::<FallbackRouter>() should return installed router");

    let routing = FavaRouting::new();
    let mut routers = Routers::new();
    if let Some(earlier_value) = &earlier {
        routers = routers.with(EarlierRouter(Arc::clone(earlier_value)));
    }
    routers = routers.with(fallback.clone());
    routing.install(routers);

    w.temp_dir = Some(temp_dir);
    w.fava = Some(fava);
    w.routing = Some(routing);
    w.earlier = earlier;
    w.fallback = Some(fallback);
}

fn push_earlier(w: &W, destination: Destination) {
    let earlier = w.earlier.as_ref().expect("earlier router not installed");
    let mut current = earlier.snapshot().as_ref().clone();
    current.push(destination);
    earlier.set(current).expect("earlier value open");
}

async fn push_earlier_and_wait(w: &W, destination: Destination) {
    let route = w.open_route.as_ref().expect("open route first");
    let mut changes = route.live().changes();
    push_earlier(w, destination);
    tokio::time::timeout(Duration::from_secs(2), changes.changed())
        .await
        .expect("timed out waiting for route update after earlier router change")
        .expect("route live view closed unexpectedly");
}

#[given("a routed setup with an earlier router and FallbackRouter installed last")]
fn setup_with_earlier(w: &mut W) {
    setup(w, true);
}

#[given("a routed setup with FallbackRouter installed")]
fn setup_fallback_only(w: &mut W) {
    setup(w, false);
}

#[given(expr = "the fallback router has relay {string}")]
fn given_fallback_relay(w: &mut W, relay: String) {
    w.fallback
        .as_ref()
        .expect("fallback router installed")
        .add(parse_relay(&relay));
}

#[given(expr = "the fallback router relays are set to {string}")]
fn given_fallback_relays_set(w: &mut W, relays: String) {
    w.fallback
        .as_ref()
        .expect("fallback router installed")
        .set(parse_relays(&relays));
}

#[given(expr = "the earlier router covers authors {string} on {string} for kind {int}")]
fn given_earlier_covers_authors(w: &mut W, authors: String, relay: String, kind: u16) {
    let keys = parse_keys(&authors);
    push_earlier(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: vec![author_filter(kind, keys.clone())],
            covers: keys.into_iter().collect(),
        },
    );
}

#[given(
    expr = "the earlier router emits {string} with empty covers for kind {int} by authors {string}"
)]
fn given_earlier_empty_covers_read(w: &mut W, relay: String, kind: u16, authors: String) {
    let keys = parse_keys(&authors);
    push_earlier(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: vec![author_filter(kind, keys)],
            covers: BTreeSet::new(),
        },
    );
}

#[given(expr = "the earlier router covers publication pubkeys {string} on {string}")]
fn given_earlier_covers_publication(w: &mut W, pubkeys: String, relay: String) {
    let keys = parse_keys(&pubkeys);
    push_earlier(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: Vec::new(),
            covers: keys.into_iter().collect(),
        },
    );
}

#[given(expr = "the earlier router emits {string} with empty covers for publication")]
fn given_earlier_empty_covers_publication(w: &mut W, relay: String) {
    push_earlier(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: Vec::new(),
            covers: BTreeSet::new(),
        },
    );
}

#[when(expr = "a routed read opens for kind {int} by authors {string}")]
fn when_read_opens(w: &mut W, kind: u16, authors: String) {
    let filter = author_filter(kind, parse_keys(&authors));
    let route = w
        .routing
        .as_ref()
        .expect("routing installed")
        .route(RouteRequest::read([filter]));
    w.open_route = Some(route);
}

#[when(expr = "a second routed read opens for kind {int} by authors {string}")]
fn when_second_read_opens(w: &mut W, kind: u16, authors: String) {
    let filter = author_filter(kind, parse_keys(&authors));
    let route = w
        .routing
        .as_ref()
        .expect("routing installed")
        .route(RouteRequest::read([filter]));
    w.second_route = Some(route);
}

#[when(expr = "a routed read opens for authorless kind {int}")]
fn when_authorless_read_opens(w: &mut W, kind: u16) {
    let filter = FilterSnapshot::new().kind(kind);
    let route = w
        .routing
        .as_ref()
        .expect("routing installed")
        .route(RouteRequest::read([filter]));
    w.open_route = Some(route);
}

#[when(expr = "a second routed read opens for authorless kind {int}")]
fn when_second_authorless_read_opens(w: &mut W, kind: u16) {
    let filter = FilterSnapshot::new().kind(kind);
    let route = w
        .routing
        .as_ref()
        .expect("routing installed")
        .route(RouteRequest::read([filter]));
    w.second_route = Some(route);
}

#[when(expr = "the earlier router carries authorless kind {int} on {string}")]
fn when_earlier_carries_authorless(w: &mut W, kind: u16, relay: String) {
    push_earlier(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: vec![FilterSnapshot::new().kind(kind)],
            covers: BTreeSet::new(),
        },
    );
}

#[when(
    expr = "the earlier router later discovers read coverage for authors {string} on {string} for kind {int}"
)]
async fn when_earlier_discovers_read(w: &mut W, authors: String, relay: String, kind: u16) {
    let keys = parse_keys(&authors);
    push_earlier_and_wait(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: vec![author_filter(kind, keys.clone())],
            covers: keys.into_iter().collect(),
        },
    )
    .await;
}

#[when(expr = "a routed publication opens for a kind {int} event by {word} tagging {string}")]
fn when_publication_opens(w: &mut W, kind: u16, author: String, tagged: String) {
    let tags = Tags::from_list(
        parse_keys(&tagged)
            .into_iter()
            .map(|pk| Tag::parse(["p", pk.to_hex().as_str()]).unwrap())
            .collect(),
    );
    let event = EventBuilder::new()
        .kind(kind)
        .set_content("hello")
        .add_tags(tags)
        .finalize(key(&author))
        .expect("finalize publication event");
    let route = w
        .routing
        .as_ref()
        .expect("routing installed")
        .route(RouteRequest::publication(event.clone()));
    w.event = Some(event);
    w.open_route = Some(route);
}

#[when("a second routed publication opens for the same event")]
fn when_second_publication_opens(w: &mut W) {
    let event = w.event.as_ref().expect("open first publication first");
    let route = w
        .routing
        .as_ref()
        .expect("routing installed")
        .route(RouteRequest::publication(event.clone()));
    w.second_route = Some(route);
}

#[when(expr = "the earlier router later discovers publication coverage for {string} on {string}")]
async fn when_earlier_discovers_publication(w: &mut W, pubkeys: String, relay: String) {
    let keys = parse_keys(&pubkeys);
    push_earlier_and_wait(
        w,
        Destination {
            relay: parse_relay(&relay),
            filters: Vec::new(),
            covers: keys.into_iter().collect(),
        },
    )
    .await;
}

#[when(expr = "relay {string} is added to the fallback router")]
async fn when_fallback_add(w: &mut W, relay: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let mut changes = route.live().changes();
    w.fallback
        .as_ref()
        .expect("fallback router installed")
        .add(parse_relay(&relay));
    tokio::time::timeout(Duration::from_secs(2), changes.changed())
        .await
        .expect("timed out waiting for route update after fallback.add")
        .expect("route live view closed unexpectedly");
}

#[when(expr = "relay {string} is removed from the fallback router")]
fn when_fallback_remove(w: &mut W, relay: String) {
    w.fallback
        .as_ref()
        .expect("fallback router installed")
        .remove(&parse_relay(&relay));
}

#[when(expr = "the fallback router relays are replaced with {string}")]
async fn when_fallback_replace(w: &mut W, relays: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let mut changes = route.live().changes();
    w.fallback
        .as_ref()
        .expect("fallback router installed")
        .set(parse_relays(&relays));
    tokio::time::timeout(Duration::from_secs(2), changes.changed())
        .await
        .expect("timed out waiting for route update after fallback.set")
        .expect("route live view closed unexpectedly");
}

#[then("the fallback router has no relays")]
fn then_fallback_empty(w: &mut W) {
    let from_fava = w
        .fava
        .as_ref()
        .expect("fava built")
        .router::<FallbackRouter>()
        .expect("fallback installed");
    assert!(from_fava.relays().snapshot().is_empty());
}

#[then(expr = "the fallback router relays are {string}")]
fn then_fallback_relays(w: &mut W, expected: String) {
    let expected_set: BTreeSet<RelayUrl> = parse_relays(&expected).into_iter().collect();
    let from_fava = w
        .fava
        .as_ref()
        .expect("fava built")
        .router::<FallbackRouter>()
        .expect("fallback installed");
    assert_eq!(from_fava.relays().snapshot().as_ref(), &expected_set);
}

#[then("the open route has no destinations")]
fn then_open_route_empty(w: &mut W) {
    let route = w.open_route.as_ref().expect("open route first");
    assert!(route.snapshot().destinations().is_empty());
}

#[then(expr = "the open route sends kind {int} for authors {string} to {string}")]
fn then_open_route_sends_authors(w: &mut W, kind: u16, authors: String, relay: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let expected = author_filter(kind, parse_keys(&authors));
    assert_eq!(filters_on(route, &parse_relay(&relay)), vec![expected]);
}

#[then(expr = "the second route sends kind {int} for authors {string} to {string}")]
fn then_second_route_sends_authors(w: &mut W, kind: u16, authors: String, relay: String) {
    let route = w.second_route.as_ref().expect("open second route first");
    let expected = author_filter(kind, parse_keys(&authors));
    assert_eq!(filters_on(route, &parse_relay(&relay)), vec![expected]);
}

#[then(expr = "the open route sends authorless kind {int} to {string}")]
fn then_open_route_sends_authorless(w: &mut W, kind: u16, relay: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let expected = FilterSnapshot::new().kind(kind);
    assert_eq!(filters_on(route, &parse_relay(&relay)), vec![expected]);
}

#[then(expr = "the second route sends authorless kind {int} to {string}")]
fn then_second_route_sends_authorless(w: &mut W, kind: u16, relay: String) {
    let route = w.second_route.as_ref().expect("open second route first");
    let expected = FilterSnapshot::new().kind(kind);
    assert_eq!(filters_on(route, &parse_relay(&relay)), vec![expected]);
}

#[then(expr = "the open route does not select {string}")]
fn then_open_route_not_selected(w: &mut W, relay: String) {
    let route = w.open_route.as_ref().expect("open route first");
    assert!(!selected_relays(route).contains(&parse_relay(&relay)));
}

#[then(expr = "the second route does not select {string}")]
fn then_second_route_not_selected(w: &mut W, relay: String) {
    let route = w.second_route.as_ref().expect("open second route first");
    assert!(!selected_relays(route).contains(&parse_relay(&relay)));
}

#[then(expr = "the open route still selects {string}")]
fn then_open_route_still_selects(w: &mut W, relay: String) {
    let route = w.open_route.as_ref().expect("open route first");
    assert!(selected_relays(route).contains(&parse_relay(&relay)));
}

#[then(expr = "the open route selects relays {string}")]
fn then_open_route_relays(w: &mut W, relays: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let expected: BTreeSet<RelayUrl> = parse_relays(&relays).into_iter().collect();
    assert_eq!(selected_relays(route), expected);
}

#[then(expr = "the second route selects relays {string}")]
fn then_second_route_relays(w: &mut W, relays: String) {
    let route = w.second_route.as_ref().expect("open second route first");
    let expected: BTreeSet<RelayUrl> = parse_relays(&relays).into_iter().collect();
    assert_eq!(selected_relays(route), expected);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
