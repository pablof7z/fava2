use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava_event_model::EventInput;
use fava_live::Live;
use fava_primitives::{FilterSnapshot, PublicKey, RelayUrl};
use fava_relay::{Connection, Relay, RelayAuthState, Req, ReqOptions, ReqState};
use fava_relay_pools::FavaRelayPools;
use fava_transport_mock::MockTransport;
use tokio::time::timeout;

#[derive(Default, World)]
struct W {
    pools: BTreeMap<String, FavaRelayPools>,
    transports: BTreeMap<String, MockTransport>,
    relays: BTreeMap<String, Relay>,
    requests: BTreeMap<String, Req>,
    recorded_connections: BTreeMap<String, Live<Connection>>,
    relays_observer: Option<Live<Arc<[Relay]>>>,
    relays_revision: Option<u64>,
    open_requests_observer: Option<Live<usize>>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("pools", &self.pools.keys().collect::<Vec<_>>())
            .field("relays", &self.relays.keys().collect::<Vec<_>>())
            .finish()
    }
}

fn noop_input() -> EventInput {
    EventInput {
        record: Arc::new(|_, _| {}),
        settled: Arc::new(|task| task()),
    }
}

fn parse_url(text: &str) -> RelayUrl {
    RelayUrl::parse(text).expect("valid relay url")
}

fn account_key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "charlie" => 3,
        "dave" => 4,
        "eve" => 5,
        other => panic!("unknown test account {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

fn parse_connection_state(name: &str) -> Connection {
    match name {
        "Disconnected" => Connection::Disconnected,
        "Connecting" => Connection::Connecting,
        "Connected" => Connection::Connected,
        "Retrying" => Connection::Retrying,
        other => panic!("unknown connection state {other}"),
    }
}

fn parse_auth_state(name: &str) -> RelayAuthState {
    if name == "Unauthenticated" {
        return RelayAuthState::Unauthenticated;
    }
    if name == "Requested" {
        return RelayAuthState::Requested;
    }
    if let Some(account) = name
        .strip_prefix("Authenticating(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return RelayAuthState::Authenticating(account_key(account));
    }
    if let Some(account) = name
        .strip_prefix("Authenticated(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return RelayAuthState::Authenticated(account_key(account));
    }
    if let Some(reason) = name
        .strip_prefix("Rejected(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return RelayAuthState::Rejected(reason.to_string());
    }
    panic!("unknown auth state {name}");
}

fn create_pool(w: &mut W, name: String, req_debounce: Option<Duration>, silent: bool) {
    let transport = MockTransport::new();
    if silent {
        transport.silent(true);
    }
    let mut builder = FavaRelayPools::builder(Arc::new(transport.clone()));
    if let Some(debounce) = req_debounce {
        builder = builder.req_debounce(debounce);
    }
    let pool = builder.build(noop_input());
    w.transports.insert(name.clone(), transport);
    w.pools.insert(name, pool);
}

fn pool<'a>(w: &'a W, name: &str) -> &'a FavaRelayPools {
    w.pools
        .get(name)
        .unwrap_or_else(|| panic!("unknown pool {name}"))
}

fn transport<'a>(w: &'a W, name: &str) -> &'a MockTransport {
    w.transports
        .get(name)
        .unwrap_or_else(|| panic!("unknown transport for pool {name}"))
}

fn relay<'a>(w: &'a W, name: &str) -> &'a Relay {
    w.relays
        .get(name)
        .unwrap_or_else(|| panic!("unknown relay handle {name}"))
}

fn request<'a>(w: &'a W, name: &str) -> &'a Req {
    w.requests
        .get(name)
        .unwrap_or_else(|| panic!("unknown request {name}"))
}

async fn wait_for_connection(relay: &Relay, expected: Connection) {
    let mut state = relay.connection();
    timeout(Duration::from_secs(2), async {
        while *state.snapshot() != expected {
            state.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "relay did not reach {expected:?}; current {:?}",
            *state.snapshot()
        )
    });
}

async fn wait_for_req_active(req: &Req) {
    let mut progress = req.progress();
    timeout(Duration::from_secs(2), async {
        while progress.snapshot().state != ReqState::Active {
            progress.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "request did not reach Active; current {:?}",
            progress.snapshot().state
        )
    });
}

#[given(expr = "a relay pool {string}")]
fn given_pool(w: &mut W, name: String) {
    create_pool(w, name, None, false);
}

#[given(expr = "a silent relay pool {string}")]
fn given_silent_pool(w: &mut W, name: String) {
    create_pool(w, name, None, true);
}

#[given(expr = "a relay pool {string} with req_debounce {int} ms")]
fn given_pool_with_debounce(w: &mut W, name: String, ms: u64) {
    create_pool(w, name, Some(Duration::from_millis(ms)), false);
}

#[given(expr = "relay {string} is offline on pool {string}")]
fn given_relay_offline(w: &mut W, url: String, pool_name: String) {
    transport(w, &pool_name).offline(&parse_url(&url), true);
}

#[given(expr = "a live relays observer on pool {string}")]
fn given_relays_observer(w: &mut W, pool_name: String) {
    w.relays_observer = Some(pool(w, &pool_name).relays());
}

#[given(expr = "a live open_requests observer on pool {string}")]
fn given_open_requests_observer(w: &mut W, pool_name: String) {
    w.open_requests_observer = Some(pool(w, &pool_name).open_requests());
}

#[when(expr = "pool {string} looks up relay {string} as {string}")]
fn lookup_relay(w: &mut W, pool_name: String, url: String, handle_name: String) {
    let handle = pool(w, &pool_name).relay(parse_url(&url), None);
    w.relays.insert(handle_name, handle);
}

#[when(expr = "pool {string} looks up relay {string} for account {string} as {string}")]
fn lookup_relay_for_account(
    w: &mut W,
    pool_name: String,
    url: String,
    account: String,
    handle_name: String,
) {
    let handle = pool(w, &pool_name).relay(parse_url(&url), Some(account_key(&account)));
    w.relays.insert(handle_name, handle);
}

#[when(expr = "a clone of pool {string} looks up relay {string} as {string}")]
fn lookup_relay_on_clone(w: &mut W, pool_name: String, url: String, handle_name: String) {
    let cloned = pool(w, &pool_name).clone();
    let handle = cloned.relay(parse_url(&url), None);
    w.relays.insert(handle_name, handle);
}

#[when(expr = "pool {string} looks up {int} distinct remote relays")]
fn lookup_many_relays(w: &mut W, pool_name: String, count: usize) {
    let p = pool(w, &pool_name).clone();
    for i in 0..count {
        let url = parse_url(&format!("wss://relay-{i}.example"));
        let _ = p.relay(url, None);
    }
}

#[when(expr = "handle {string} transitions to auth state {string}")]
fn set_relay_auth(w: &mut W, handle_name: String, state_name: String) {
    relay(w, &handle_name).set_authentication_for_test(parse_auth_state(&state_name));
}

#[when(expr = "handle {string} opens a kind {int} request as {string}")]
fn open_request(w: &mut W, handle_name: String, kind: u16, req_name: String) {
    let req = relay(w, &handle_name).request(
        vec![FilterSnapshot::new().kind(kind)],
        ReqOptions::default(),
    );
    w.requests.insert(req_name, req);
}

#[when(expr = "handle {string} opens an ungrouped kind {int} request as {string}")]
fn open_ungrouped_request(w: &mut W, handle_name: String, kind: u16, req_name: String) {
    let req = relay(w, &handle_name).request(
        vec![FilterSnapshot::new().kind(kind)],
        ReqOptions {
            groupable: false,
            ..Default::default()
        },
    );
    w.requests.insert(req_name, req);
}

#[when(expr = "request {string} is dropped")]
fn drop_request(w: &mut W, req_name: String) {
    w.requests
        .remove(&req_name)
        .unwrap_or_else(|| panic!("unknown request {req_name}"));
}

#[when(expr = "handle {string} records its connection identity as {string}")]
fn record_connection_identity(w: &mut W, handle_name: String, key: String) {
    let conn_live = relay(w, &handle_name).connection();
    w.recorded_connections.insert(key, conn_live);
}

#[when(expr = "handle {string} is dropped")]
async fn drop_relay_handle(w: &mut W, handle_name: String) {
    w.relays
        .remove(&handle_name)
        .unwrap_or_else(|| panic!("unknown relay handle {handle_name}"));
    tokio::task::yield_now().await;
}

#[when(expr = "pool {string} is dropped")]
async fn drop_pool(w: &mut W, pool_name: String) {
    w.pools
        .remove(&pool_name)
        .unwrap_or_else(|| panic!("unknown pool {pool_name}"));
    tokio::task::yield_now().await;
}

#[when(expr = "{int} milliseconds elapse")]
async fn sleep_ms(_w: &mut W, ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

#[when("the live relays observer records its revision")]
fn record_relays_revision(w: &mut W) {
    let observer = w
        .relays_observer
        .as_ref()
        .expect("install a live relays observer first");
    w.relays_revision = Some(observer.revision());
}

#[when(expr = "pool {string} relays list is snapshotted")]
fn snapshot_relays(w: &mut W, pool_name: String) {
    let _ = pool(w, &pool_name).relays().snapshot();
}

#[when(expr = "pool {string} calls check_connections")]
fn call_check_connections(w: &mut W, pool_name: String) {
    pool(w, &pool_name).check_connections();
}

#[then(expr = "pool {string} transport has {int} liveness check for {string}")]
#[then(expr = "pool {string} transport has {int} liveness checks for {string}")]
fn transport_liveness_checks(w: &mut W, pool_name: String, expected: usize, url: String) {
    let actual = transport(w, &pool_name)
        .relay(&parse_url(&url))
        .liveness_checks();
    assert_eq!(actual, expected);
}

#[then(expr = "handles {string} and {string} refer to the same relay")]
fn handles_same_relay(w: &mut W, first: String, second: String) {
    assert!(
        relay(w, &first)
            .connection()
            .ptr_eq(&relay(w, &second).connection()),
        "expected {first} and {second} to share one Relay"
    );
}

#[then(expr = "handles {string} and {string} refer to different relays")]
fn handles_different_relays(w: &mut W, first: String, second: String) {
    assert!(
        !relay(w, &first)
            .connection()
            .ptr_eq(&relay(w, &second).connection()),
        "expected {first} and {second} to be distinct Relay handles"
    );
}

#[then(expr = "handle {string} matches recorded connection identity {string}")]
fn handle_matches_recorded(w: &mut W, handle_name: String, key: String) {
    let recorded = w
        .recorded_connections
        .get(&key)
        .unwrap_or_else(|| panic!("no recorded connection identity {key}"));
    assert!(
        recorded.ptr_eq(&relay(w, &handle_name).connection()),
        "expected {handle_name} to reuse recorded Relay identity {key}"
    );
}

#[then(expr = "pool {string} holds {int} known relay")]
#[then(expr = "pool {string} holds {int} known relays")]
fn pool_holds_count(w: &mut W, pool_name: String, expected: usize) {
    let actual = pool(w, &pool_name).relays().snapshot().len();
    assert_eq!(actual, expected);
}

#[then(expr = "pool {string} relays list contains {string}")]
fn pool_relays_contains(w: &mut W, pool_name: String, url: String) {
    let key = parse_url(&url);
    assert!(
        pool(w, &pool_name)
            .relays()
            .snapshot()
            .iter()
            .any(|r| r.url() == &key),
        "expected pool {pool_name} relays list to contain {url}"
    );
}

#[then(expr = "pool {string} relay {string} has connection state {string}")]
fn pool_relay_has_state(w: &mut W, pool_name: String, url: String, state_name: String) {
    let key = parse_url(&url);
    let list = pool(w, &pool_name).relays().snapshot();
    let r = list
        .iter()
        .find(|r| r.url() == &key)
        .unwrap_or_else(|| panic!("relay {url} not found in pool {pool_name}"));
    assert_eq!(
        *r.connection().snapshot(),
        parse_connection_state(&state_name)
    );
}

#[then(expr = "handle {string} has connection state {string}")]
fn handle_has_state(w: &mut W, handle_name: String, state_name: String) {
    assert_eq!(
        *relay(w, &handle_name).connection().snapshot(),
        parse_connection_state(&state_name)
    );
}

#[then(expr = "handle {string} has auth state {string}")]
fn handle_has_auth_state(w: &mut W, handle_name: String, state_name: String) {
    assert_eq!(
        *relay(w, &handle_name).authentication().snapshot(),
        parse_auth_state(&state_name)
    );
}

#[then(expr = "handle {string} reaches connection state {string}")]
async fn handle_reaches_state(w: &mut W, handle_name: String, state_name: String) {
    wait_for_connection(relay(w, &handle_name), parse_connection_state(&state_name)).await;
}

#[then(expr = "request {string} is active")]
async fn request_is_active(w: &mut W, req_name: String) {
    wait_for_req_active(request(w, &req_name)).await;
}

#[then(expr = "pool {string} transport has {int} connect attempt for {string}")]
#[then(expr = "pool {string} transport has {int} connect attempts for {string}")]
fn transport_connect_attempts(w: &mut W, pool_name: String, expected: usize, url: String) {
    let actual = transport(w, &pool_name).relay(&parse_url(&url)).connects();
    assert_eq!(actual, expected);
}

#[then(expr = "pool {string} transport has {int} open session for {string}")]
#[then(expr = "pool {string} transport has {int} open sessions for {string}")]
fn transport_open_sessions(w: &mut W, pool_name: String, expected: usize, url: String) {
    let actual = transport(w, &pool_name)
        .relay(&parse_url(&url))
        .sessions()
        .len();
    assert_eq!(actual, expected);
}

#[then(expr = "pool {string} transport has written {int} REQ message")]
#[then(expr = "pool {string} transport has written {int} REQ messages")]
fn transport_written_reqs(w: &mut W, pool_name: String, expected: usize) {
    let actual = transport(w, &pool_name).reqs().len();
    assert_eq!(actual, expected);
}

#[then("the live relays observer starts empty")]
fn live_relays_starts_empty(w: &mut W) {
    let observer = w
        .relays_observer
        .as_ref()
        .expect("install a live relays observer first");
    assert!(observer.snapshot().is_empty());
}

#[then(expr = "the live relays observer publishes an update containing {string}")]
async fn live_relays_publishes_update(w: &mut W, url: String) {
    let observer = w
        .relays_observer
        .as_mut()
        .expect("install a live relays observer first");
    let key = parse_url(&url);
    timeout(Duration::from_secs(2), async {
        while !observer.snapshot().iter().any(|r| r.url() == &key) {
            observer.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("relays observer did not publish {url}"));
}

#[then("the live relays observer revision is unchanged")]
fn live_relays_revision_unchanged(w: &mut W) {
    let observer = w
        .relays_observer
        .as_ref()
        .expect("install a live relays observer first");
    let expected = w.relays_revision.expect("record relays revision first");
    assert_eq!(observer.revision(), expected);
}

#[then(expr = "the live open_requests observer reports {int}")]
fn live_open_requests_reports(w: &mut W, expected: usize) {
    let observer = w
        .open_requests_observer
        .as_ref()
        .expect("install an open_requests observer first");
    assert_eq!(*observer.snapshot(), expected);
}

#[then(expr = "the live open_requests observer reaches {int}")]
async fn live_open_requests_reaches(w: &mut W, expected: usize) {
    let observer = w
        .open_requests_observer
        .as_mut()
        .expect("install an open_requests observer first");
    timeout(Duration::from_secs(2), async {
        while *observer.snapshot() != expected {
            observer.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "open_requests did not reach {expected}; current {}",
            *observer.snapshot()
        )
    });
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
