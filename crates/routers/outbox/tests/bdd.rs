use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::Fava;
use fava_event_builder::{Draft, EventBuilder};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{
    Event, FilterSnapshot, KIND_RELAY_LIST, PublicKey, RelayUrl, SingleLetterTag, Tag, Timestamp,
};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay_pools::FavaRelayPools;
use fava_router_outbox::OutboxRouter;
use fava_routing::{FavaRouting, Route, RouteRequest, Routers};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
static NEXT_EVENT_TS: AtomicU64 = AtomicU64::new(100);

#[derive(Default, World)]
struct W {
    temp_dir: Option<PathBuf>,
    transport: Option<MockTransport>,
    fava: Option<Fava>,
    routing: Option<FavaRouting>,
    outbox: Option<OutboxRouter>,
    open_route: Option<Route>,
    second_route: Option<Route>,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W")
            .field("has_fava", &self.fava.is_some())
            .field("has_outbox", &self.outbox.is_some())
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

fn account(name: &str) -> TestAccount {
    TestAccount::new(name.trim())
}

fn key(name: &str) -> PublicKey {
    account(name).public_key()
}

fn parse_keys(list: &str) -> BTreeSet<PublicKey> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(key)
        .collect()
}

fn next_timestamp() -> Timestamp {
    Timestamp::from_secs(NEXT_EVENT_TS.fetch_add(1, Ordering::Relaxed))
}

fn setup(w: &mut W, indexers: Vec<RelayUrl>) {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "fava-router-outbox-bdd-{}-{id}",
        std::process::id()
    ));
    let transport = MockTransport::new();
    let store = JsonPublicationStore::new(&temp_dir);
    let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(1000).unwrap(),
    )));
    let pool = FavaRelayPools::builder(Arc::new(transport.clone()));

    let fava = Fava::builder(store, cache, pool)
        .routers([OutboxRouter::builder(indexers).build()])
        .build()
        .expect("build Fava with OutboxRouter");
    let outbox = fava
        .router::<OutboxRouter>()
        .expect("Fava::router::<OutboxRouter>() should return installed router");

    let routing = FavaRouting::new();
    routing.install(Routers::new().with(outbox.clone()));

    w.temp_dir = Some(temp_dir);
    w.transport = Some(transport);
    w.fava = Some(fava);
    w.routing = Some(routing);
    w.outbox = Some(outbox);
    w.open_route = None;
    w.second_route = None;
}

async fn signed_relay_list(author: &str, entries: &[(RelayUrl, Option<&str>)]) -> Event {
    let signer = account(author);
    let mut builder = EventBuilder::new()
        .kind(KIND_RELAY_LIST)
        .created_at(next_timestamp());
    for (relay, marker) in entries {
        let tag = match marker {
            Some(m) => Tag::parse(["r", relay.as_str(), m]).unwrap(),
            None => Tag::parse(["r", relay.as_str()]).unwrap(),
        };
        builder = builder.tag(tag);
    }
    let unsigned = builder.finalize(signer.public_key()).unwrap();
    signer.sign(unsigned).await
}

fn publication_event(kind: u16, author: &str, tagged: &BTreeSet<PublicKey>) -> Event {
    let mut builder = EventBuilder::new()
        .kind(kind)
        .set_content("bdd")
        .created_at(next_timestamp());
    for recipient in tagged {
        builder = builder.tag(Tag::parse(["p", &recipient.to_hex()]).unwrap());
    }
    builder.finalize(key(author)).unwrap()
}

fn selected_relays(route: &Route) -> BTreeSet<RelayUrl> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|destination| destination.relay().clone())
        .collect()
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

async fn wait_until_finished(route: &Route) {
    let mut state = route.live();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !state.snapshot().finished() {
            state
                .changed()
                .await
                .expect("route live view closed unexpectedly");
        }
    })
    .await
    .expect("timed out waiting for outbox route discovery to finish");
}

async fn wait_for_relay_on(route: &Route, relay: &RelayUrl) {
    let mut state = route.live();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !state
            .snapshot()
            .destinations()
            .iter()
            .any(|destination| destination.relay() == relay)
        {
            state
                .changed()
                .await
                .expect("route live view closed unexpectedly");
        }
    })
    .await
    .expect("timed out waiting for route to include relay");
}

fn reqs_for_indexer(transport: &MockTransport, indexer: &RelayUrl) -> Vec<Vec<FilterSnapshot>> {
    transport
        .reqs()
        .into_iter()
        .filter(|(url, _, _)| url == indexer)
        .map(|(_, _, filters)| filters)
        .collect()
}

#[given(expr = "OutboxRouter installed with indexers {string}")]
fn given_outbox_with_indexers(w: &mut W, indexers: String) {
    setup(w, parse_relays(&indexers));
}

#[given("OutboxRouter installed with no indexers")]
fn given_outbox_with_no_indexers(w: &mut W) {
    setup(w, Vec::new());
}

#[given(expr = "indexer {string} holds {word}'s relay list")]
async fn given_indexer_holds_relay_list_table(
    w: &mut W,
    indexer: String,
    author: String,
    step: &Step,
) {
    let table = step.table.as_ref().expect("relay list step needs a table");
    let mut entries = Vec::new();
    for row in table.rows.iter().skip(1) {
        let [url, marker] = row.as_slice() else {
            panic!("relay list row must have | relay | marker |");
        };
        let parsed_marker = match marker.trim() {
            "read" => Some("read"),
            "write" => Some("write"),
            "both" | "" => None,
            other => panic!("unknown relay marker {other}"),
        };
        entries.push((parse_relay(url), parsed_marker));
    }
    let event = signed_relay_list(&author, &entries).await;
    w.transport
        .as_ref()
        .expect("transport initialized")
        .relay(&parse_relay(&indexer))
        .store([event]);
}

#[given(expr = "indexer {string} holds {word}'s write relays {string}")]
async fn given_indexer_holds_write_relays(
    w: &mut W,
    indexer: String,
    author: String,
    relays: String,
) {
    let entries: Vec<_> = parse_relays(&relays)
        .into_iter()
        .map(|relay| (relay, Some("write")))
        .collect();
    let event = signed_relay_list(&author, &entries).await;
    w.transport
        .as_ref()
        .expect("transport initialized")
        .relay(&parse_relay(&indexer))
        .store([event]);
}

#[given(expr = "indexer {string} holds {word}'s read relays {string}")]
async fn given_indexer_holds_read_relays(
    w: &mut W,
    indexer: String,
    author: String,
    relays: String,
) {
    let entries: Vec<_> = parse_relays(&relays)
        .into_iter()
        .map(|relay| (relay, Some("read")))
        .collect();
    let event = signed_relay_list(&author, &entries).await;
    w.transport
        .as_ref()
        .expect("transport initialized")
        .relay(&parse_relay(&indexer))
        .store([event]);
}

#[given(expr = "{word}'s relay list is already resolved in OutboxRouter memory")]
async fn given_author_resolved_in_memory(w: &mut W, author: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let warm = routing.route(RouteRequest::read([FilterSnapshot::new()
        .kind(1)
        .author(key(&author))]));
    wait_until_finished(&warm).await;
}

#[given(expr = "relay lists for {string} are already resolved in OutboxRouter memory")]
async fn given_authors_resolved_in_memory(w: &mut W, authors: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let warm = routing.route(RouteRequest::read([FilterSnapshot::new()
        .kind(1)
        .authors(parse_keys(&authors))]));
    wait_until_finished(&warm).await;
}

#[given(expr = "indexer {string} becomes silent")]
fn given_indexer_becomes_silent(w: &mut W, indexer: String) {
    w.transport
        .as_ref()
        .expect("transport initialized")
        .relay(&parse_relay(&indexer))
        .silent(true);
}

#[given(expr = "author_max_write_relays is set to {int}")]
#[when(expr = "author_max_write_relays is set to {int}")]
fn set_author_max_write_relays(w: &mut W, max: usize) {
    let outbox = w.outbox.as_ref().expect("outbox installed");
    outbox.set_author_max_write_relays(Some(max));
    assert_eq!(outbox.author_max_write_relays(), Some(max));
}

#[when("author_max_write_relays is cleared")]
fn clear_author_max_write_relays(w: &mut W) {
    let outbox = w.outbox.as_ref().expect("outbox installed");
    outbox.set_author_max_write_relays(None);
    assert_eq!(outbox.author_max_write_relays(), None);
}

#[when(expr = "a routed read opens for kind {int} by authors {string}")]
fn when_routed_read_opens(w: &mut W, kind: u16, authors: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let filter = FilterSnapshot::new()
        .kind(kind)
        .authors(parse_keys(&authors));
    w.open_route = Some(routing.route(RouteRequest::read([filter])));
}

#[when(expr = "a second routed read opens for kind {int} by authors {string}")]
fn when_second_routed_read_opens(w: &mut W, kind: u16, authors: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let filter = FilterSnapshot::new()
        .kind(kind)
        .authors(parse_keys(&authors));
    w.second_route = Some(routing.route(RouteRequest::read([filter])));
}

#[when(expr = "a routed read opens for kind {int} tagged #p {string}")]
fn when_routed_tagged_p_read_opens(w: &mut W, kind: u16, tagged: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let mut filter = FilterSnapshot::new().kind(kind);
    filter.generic_tags.insert(
        SingleLetterTag::LOWERCASE_P,
        parse_keys(&tagged)
            .into_iter()
            .map(|pk| pk.to_hex())
            .collect(),
    );
    w.open_route = Some(routing.route(RouteRequest::read([filter])));
}

#[when(expr = "a routed publication opens for kind {int} by {word}")]
fn when_routed_publication_opens(w: &mut W, kind: u16, author: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let event = publication_event(kind, &author, &BTreeSet::new());
    w.open_route = Some(routing.route(RouteRequest::publication(event)));
}

#[when(expr = "a second routed publication opens for kind {int} by {word}")]
fn when_second_routed_publication_opens(w: &mut W, kind: u16, author: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let event = publication_event(kind, &author, &BTreeSet::new());
    w.second_route = Some(routing.route(RouteRequest::publication(event)));
}

#[when(expr = "a routed publication opens for kind {int} by {word} tagging {string}")]
fn when_routed_publication_tagging_opens(w: &mut W, kind: u16, author: String, tagged: String) {
    let routing = w.routing.as_ref().expect("routing initialized");
    let event = publication_event(kind, &author, &parse_keys(&tagged));
    w.open_route = Some(routing.route(RouteRequest::publication(event)));
}

#[when("discovery finishes on the open route")]
async fn when_open_route_finishes(w: &mut W) {
    let route = w.open_route.as_ref().expect("open route first");
    wait_until_finished(route).await;
}

#[when("discovery finishes on the second route")]
async fn when_second_route_finishes(w: &mut W) {
    let route = w.second_route.as_ref().expect("open second route first");
    wait_until_finished(route).await;
}

#[when(expr = "the open route updates to include {string}")]
async fn when_open_route_updates_to_include(w: &mut W, relay: String) {
    let route = w.open_route.as_ref().expect("open route first");
    wait_for_relay_on(route, &parse_relay(&relay)).await;
}

#[when(expr = "indexer {string} pushes {word}'s read relays {string}")]
async fn when_indexer_pushes_read_relays(
    w: &mut W,
    indexer: String,
    author: String,
    relays: String,
) {
    let transport = w.transport.as_ref().expect("transport initialized");
    let relay = transport.relay(&parse_relay(&indexer));
    tokio::time::timeout(Duration::from_secs(2), async {
        while relay.held() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("timed out waiting for silent indexer to hold lookup REQ");

    let entries: Vec<_> = parse_relays(&relays)
        .into_iter()
        .map(|r| (r, Some("read")))
        .collect();
    let event = signed_relay_list(&author, &entries).await;
    relay.store([event]);
    relay.silent(false);
    relay.answer_held().await;
}

#[when("both indexers have received the lookup REQ")]
async fn when_both_indexers_received_req(w: &mut W) {
    let transport = w.transport.as_ref().expect("transport initialized");
    let outbox = w.outbox.as_ref().expect("outbox installed");
    let expected = outbox.relays().snapshot().as_ref().clone();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let asked: BTreeSet<RelayUrl> = transport
                .reqs()
                .into_iter()
                .map(|(url, _, _)| url)
                .collect();
            if expected.is_subset(&asked) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("timed out waiting for all indexers to receive lookup REQ");
    tokio::time::sleep(Duration::from_millis(50)).await;
}

#[when(expr = "indexer {string} is added to the outbox router")]
fn when_indexer_added(w: &mut W, indexer: String) {
    w.outbox
        .as_ref()
        .expect("outbox installed")
        .add(parse_relay(&indexer));
}

#[when(expr = "indexer {string} is removed from the outbox router")]
fn when_indexer_removed(w: &mut W, indexer: String) {
    w.outbox
        .as_ref()
        .expect("outbox installed")
        .remove(&parse_relay(&indexer));
}

#[when(expr = "the outbox router indexers are replaced with {string}")]
fn when_indexers_replaced(w: &mut W, indexers: String) {
    w.outbox
        .as_ref()
        .expect("outbox installed")
        .set(parse_relays(&indexers));
}

#[then(expr = "indexer {string} received a kind 10002 REQ for {string}")]
fn then_indexer_received_relay_list_req(w: &mut W, indexer: String, authors: String) {
    let transport = w.transport.as_ref().expect("transport initialized");
    let expected = FilterSnapshot::new()
        .kind(KIND_RELAY_LIST)
        .authors(parse_keys(&authors));
    let reqs = reqs_for_indexer(transport, &parse_relay(&indexer));
    assert!(
        reqs.iter()
            .any(|filters| filters.iter().any(|filter| filter == &expected)),
        "expected kind 10002 REQ {expected:?} on {indexer}, saw {reqs:?}"
    );
}

#[then(expr = "indexer {string} has received {int} REQ in total")]
fn then_indexer_req_count(w: &mut W, indexer: String, expected: usize) {
    let transport = w.transport.as_ref().expect("transport initialized");
    let actual = reqs_for_indexer(transport, &parse_relay(&indexer)).len();
    assert_eq!(actual, expected, "unexpected REQ count on {indexer}");
}

#[then("no indexer REQ has been sent")]
fn then_no_indexer_req_sent(w: &mut W) {
    let transport = w.transport.as_ref().expect("transport initialized");
    assert!(
        transport.reqs().is_empty(),
        "expected zero REQs, saw {:?}",
        transport.reqs()
    );
}

#[then(expr = "the open route selects relays {string}")]
#[then(expr = "immediately the open route selects relays {string}")]
fn then_open_route_selects(w: &mut W, expected: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let expected: BTreeSet<RelayUrl> = parse_relays(&expected).into_iter().collect();
    assert_eq!(selected_relays(route), expected);
}

#[then(expr = "the second route selects relays {string}")]
fn then_second_route_selects(w: &mut W, expected: String) {
    let route = w.second_route.as_ref().expect("open second route first");
    let expected: BTreeSet<RelayUrl> = parse_relays(&expected).into_iter().collect();
    assert_eq!(selected_relays(route), expected);
}

#[then("the open route has no destinations")]
fn then_open_route_empty(w: &mut W) {
    let route = w.open_route.as_ref().expect("open route first");
    assert!(
        route.snapshot().destinations().is_empty(),
        "expected no destinations, got {:?}",
        selected_relays(route)
    );
}

#[then("the second route has no destinations")]
fn then_second_route_empty(w: &mut W) {
    let route = w.second_route.as_ref().expect("open second route first");
    assert!(
        route.snapshot().destinations().is_empty(),
        "expected no destinations, got {:?}",
        selected_relays(route)
    );
}

#[then("the open route is not yet finished")]
fn then_open_route_unfinished(w: &mut W) {
    let route = w.open_route.as_ref().expect("open route first");
    assert!(!route.snapshot().finished(), "expected route unfinished");
}

#[then(expr = "on the open route {string} receives kind {int} for authors {string}")]
fn then_open_route_relay_filter_authors(w: &mut W, relay: String, kind: u16, authors: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let expected = vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_keys(&authors)),
    ];
    assert_eq!(filters_on(route, &parse_relay(&relay)), expected);
}

#[then(expr = "on the open route {string} receives kind {int} tagged #p {string}")]
fn then_open_route_relay_filter_tagged_p(w: &mut W, relay: String, kind: u16, tagged: String) {
    let route = w.open_route.as_ref().expect("open route first");
    let mut expected = FilterSnapshot::new().kind(kind);
    expected.generic_tags.insert(
        SingleLetterTag::LOWERCASE_P,
        parse_keys(&tagged)
            .into_iter()
            .map(|pk| pk.to_hex())
            .collect(),
    );
    assert_eq!(filters_on(route, &parse_relay(&relay)), vec![expected]);
}

#[then("the outbox router's relays are empty")]
fn then_outbox_relays_empty(w: &mut W) {
    let outbox = w.outbox.as_ref().expect("outbox installed");
    assert!(outbox.relays().snapshot().is_empty());
}

#[then(expr = "the outbox router's relays are {string}")]
fn then_outbox_relays_are(w: &mut W, expected: String) {
    let outbox = w.outbox.as_ref().expect("outbox installed");
    let expected: BTreeSet<RelayUrl> = parse_relays(&expected).into_iter().collect();
    assert_eq!(outbox.relays().snapshot().as_ref(), &expected);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
