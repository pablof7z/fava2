use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_model::{EventInput, EventWithRelays};
use fava_live::Live;
use fava_primitives::{
    Event, EventId, FilterSnapshot, KIND_AUTH, PublicKey, RelayUrl, SingleLetterTag,
};
use fava_relay::{
    AuthIdentity, AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, ClientMessage, Connection, Decline, Relay, RelayAuthState, RelayDocument,
    RelayMessage, Req, ReqOptions, ReqProgress, ReqState, SendHandle, SendOutcome, TransportError,
};
use fava_signer::Signer;
use fava_test_support::TestAccount;
use fava_transport_mock::{MockRelay, MockTransport, Sent};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::{Instant, advance, timeout};

const DEBOUNCE: Duration = Duration::from_millis(5);
const PROBE_KIND: u16 = u16::MAX;

type SettledQueue = Arc<Mutex<VecDeque<Box<dyn FnOnce() + Send>>>>;
type SettledRunner = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;
type DocumentLive = Live<Option<Result<RelayDocument, String>>>;

#[derive(Default, World)]
struct W {
    // Existing request_grouping.feature state
    fixture: Option<Fixture>,
    staged: Vec<(Duration, FilterSnapshot, bool)>,
    requests: Vec<Option<Req>>,
    shared: Option<String>,
    separate: Vec<String>,

    // Expanded fava-relay BDD state
    relay: Option<Relay>,
    transport: Option<MockTransport>,
    mock: Option<MockRelay>,
    named_reqs: BTreeMap<String, Req>,
    named_sub_ids: BTreeMap<String, String>,
    written_sub_ids: Vec<String>,
    written_reqs: Vec<(String, Vec<FilterSnapshot>)>,
    written_closes: Vec<String>,
    sends: Vec<SendHandle>,
    last_sent_event: Option<Event>,
    send_outcomes: Vec<Option<SendOutcome>>,
    recorded_events: Arc<Mutex<Vec<EventWithRelays>>>,
    held_settled: Option<SettledQueue>,
    closed_messages: Arc<Mutex<Vec<String>>>,
    eose_count: Arc<AtomicUsize>,
    nip11_view: Option<DocumentLive>,
    nip11_second_view: Option<DocumentLive>,
    fold_id: Option<String>,
    pre_fold_ids: Vec<String>,

    // NIP-42 authentication BDD state
    interactive_tx: Option<oneshot::Sender<AuthenticationDecision>>,
    last_auth_event: Option<Event>,
    auth_policy_calls: Arc<AtomicUsize>,
    policy_chain_trace: Arc<Mutex<Vec<String>>>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").field("staged", &self.staged).finish()
    }
}

struct Fixture {
    relay: Relay,
    transport: MockTransport,
    // Setup and flush probes stay held, and their IDs are excluded from scenario traffic.
    retained: Vec<Req>,
    fixture_ids: BTreeSet<String>,
}

fn author(name: &str) -> PublicKey {
    PublicKey::from_byte_array(
        [match name {
            "alice" => 1,
            "bob" => 2,
            "carol" => 3,
            _ => panic!("unknown author {name}"),
        }; 32],
    )
}

fn notes(names: &[&str], limit: Option<usize>) -> FilterSnapshot {
    let filter = FilterSnapshot::new()
        .kind(1)
        .authors(names.iter().map(|name| author(name)));
    match limit {
        Some(limit) => filter.limit(limit),
        None => filter,
    }
}

fn parse_list(text: &str) -> Vec<&str> {
    text.trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_connection(name: &str) -> Connection {
    match name {
        "Disconnected" => Connection::Disconnected,
        "Connecting" => Connection::Connecting,
        "Connected" => Connection::Connected,
        "Retrying" => Connection::Retrying,
        other => panic!("unknown connection state {other}"),
    }
}

async fn yield_tasks() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

async fn wait_connection(relay: &Relay, target: Connection) {
    timeout(Duration::from_secs(3), async {
        let mut live = relay.connection();
        while *live.snapshot() != target {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "relay connection did not reach {target:?}; current {:?}",
            *relay.connection().snapshot()
        )
    });
}

async fn wait_progress(req: &Req, expected: &ReqProgress) {
    timeout(Duration::from_secs(3), async {
        let mut live = req.progress();
        while *live.snapshot() != *expected {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "request progress did not reach {expected:?}; current {:?}",
            *req.progress().snapshot()
        )
    });
}

async fn eose(request: &Req) {
    timeout(Duration::from_secs(3), async {
        let mut progress = request.progress();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
    })
    .await
    .expect("request did not receive EOSE");
}

impl Fixture {
    fn scenario_reqs(&self) -> Vec<(String, Vec<FilterSnapshot>)> {
        self.transport
            .reqs()
            .into_iter()
            .filter(|(_, id, _)| !self.fixture_ids.contains(id))
            .map(|(url, id, filters)| {
                assert_eq!(&url, self.relay.url());
                (id, filters)
            })
            .collect()
    }

    async fn flush_barrier(&mut self) {
        let filter = FilterSnapshot::new().kind(PROBE_KIND);
        let probe = self.relay.request(
            vec![filter.clone()],
            ReqOptions {
                groupable: false,
                ..Default::default()
            },
        );
        advance(DEBOUNCE).await;
        // The relay can read this reply only after its entire write pass finished, including
        // any CLOSE after the probe's REQ. Absence is checked after work, never after a sleep.
        eose(&probe).await;
        let (_, id, _) = self
            .transport
            .reqs()
            .into_iter()
            .rev()
            .find(|(_, _, filters)| *filters == [filter.clone()])
            .expect("probe REQ was written");
        self.fixture_ids.insert(id);
        self.retained.push(probe);
    }
}

impl W {
    fn fixture(&self) -> &Fixture {
        self.fixture.as_ref().unwrap()
    }

    fn relay(&self) -> &Relay {
        self.relay.as_ref().expect("relay not initialized")
    }

    fn transport(&self) -> &MockTransport {
        self.transport.as_ref().expect("transport not initialized")
    }

    fn mock(&self) -> &MockRelay {
        self.mock.as_ref().expect("mock relay not initialized")
    }

    fn setup_relay(&mut self, url: &str, stepped: bool, hold_settled: bool) {
        self.setup_relay_with_policies(url, stepped, hold_settled, vec![]);
    }

    fn setup_relay_with_policies(
        &mut self,
        url: &str,
        stepped: bool,
        hold_settled: bool,
        policies: Vec<Arc<dyn AuthenticationPolicy>>,
    ) {
        let url = RelayUrl::parse(url).unwrap();
        let transport = MockTransport::new();
        let mock = transport.relay(&url);
        if stepped {
            mock.stepped(true);
        }
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let recorded_sink = Arc::clone(&recorded);
        let (settled, held_queue): (SettledRunner, _) = if hold_settled {
            let queue: SettledQueue = Arc::new(Mutex::new(VecDeque::new()));
            let q = Arc::clone(&queue);
            (
                Arc::new(move |task| q.lock().unwrap().push_back(task)),
                Some(queue),
            )
        } else {
            (Arc::new(|task| task()), None)
        };
        let relay = Relay::builder(
            url,
            Arc::new(transport.clone()),
            EventInput {
                record: Arc::new(move |ev, cont| {
                    let event = Arc::clone(&ev.event);
                    recorded_sink.lock().unwrap().push(ev);
                    if let Some(cont) = cont {
                        cont(Some(event));
                    }
                }),
                settled,
            },
        )
        .req_debounce(DEBOUNCE)
        .auth_policies(policies)
        .build();
        self.relay = Some(relay);
        self.transport = Some(transport);
        self.mock = Some(mock);
        self.recorded_events = recorded;
        self.held_settled = held_queue;
    }

    fn record_written(&mut self, message: ClientMessage) {
        match message {
            ClientMessage::Req {
                subscription_id,
                filters,
            } => {
                if filters.iter().any(|f| {
                    f.kinds.as_ref().is_some_and(|ks| ks.contains(&1))
                        && f.authors
                            .as_ref()
                            .is_some_and(|a| a.contains(&author("alice")))
                }) {
                    self.named_sub_ids
                        .insert("Alice".to_owned(), subscription_id.clone());
                }
                self.written_sub_ids.push(subscription_id.clone());
                self.written_reqs.push((subscription_id, filters));
            }
            ClientMessage::Close { subscription_id } => {
                self.written_closes.push(subscription_id);
            }
            ClientMessage::Event(_) | ClientMessage::Auth(_) => {}
        }
    }

    fn stage(&mut self, name: &str, at: u64, limit: Option<usize>) {
        self.staged
            .push((Duration::from_millis(at), notes(&[name], limit), true));
    }

    async fn flush_requests(&mut self) {
        assert_eq!(self.staged.len(), 2);
        let origin = Instant::now();
        // Gherkin's request steps stage this sequence so Cucumber cannot leave the runtime
        // idle between them and auto-advance its paused clock past the debounce.
        for (at, filter, groupable) in std::mem::take(&mut self.staged) {
            let elapsed = origin.elapsed();
            assert!(at >= elapsed);
            advance(at - elapsed).await;
            assert_eq!(origin.elapsed(), at);
            assert!(self.fixture().scenario_reqs().is_empty(), "REQ sent early");
            let request = self.fixture().relay.request(
                vec![filter],
                ReqOptions {
                    groupable,
                    ..Default::default()
                },
            );
            self.requests.push(Some(request));
        }
        advance(DEBOUNCE - origin.elapsed()).await;
        assert_eq!(origin.elapsed(), DEBOUNCE);
        for request in &self.requests {
            eose(request.as_ref().unwrap()).await;
        }
        assert_eq!(
            origin.elapsed(),
            DEBOUNCE,
            "REQ missed its debounce deadline"
        );
    }

    fn close_count(&self) -> usize {
        self.close_count_for(self.shared.as_ref().unwrap())
    }

    fn close_count_for(&self, request_id: &str) -> usize {
        self.fixture()
            .transport
            .sent()
            .iter()
            .filter(|sent| matches!(sent, Sent::Close { id, .. } if id == request_id))
            .count()
    }
}

// =============================================================================
// Existing request_grouping.feature steps (preserved intact)
// =============================================================================

#[given("relay1 is connected")]
async fn connected(w: &mut W) {
    let transport = MockTransport::new();
    let relay = Relay::builder(
        RelayUrl::parse("wss://relay1.example").unwrap(),
        Arc::new(transport.clone()),
        EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        },
    )
    .req_debounce(DEBOUNCE)
    .build();
    let setup = relay.request(vec![FilterSnapshot::new().kind(0)], Default::default());
    eose(&setup).await;
    assert_eq!(*relay.connection().snapshot(), Connection::Connected);
    let fixture_ids = transport.reqs().into_iter().map(|(_, id, _)| id).collect();
    w.fixture = Some(Fixture {
        relay,
        transport,
        retained: vec![setup],
        fixture_ids,
    });
}

#[given("the request debounce is 5 milliseconds")]
fn debounce(w: &mut W) {
    assert_eq!(DEBOUNCE, Duration::from_millis(5));
    assert!(w.fixture().scenario_reqs().is_empty());
}

#[when("Alice requests kinds [1] and authors [alice] from relay1")]
#[given("Alice holds a request for kinds [1] and authors [alice]")]
fn alice(w: &mut W) {
    w.stage("alice", 0, None);
}

#[when("1 millisecond later Bob requests kinds [1] and authors [bob] from relay1")]
#[given("Bob holds a request for kinds [1] and authors [bob]")]
fn bob(w: &mut W) {
    w.stage("bob", 1, None);
}

#[when("1 millisecond later Bob requests unconstrained kinds [1] from relay1")]
fn bob_unconstrained(w: &mut W) {
    w.staged.push((
        Duration::from_millis(1),
        FilterSnapshot::new().kind(1),
        true,
    ));
}

#[given("Bob holds a non-groupable request for kinds [1] and authors [alice]")]
fn non_groupable_bob(w: &mut W) {
    w.staged
        .push((Duration::from_millis(1), notes(&["alice"], None), false));
}

#[when("Alice requests kinds [1], authors [alice], and limit 10 from relay1")]
fn limited_alice(w: &mut W) {
    w.stage("alice", 0, Some(10));
}

#[when("1 millisecond later Bob requests kinds [1], authors [bob], and limit 10 from relay1")]
fn limited_bob(w: &mut W) {
    w.stage("bob", 1, Some(10));
}

#[when("5 milliseconds have elapsed since Alice's request")]
async fn elapsed(w: &mut W) {
    w.flush_requests().await;
}

#[given("relay1 has received their shared REQ with ID \"shared\"")]
async fn shared(w: &mut W) {
    w.flush_requests().await;
    let requests = w.fixture().scenario_reqs();
    assert_eq!(requests.len(), 1);
    w.shared = Some(requests[0].0.clone());
}

#[given("relay1 has received their separate REQs")]
async fn separate(w: &mut W) {
    w.flush_requests().await;
    let requests = w.fixture().scenario_reqs();
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[0].0, requests[1].0);
    for (_, filters) in &requests {
        assert_eq!(*filters, [notes(&["alice"], None)]);
    }
    w.separate = requests.into_iter().map(|(id, _)| id).collect();
}

#[then("relay1 receives exactly one REQ for these requests")]
fn one_req(w: &mut W) {
    assert_eq!(w.fixture().scenario_reqs().len(), 1);
}

#[then("its filter is kinds [1] and authors [alice, bob]")]
#[given("its filter is kinds [1] and authors [alice, bob]")]
fn union(w: &mut W) {
    let requests = w.fixture().scenario_reqs();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].1, [notes(&["alice", "bob"], None)]);
}

#[when("Alice releases her request")]
fn release_alice(w: &mut W) {
    drop(w.requests[0].take().unwrap());
}

#[then("relay1 receives no CLOSE for \"shared\"")]
async fn no_close(w: &mut W) {
    w.fixture.as_mut().unwrap().flush_barrier().await;
    assert_eq!(w.close_count(), 0);
    let subscriptions = w.fixture().relay.subscriptions().snapshot();
    let kept = subscriptions
        .iter()
        .find(|request| Some(&request.id) == w.shared.as_ref())
        .expect("the shared wire request remains open");
    assert_eq!(kept.filters, [notes(&["alice", "bob"], None)]);
    assert_eq!(kept.holders, 1);
}

#[then("relay1 receives no replacement REQ")]
fn no_replacement(w: &mut W) {
    let requests = w.fixture().scenario_reqs();
    assert_eq!(requests.len(), 1);
    assert_eq!(Some(&requests[0].0), w.shared.as_ref());
}

#[when("Bob releases his request")]
fn release_bob(w: &mut W) {
    drop(w.requests[1].take().unwrap());
}

#[then("relay1 receives exactly one CLOSE for \"shared\"")]
async fn last_close(w: &mut W) {
    w.fixture.as_mut().unwrap().flush_barrier().await;
    assert_eq!(w.close_count(), 1);
}

#[then("relay1 receives exactly one CLOSE for these requests")]
async fn one_separate_close(w: &mut W) {
    w.fixture.as_mut().unwrap().flush_barrier().await;
    assert_eq!(
        w.separate
            .iter()
            .map(|id| w.close_count_for(id))
            .sum::<usize>(),
        1
    );
}

#[then("relay1 still has one of these requests open")]
fn one_separate_open(w: &mut W) {
    let subscriptions = w.fixture().relay.subscriptions().snapshot();
    let open: Vec<_> = subscriptions
        .iter()
        .filter(|request| w.separate.contains(&request.id))
        .collect();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].holders, 1);
    assert_eq!(w.close_count_for(&open[0].id), 0);
}

#[then("relay1 receives exactly one CLOSE for each request")]
async fn each_separate_closed(w: &mut W) {
    w.fixture.as_mut().unwrap().flush_barrier().await;
    for id in &w.separate {
        assert_eq!(w.close_count_for(id), 1);
    }
    assert_eq!(w.fixture().scenario_reqs().len(), 2);
    let subscriptions = w.fixture().relay.subscriptions().snapshot();
    assert!(
        subscriptions
            .iter()
            .all(|request| !w.separate.contains(&request.id))
    );
}

#[then("relay1 receives exactly two REQs for these requests")]
fn two_reqs(w: &mut W) {
    let requests = w.fixture().scenario_reqs();
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[0].0, requests[1].0);
}

#[then("their filters are:")]
fn separate_filters(w: &mut W, step: &Step) {
    let requests = w.fixture().scenario_reqs();
    let rows = &step.table.as_ref().unwrap().rows;
    assert_eq!(rows[0], ["kinds", "authors", "limit"]);
    assert_eq!(requests.len(), rows.len() - 1);
    for row in &rows[1..] {
        assert_eq!(row[0], "[1]");
        let name = row[1].trim_start_matches('[').trim_end_matches(']');
        let expected = vec![notes(&[name], Some(row[2].parse().unwrap()))];
        assert_eq!(
            requests
                .iter()
                .filter(|(_, filters)| *filters == expected)
                .count(),
            1
        );
    }
}

// =============================================================================
// Connection lifecycle & reconnect backoff steps
// =============================================================================

#[given(expr = "a fresh relay for {string}")]
fn fresh_relay(w: &mut W, url: String) {
    w.setup_relay(&url, false, false);
}

#[given(expr = "a fresh stepped relay for {string}")]
fn fresh_stepped_relay(w: &mut W, url: String) {
    w.setup_relay(&url, true, false);
}

#[given(expr = "a fresh stepped relay with a held event sink for {string}")]
fn fresh_stepped_relay_held_sink(w: &mut W, url: String) {
    w.setup_relay(&url, true, true);
}

#[when("a caller passively observes the relay's connection and subscriptions")]
async fn passively_observe(w: &mut W) {
    let _conn = w.relay().connection();
    let _subs = w.relay().subscriptions();
    let _err = w.relay().connect_error();
    yield_tasks().await;
}

#[then(expr = "the relay connection state is {word}")]
fn connection_is(w: &mut W, state: String) {
    assert_eq!(*w.relay().connection().snapshot(), parse_connection(&state));
}

#[then(expr = "the relay connection state becomes {word}")]
async fn connection_becomes(w: &mut W, state: String) {
    wait_connection(w.relay(), parse_connection(&state)).await;
}

#[then(expr = "the transport has made {int} connection attempt(s)")]
fn transport_connects(w: &mut W, expected: usize) {
    assert_eq!(w.mock().connects(), expected);
}

#[then(expr = "the relay connect error is {string}")]
fn connect_error_is(w: &mut W, expected: String) {
    let err = w.relay().connect_error().snapshot();
    assert_eq!(err.as_ref().as_ref().map(|e| e.to_string()), Some(expected));
}

#[then("the relay connect error is cleared")]
fn connect_error_cleared(w: &mut W) {
    assert!(w.relay().connect_error().snapshot().is_none());
}

#[when(expr = "{int} millisecond(s) elapse(s)")]
async fn advance_ms(_w: &mut W, ms: u64) {
    advance(Duration::from_millis(ms)).await;
    yield_tasks().await;
}

#[when("the next connection attempt fails")]
async fn next_connect_fails(w: &mut W) {
    timeout(Duration::from_secs(3), w.mock().next_connect())
        .await
        .expect("expected connection attempt")
        .refuse();
    yield_tasks().await;
}

#[when("the next connection attempt succeeds")]
async fn next_connect_succeeds(w: &mut W) {
    timeout(Duration::from_secs(3), w.mock().next_connect())
        .await
        .expect("expected connection attempt")
        .accept();
    yield_tasks().await;
}

#[when("the relay drops the active connection")]
async fn drop_active_connection(w: &mut W) {
    w.mock().disconnect();
    yield_tasks().await;
}

#[when("the relay writes the queued EVENT and REQ after debounce")]
async fn write_event_and_req_after_debounce(w: &mut W) {
    let first = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected EVENT write")
        .finish();
    w.record_written(first);
    advance(DEBOUNCE).await;
    let second = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected REQ write")
        .finish();
    w.record_written(second);
    yield_tasks().await;
}

#[when("the relay writes the queued EVENT and REQ immediately")]
async fn write_event_and_req_immediately(w: &mut W) {
    for _ in 0..2 {
        let msg = timeout(Duration::from_secs(3), w.mock().next_write())
            .await
            .expect("expected immediate write on reconnect")
            .finish();
        w.record_written(msg);
    }
    yield_tasks().await;
}

#[then(expr = "the transport has recorded {int} REQ(s) and {int} EVENT(s)")]
fn transport_recorded_counts(w: &mut W, reqs: usize, events: usize) {
    assert_eq!(w.transport().reqs().len(), reqs);
    assert_eq!(w.transport().events().len(), events);
}

#[then(
    expr = "the transport has recorded {int} REQs with the same subscription ID and {int} EVENTs"
)]
fn transport_recorded_same_sub_id(w: &mut W, reqs: usize, events: usize) {
    let sent_reqs = w.transport().reqs();
    assert_eq!(sent_reqs.len(), reqs);
    let ids: BTreeSet<&str> = sent_reqs.iter().map(|(_, id, _)| id.as_str()).collect();
    assert_eq!(
        ids.len(),
        1,
        "expected identical subscription ID across reconnect: {sent_reqs:?}"
    );
    assert_eq!(w.transport().events().len(), events);
}

// =============================================================================
// Request lifecycle, EOSE, CLOSED, covering, and folding steps
// =============================================================================

#[when(expr = "{word} opens a request for kinds [{int}] and authors [{word}] on the relay")]
async fn open_single_author_req(w: &mut W, caller: String, kind: u16, author_name: String) {
    let req = w.relay().request(
        vec![
            FilterSnapshot::new()
                .kind(kind)
                .author(author(&author_name)),
        ],
        ReqOptions::default(),
    );
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[when(
    expr = "{word} opens a request for kinds [{int}] and authors [{word}] on the relay with callbacks"
)]
async fn open_req_with_callbacks(w: &mut W, caller: String, kind: u16, author_name: String) {
    let closed = Arc::clone(&w.closed_messages);
    let eoses = Arc::clone(&w.eose_count);
    let req = w.relay().request(
        vec![
            FilterSnapshot::new()
                .kind(kind)
                .author(author(&author_name)),
        ],
        ReqOptions {
            groupable: true,
            on_event_seen: None,
            on_eose: Some(Arc::new(move || {
                eoses.fetch_add(1, Ordering::AcqRel);
            })),
            on_closed: Some(Arc::new(move |msg| {
                closed.lock().unwrap().push(msg.to_owned());
            })),
            auth: None,
        },
    );
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[when(expr = "{word} drops her request")]
async fn drop_named_request(w: &mut W, caller: String) {
    w.named_reqs.remove(&caller);
    yield_tasks().await;
}

#[when("the relay writes the pending REQ after debounce")]
async fn write_pending_req_after_debounce(w: &mut W) {
    advance(DEBOUNCE).await;
    let msg = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected REQ write after debounce")
        .finish();
    assert!(
        matches!(msg, ClientMessage::Req { .. }),
        "expected REQ, got {msg:?}"
    );
    w.record_written(msg);
    yield_tasks().await;
}

#[when(expr = "the relay writes {int} pending REQs after debounce")]
async fn write_n_pending_reqs(w: &mut W, count: usize) {
    advance(DEBOUNCE).await;
    for _ in 0..count {
        let msg = timeout(Duration::from_secs(3), w.mock().next_write())
            .await
            .expect("expected pending REQ write")
            .finish();
        assert!(
            matches!(msg, ClientMessage::Req { .. }),
            "expected REQ, got {msg:?}"
        );
        w.record_written(msg);
    }
    yield_tasks().await;
}

#[when(expr = "the relay writes {int} queued REQs immediately")]
async fn write_n_queued_reqs(w: &mut W, count: usize) {
    for _ in 0..count {
        let msg = timeout(Duration::from_secs(3), w.mock().next_write())
            .await
            .expect("expected queued REQ write")
            .finish();
        assert!(
            matches!(msg, ClientMessage::Req { .. }),
            "expected REQ, got {msg:?}"
        );
        w.record_written(msg);
    }
    yield_tasks().await;
}

#[when("the relay writes the fold REQ immediately")]
async fn write_fold_req(w: &mut W) {
    w.pre_fold_ids = w.written_sub_ids.clone();
    let msg = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected fold REQ write")
        .finish();
    if let ClientMessage::Req {
        ref subscription_id,
        ..
    } = msg
    {
        w.fold_id = Some(subscription_id.clone());
    } else {
        panic!("expected fold REQ, got {msg:?}");
    }
    w.record_written(msg);
    yield_tasks().await;
}

#[when(expr = "the relay writes {int} queued CLOSE messages immediately")]
async fn write_n_closes(w: &mut W, count: usize) {
    for _ in 0..count {
        let msg = timeout(Duration::from_secs(3), w.mock().next_write())
            .await
            .expect("expected CLOSE write")
            .finish();
        assert!(
            matches!(msg, ClientMessage::Close { .. }),
            "expected CLOSE, got {msg:?}"
        );
        w.record_written(msg);
    }
    yield_tasks().await;
}

#[then(expr = "{word}'s request progress is {word} with eose {word}")]
fn req_progress_is(w: &mut W, caller: String, state: String, eose_flag: String) {
    let req = w.named_reqs.get(&caller).expect("missing named request");
    let expected = ReqProgress {
        state: match state.as_str() {
            "Pending" => ReqState::Pending,
            "Active" => ReqState::Active,
            other => panic!("unexpected ReqState {other}"),
        },
        eose: eose_flag.parse().unwrap(),
    };
    assert_eq!(*req.progress().snapshot(), expected);
}

#[then(expr = "{word}'s request progress becomes {word} with eose {word}")]
async fn req_progress_becomes(w: &mut W, caller: String, state: String, eose_flag: String) {
    let req = w.named_reqs.get(&caller).expect("missing named request");
    let expected = ReqProgress {
        state: match state.as_str() {
            "Pending" => ReqState::Pending,
            "Active" => ReqState::Active,
            other => panic!("unexpected ReqState {other}"),
        },
        eose: eose_flag.parse().unwrap(),
    };
    wait_progress(req, &expected).await;
}

#[then(expr = "{word}'s request progress becomes Closed with {string} and eose {word}")]
async fn req_progress_becomes_closed(
    w: &mut W,
    caller: String,
    message: String,
    eose_flag: String,
) {
    let req = w.named_reqs.get(&caller).expect("missing named request");
    let expected = ReqProgress {
        state: ReqState::Closed(message),
        eose: eose_flag.parse().unwrap(),
    };
    wait_progress(req, &expected).await;
}

#[then(expr = "{word}'s on_closed callback has received {string}")]
fn on_closed_received(w: &mut W, _caller: String, message: String) {
    let received = w.closed_messages.lock().unwrap().clone();
    assert_eq!(received, vec![message]);
}

#[then(expr = "{word}'s on_eose callback has fired {int} time(s)")]
fn on_eose_fired(w: &mut W, _caller: String, expected: usize) {
    assert_eq!(w.eose_count.load(Ordering::Acquire), expected);
}

#[when(expr = "the relay replies with an EVENT by {word} saying {string} on the latest REQ")]
async fn reply_event_latest(w: &mut W, author_name: String, content: String) {
    let sub_id = w.written_sub_ids.last().expect("no REQ written").clone();
    let event = TestAccount::new(&author_name).note(&content, 10).await;
    w.mock()
        .reply(RelayMessage::Event {
            subscription_id: sub_id,
            event,
        })
        .await;
    yield_tasks().await;
}

#[when("the relay replies with EOSE on the latest REQ")]
async fn reply_eose_latest(w: &mut W) {
    let sub_id = w.written_sub_ids.last().expect("no REQ written").clone();
    w.mock()
        .reply(RelayMessage::Eose {
            subscription_id: sub_id,
        })
        .await;
    yield_tasks().await;
}

#[when("the relay replies with EOSE on the fold REQ")]
async fn reply_eose_fold(w: &mut W) {
    let sub_id = w.fold_id.clone().expect("no fold REQ written");
    w.mock()
        .reply(RelayMessage::Eose {
            subscription_id: sub_id,
        })
        .await;
    yield_tasks().await;
}

#[when(expr = "the relay replies with CLOSED {string} on {word}'s subscription")]
async fn reply_closed_named(w: &mut W, message: String, caller: String) {
    let sub_id = w
        .named_sub_ids
        .get(&caller)
        .expect("missing subscription id for caller")
        .clone();
    w.mock()
        .reply(RelayMessage::Closed {
            subscription_id: sub_id,
            message,
        })
        .await;
    yield_tasks().await;
}

#[when("the event sink settles")]
async fn event_sink_settles(w: &mut W) {
    let queue = w.held_settled.as_ref().expect("held settled queue");
    while let Some(task) = queue.lock().unwrap().pop_front() {
        task();
    }
    yield_tasks().await;
}

#[then(expr = "the event sink has received {string} from {string}")]
fn event_sink_received(w: &mut W, content: String, url: String) {
    let expected_url = RelayUrl::parse(&url).unwrap();
    let records = w.recorded_events.lock().unwrap();
    assert!(
        records
            .iter()
            .any(|ev| ev.event.content == content && ev.relays.contains(&expected_url)),
        "expected event {content:?} from {url} in sink, got {:?}",
        records
            .iter()
            .map(|r| (&r.event.content, &r.relays))
            .collect::<Vec<_>>()
    );
}

#[then(expr = "the event sink has received {int} events")]
fn event_sink_count(w: &mut W, expected: usize) {
    assert_eq!(w.recorded_events.lock().unwrap().len(), expected);
}

// Relay1 (connected fixture) covering & late-joiner steps

#[when(regex = r"^(\w+) opens a request for kinds \[1\] and authors \[([^\]]+)\] on relay1$")]
async fn open_req_on_relay1(w: &mut W, caller: String, authors_csv: String) {
    let names = parse_list(&authors_csv);
    let req = w
        .fixture()
        .relay
        .request(vec![notes(&names, None)], ReqOptions::default());
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[when("the debounce window completes on relay1")]
async fn debounce_completes_on_relay1(w: &mut W) {
    advance(DEBOUNCE).await;
    for req in w.named_reqs.values() {
        eose(req).await;
    }
}

#[when(
    expr = "{word} joins with kinds [1] and authors [{word}] on relay1 with an on_eose callback"
)]
async fn late_join_on_relay1(w: &mut W, caller: String, author_name: String) {
    let eoses = Arc::clone(&w.eose_count);
    let req = w.fixture().relay.request(
        vec![notes(&[&author_name], None)],
        ReqOptions {
            groupable: true,
            on_event_seen: None,
            on_eose: Some(Arc::new(move || {
                eoses.fetch_add(1, Ordering::AcqRel);
            })),
            on_closed: None,
            auth: None,
        },
    );
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[then(regex = r"^relay1 has received 1 scenario REQ with authors \[([^\]]+)\]$")]
fn relay1_one_req_with_authors(w: &mut W, authors_csv: String) {
    let names = parse_list(&authors_csv);
    let reqs = w.fixture().scenario_reqs();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].1, [notes(&names, None)]);
}

#[then(
    regex = r"^relay1 has received 2 scenario REQs with authors \[([^\]]+)\] then \[([^\]]+)\]$"
)]
fn relay1_two_reqs_with_authors(w: &mut W, first_csv: String, second_csv: String) {
    let first = parse_list(&first_csv);
    let second = parse_list(&second_csv);
    let reqs = w.fixture().scenario_reqs();
    assert_eq!(reqs.len(), 2, "got REQs: {reqs:?}");
    assert_eq!(reqs[0].1, [notes(&first, None)]);
    assert_eq!(reqs[1].1, [notes(&second, None)]);
    assert_ne!(reqs[0].0, reqs[1].0);
}

#[then(regex = r"^the open subscription for \[([^\]]+)\] has (\d+) holders$")]
fn open_sub_holders(w: &mut W, authors_csv: String, expected: usize) {
    let names = parse_list(&authors_csv);
    let expected_filter = [notes(&names, None)];
    let subs = w.fixture().relay.subscriptions().snapshot();
    let sub = subs
        .iter()
        .find(|s| s.filters == expected_filter)
        .expect("expected open subscription");
    assert_eq!(sub.holders, expected);
}

#[then("relay1 still has only 1 scenario REQ")]
fn relay1_still_one_req(w: &mut W) {
    assert_eq!(w.fixture().scenario_reqs().len(), 1);
}

// Folding steps (#e tags)

#[when(regex = r"^(\w+) opens a request for kinds \[1\] and tag e \[([^\]]+)\] on the relay$")]
async fn open_tag_e_req(w: &mut W, caller: String, tags_csv: String) {
    let vals = parse_list(&tags_csv);
    let filter = FilterSnapshot::new()
        .kind(1)
        .custom_tags(SingleLetterTag::LOWERCASE_E, vals);
    let req = w.relay().request(vec![filter], ReqOptions::default());
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[when(regex = r"^(\w+) updates her request to kinds \[1\] and tag e \[([^\]]+)\]$")]
async fn update_tag_e_req(w: &mut W, caller: String, tags_csv: String) {
    let vals = parse_list(&tags_csv);
    let filter = FilterSnapshot::new()
        .kind(1)
        .custom_tags(SingleLetterTag::LOWERCASE_E, vals);
    w.named_reqs
        .get(&caller)
        .expect("missing request")
        .set_filters(vec![filter]);
    yield_tasks().await;
}

#[then(regex = r"^the latest REQ asks for tag e \[([^\]]+)\] without a limit$")]
fn latest_req_tag_e_no_limit(w: &mut W, tags_csv: String) {
    let vals = parse_list(&tags_csv);
    let expected = FilterSnapshot::new()
        .kind(1)
        .custom_tags(SingleLetterTag::LOWERCASE_E, vals);
    let (_, filters) = w.written_reqs.last().expect("no REQ written");
    assert_eq!(*filters, vec![expected]);
}

#[then(regex = r"^the fold REQ uses a new ID and asks for tag e \[([^\]]+)\] with limit (\d+)$")]
fn fold_req_matches(w: &mut W, tags_csv: String, limit: usize) {
    let vals = parse_list(&tags_csv);
    let expected = FilterSnapshot::new()
        .kind(1)
        .custom_tags(SingleLetterTag::LOWERCASE_E, vals)
        .limit(limit);
    let (id, filters) = w.written_reqs.last().expect("no fold REQ written");
    assert!(
        !w.pre_fold_ids.contains(id),
        "fold REQ must use a brand-new subscription ID"
    );
    assert_eq!(*filters, vec![expected]);
}

#[then("neither previous subscription has received CLOSE yet")]
fn no_close_before_fold_eose(w: &mut W) {
    for old_id in &w.pre_fold_ids {
        assert!(!w.written_closes.contains(old_id));
    }
}

#[then(
    "both previous subscriptions have received CLOSE and the fold subscription stays open with 1 holder"
)]
fn fold_completed(w: &mut W) {
    assert_eq!(w.pre_fold_ids.len(), 2);
    for old_id in &w.pre_fold_ids {
        assert!(
            w.written_closes.contains(old_id),
            "expected CLOSE for {old_id}, got {:?}",
            w.written_closes
        );
    }
    let fold_id = w.fold_id.as_ref().expect("fold_id");
    let subs = w.relay().subscriptions().snapshot();
    let fold_sub = subs
        .iter()
        .find(|s| &s.id == fold_id)
        .expect("fold subscription should remain open");
    assert_eq!(fold_sub.holders, 1);
    assert_eq!(
        fold_sub.filters[0].limit, None,
        "logical filter must not carry fold limit"
    );
}

// =============================================================================
// Event sending steps
// =============================================================================

#[when(expr = "{word} sends note {string} on the relay")]
async fn send_note(w: &mut W, caller: String, content: String) {
    let event = TestAccount::new(&caller).note(&content, 1).await;
    let handle = w.relay().send(event.clone(), None);
    w.last_sent_event = Some(event);
    w.sends.push(handle);
    yield_tasks().await;
}

#[when(expr = "{word} sends note {string} twice concurrently on the relay")]
async fn send_note_twice(w: &mut W, caller: String, content: String) {
    let event = TestAccount::new(&caller).note(&content, 1).await;
    let first = w.relay().send(event.clone(), None);
    let second = w.relay().send(event.clone(), None);
    w.last_sent_event = Some(event);
    w.sends.push(first);
    w.sends.push(second);
    yield_tasks().await;
}

#[when("the relay writes the queued EVENT immediately")]
async fn write_queued_event(w: &mut W) {
    let msg = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected EVENT write")
        .finish();
    assert!(
        matches!(msg, ClientMessage::Event(_)),
        "expected EVENT, got {msg:?}"
    );
    yield_tasks().await;
}

#[when(expr = "the relay replies OK {word} with message {string} for {word}'s event")]
async fn reply_ok(w: &mut W, accepted: String, message: String, _caller: String) {
    let event_id: EventId = w.last_sent_event.as_ref().expect("no sent event").id;
    w.mock()
        .reply(RelayMessage::Ok {
            event_id,
            accepted: accepted.parse().unwrap(),
            message: Some(message),
        })
        .await;
    let mut outcomes = Vec::new();
    for handle in w.sends.drain(..) {
        outcomes.push(
            timeout(Duration::from_secs(3), handle)
                .await
                .expect("send did not resolve"),
        );
    }
    w.send_outcomes = outcomes;
    yield_tasks().await;
}

#[then(expr = "{word}'s send resolves to {word} with message {string}")]
fn send_resolves_to(w: &mut W, _caller: String, outcome: String, message: String) {
    let expected = match outcome.as_str() {
        "Accepted" => Some(SendOutcome::Accepted { message }),
        "Refused" => Some(SendOutcome::Refused { message }),
        other => panic!("unexpected outcome {other}"),
    };
    assert_eq!(w.send_outcomes.len(), 1);
    assert_eq!(w.send_outcomes[0], expected);
}

#[then(expr = "both of {word}'s sends resolve to {word} with message {string}")]
fn both_sends_resolve_to(w: &mut W, _caller: String, outcome: String, message: String) {
    let expected = match outcome.as_str() {
        "Accepted" => Some(SendOutcome::Accepted { message }),
        "Refused" => Some(SendOutcome::Refused { message }),
        other => panic!("unexpected outcome {other}"),
    };
    assert_eq!(w.send_outcomes.len(), 2);
    assert_eq!(w.send_outcomes[0], expected);
    assert_eq!(w.send_outcomes[1], expected);
}

// =============================================================================
// NIP-11 steps
// =============================================================================

#[when("a caller reads nip11 on the relay")]
async fn read_nip11(w: &mut W) {
    w.nip11_view = Some(w.relay().nip11());
    yield_tasks().await;
}

#[when("a second caller reads nip11 on the relay")]
async fn read_nip11_second(w: &mut W) {
    w.nip11_second_view = Some(w.relay().nip11());
    yield_tasks().await;
}

#[then("nip11 is initially loading")]
fn nip11_is_loading(w: &mut W) {
    assert!(w.nip11_view.as_ref().unwrap().snapshot().is_none());
}

#[when(expr = "the transport answers the NIP-11 fetch with name {string} and self key for {word}")]
async fn answer_nip11_with_self(w: &mut W, name: String, key_owner: String) {
    let pk = author(&key_owner);
    timeout(Duration::from_secs(3), w.mock().next_document())
        .await
        .expect("expected NIP-11 fetch")
        .answer(Ok(Some(serde_json::json!({
            "name": name,
            "self": pk.to_hex(),
        }))));
    yield_tasks().await;
}

#[when(expr = "the transport answers the NIP-11 fetch with name {string}")]
async fn answer_nip11_name(w: &mut W, name: String) {
    timeout(Duration::from_secs(3), w.mock().next_document())
        .await
        .expect("expected NIP-11 fetch")
        .answer(Ok(Some(serde_json::json!({ "name": name }))));
    yield_tasks().await;
}

#[when("the transport answers the NIP-11 fetch with no document")]
async fn answer_nip11_none(w: &mut W) {
    timeout(Duration::from_secs(3), w.mock().next_document())
        .await
        .expect("expected NIP-11 fetch")
        .answer(Ok(None));
    yield_tasks().await;
}

#[when(expr = "the transport fails the NIP-11 fetch with {string}")]
async fn fail_nip11(w: &mut W, reason: String) {
    timeout(Duration::from_secs(3), w.mock().next_document())
        .await
        .expect("expected NIP-11 fetch")
        .answer(Err(TransportError::new(reason)));
    yield_tasks().await;
}

async fn wait_nip11_doc(live: &mut DocumentLive, expected_name: &str) -> RelayDocument {
    timeout(Duration::from_secs(3), async {
        loop {
            if let Some(Ok(doc)) = live.snapshot().as_ref()
                && doc.fields["name"] == expected_name
            {
                return doc.clone();
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "nip11 did not resolve to {expected_name:?}; current {:?}",
            *live.snapshot()
        )
    })
}

#[then(expr = "nip11 resolves to a document named {string} with self key for {word}")]
async fn nip11_resolves_name_and_self(w: &mut W, name: String, key_owner: String) {
    let view = w.nip11_view.as_mut().unwrap();
    let doc = wait_nip11_doc(view, &name).await;
    assert_eq!(doc.fields["name"], name);
    assert_eq!(doc.self_key, Some(author(&key_owner)));
}

#[then(expr = "nip11 resolves to a document named {string}")]
async fn nip11_resolves_name(w: &mut W, name: String) {
    let view = w.nip11_view.as_mut().unwrap();
    let doc = wait_nip11_doc(view, &name).await;
    assert_eq!(doc.fields["name"], name);
}

#[then(expr = "the second nip11 view immediately sees a document named {string}")]
fn second_nip11_immediate(w: &mut W, name: String) {
    let snap = w.nip11_second_view.as_ref().unwrap().snapshot();
    match snap.as_ref() {
        Some(Ok(doc)) => assert_eq!(doc.fields["name"], name),
        other => panic!("expected cached document {name:?}, got {other:?}"),
    }
}

#[then(expr = "nip11 still holds the document named {string}")]
fn nip11_still_holds(w: &mut W, name: String) {
    let snap = w.nip11_view.as_ref().unwrap().snapshot();
    match snap.as_ref() {
        Some(Ok(doc)) => assert_eq!(doc.fields["name"], name),
        other => panic!("expected preserved document {name:?}, got {other:?}"),
    }
}

#[then(expr = "nip11 resolves to error {string}")]
async fn nip11_resolves_error(w: &mut W, expected: String) {
    let view = w.nip11_view.as_mut().unwrap();
    timeout(Duration::from_secs(3), async {
        while view.snapshot().is_none() {
            view.changed().await.unwrap();
        }
    })
    .await
    .expect("nip11 did not resolve");
    assert_eq!(view.snapshot().as_ref(), &Some(Err(expected)));
}

// =============================================================================
// NIP-42 authentication steps
// =============================================================================

struct BddPolicy<F>(F);

impl<F, Fut> AuthenticationPolicy for BddPolicy<F>
where
    F: Fn(AuthenticationChallenge) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Option<AuthenticationDecision>> + Send + 'static,
{
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        Box::pin((self.0)(challenge))
    }
}

fn bdd_policy<F, Fut>(f: F) -> Arc<dyn AuthenticationPolicy>
where
    F: Fn(AuthenticationChallenge) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Option<AuthenticationDecision>> + Send + 'static,
{
    Arc::new(BddPolicy(f))
}

fn account_for(name: &str) -> TestAccount {
    TestAccount::new(&name.to_lowercase())
}

async fn wait_auth_state(relay: &Relay, predicate: impl Fn(&RelayAuthState) -> bool, label: &str) {
    timeout(Duration::from_secs(3), async {
        let mut live = relay.authentication();
        while !predicate(&live.snapshot()) {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "authentication state did not reach {label}; current {:?}",
            *relay.authentication().snapshot()
        )
    });
}

#[given(expr = "a fresh stepped relay for {string} with an interactive auth policy")]
fn stepped_relay_interactive_auth(w: &mut W, url: String) {
    let (tx, rx) = oneshot::channel::<AuthenticationDecision>();
    let rx = Arc::new(Mutex::new(Some(rx)));
    let calls = Arc::clone(&w.auth_policy_calls);
    let policy = bdd_policy(move |_| {
        calls.fetch_add(1, Ordering::AcqRel);
        let rx = rx.lock().unwrap().take();
        async move {
            match rx {
                Some(rx) => rx.await.ok(),
                None => Some(AuthenticationDecision::Decline),
            }
        }
    });
    w.interactive_tx = Some(tx);
    w.setup_relay_with_policies(&url, true, false, vec![policy]);
}

#[given(expr = "a fresh stepped relay for {string} that auto-authenticates as {word}")]
fn stepped_relay_auto_auth(w: &mut W, url: String, who: String) {
    let signer: Arc<dyn Signer> = account_for(&who).signer();
    let calls = Arc::clone(&w.auth_policy_calls);
    let policy = bdd_policy(move |_| {
        calls.fetch_add(1, Ordering::AcqRel);
        let signer = Arc::clone(&signer);
        async move { Some(AuthenticationDecision::Authenticate { signer }) }
    });
    w.setup_relay_with_policies(&url, true, false, vec![policy]);
}

#[given(expr = "a fresh stepped relay for {string} that declines all auth")]
fn stepped_relay_decline_auth(w: &mut W, url: String) {
    w.setup_relay_with_policies(&url, true, false, vec![Arc::new(Decline)]);
}

#[given(expr = "a fresh stepped relay for {string} with an ordered chain ending in {word}")]
fn stepped_relay_ordered_chain(w: &mut W, url: String, who: String) {
    let trace1 = Arc::clone(&w.policy_chain_trace);
    let pass_policy = bdd_policy(move |_| {
        trace1.lock().unwrap().push("pass".into());
        async { None }
    });
    let trace2 = Arc::clone(&w.policy_chain_trace);
    let signer: Arc<dyn Signer> = account_for(&who).signer();
    let approve_policy = bdd_policy(move |_| {
        trace2.lock().unwrap().push("approve".into());
        let signer = Arc::clone(&signer);
        async move { Some(AuthenticationDecision::Authenticate { signer }) }
    });
    let trace3 = Arc::clone(&w.policy_chain_trace);
    let unreachable_policy = bdd_policy(move |_| {
        trace3.lock().unwrap().push("fallback".into());
        async { Some(AuthenticationDecision::Decline) }
    });
    w.setup_relay_with_policies(
        &url,
        true,
        false,
        vec![pass_policy, approve_policy, unreachable_policy],
    );
}

#[given(expr = "a fresh stepped relay for {string} that declines once then approves as {word}")]
fn stepped_relay_decline_once_then_approve(w: &mut W, url: String, who: String) {
    let calls = Arc::clone(&w.auth_policy_calls);
    let signer: Arc<dyn Signer> = account_for(&who).signer();
    let policy = bdd_policy(move |_| {
        let n = calls.fetch_add(1, Ordering::AcqRel);
        let signer = Arc::clone(&signer);
        async move {
            if n == 0 {
                Some(AuthenticationDecision::Decline)
            } else {
                Some(AuthenticationDecision::Authenticate { signer })
            }
        }
    });
    w.setup_relay_with_policies(&url, true, false, vec![policy]);
}

#[when(
    expr = "{word} opens an authenticated request for kinds [{int}] and authors [{word}] on the relay"
)]
async fn open_auth_req(w: &mut W, caller: String, kind: u16, author_name: String) {
    let signer: Arc<dyn Signer> = account_for(&caller).signer();
    let req = w.relay().request(
        vec![
            FilterSnapshot::new()
                .kind(kind)
                .author(author(&author_name)),
        ],
        ReqOptions::default().with_auth(AuthIdentity::with_signer(signer)),
    );
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[when(
    expr = "{word} opens an authenticated request for kinds [{int}] and authors [{word}] on the relay with callbacks"
)]
async fn open_auth_req_with_callbacks(w: &mut W, caller: String, kind: u16, author_name: String) {
    let signer: Arc<dyn Signer> = account_for(&caller).signer();
    let closed = Arc::clone(&w.closed_messages);
    let eoses = Arc::clone(&w.eose_count);
    let req = w.relay().request(
        vec![
            FilterSnapshot::new()
                .kind(kind)
                .author(author(&author_name)),
        ],
        ReqOptions {
            groupable: true,
            on_event_seen: None,
            on_eose: Some(Arc::new(move || {
                eoses.fetch_add(1, Ordering::AcqRel);
            })),
            on_closed: Some(Arc::new(move |msg| {
                closed.lock().unwrap().push(msg.to_owned());
            })),
            auth: Some(AuthIdentity::with_signer(signer)),
        },
    );
    w.named_reqs.insert(caller, req);
    yield_tasks().await;
}

#[when(expr = "{word} sends authenticated note {string} on the relay")]
async fn send_auth_note(w: &mut W, caller: String, content: String) {
    let acct = account_for(&caller);
    let event = acct.note(&content, 1).await;
    let signer: Arc<dyn Signer> = acct.signer();
    let handle = w
        .relay()
        .send(event.clone(), Some(AuthIdentity::with_signer(signer)));
    w.last_sent_event = Some(event);
    w.sends.push(handle);
    yield_tasks().await;
}

#[when(expr = "the relay sends AUTH challenge {string}")]
async fn relay_sends_auth_challenge(w: &mut W, challenge: String) {
    w.mock().reply(RelayMessage::Auth { challenge }).await;
    yield_tasks().await;
}

#[when(expr = "the relay refuses {word}'s event with {string}")]
async fn relay_refuses_event_without_draining(w: &mut W, _caller: String, message: String) {
    let event_id = w.last_sent_event.as_ref().expect("no sent event").id;
    w.mock()
        .reply(RelayMessage::Ok {
            event_id,
            accepted: false,
            message: Some(message),
        })
        .await;
    yield_tasks().await;
}

#[when(expr = "the interactive auth policy approves as {word}")]
async fn interactive_policy_approves(w: &mut W, who: String) {
    let signer: Arc<dyn Signer> = account_for(&who).signer();
    w.interactive_tx
        .take()
        .expect("interactive policy channel")
        .send(AuthenticationDecision::Authenticate { signer })
        .unwrap();
    yield_tasks().await;
}

#[then(expr = "the relay writes an AUTH event of kind 22242 for {word} with challenge {string}")]
async fn relay_writes_auth_event(w: &mut W, who: String, challenge: String) {
    let msg = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected AUTH write")
        .finish();
    let ClientMessage::Auth(event) = msg else {
        panic!("expected ClientMessage::Auth, got {msg:?}");
    };
    assert_eq!(event.kind, KIND_AUTH);
    assert_eq!(event.pubkey, account_for(&who).public_key());
    assert_eq!(
        event
            .tags
            .iter()
            .find(|t| t.kind() == "challenge")
            .and_then(|t| t.content()),
        Some(challenge.as_str())
    );
    assert!(event.verify().is_ok());
    w.last_auth_event = Some(event);
    yield_tasks().await;
}

#[when("the relay accepts the AUTH event")]
async fn relay_accepts_auth_event(w: &mut W) {
    let event_id = w.last_auth_event.as_ref().expect("no AUTH event").id;
    w.mock()
        .reply(RelayMessage::Ok {
            event_id,
            accepted: true,
            message: Some(String::new()),
        })
        .await;
    yield_tasks().await;
}

#[when(expr = "the relay rejects the AUTH event with {string}")]
async fn relay_rejects_auth_event(w: &mut W, reason: String) {
    let event_id = w.last_auth_event.as_ref().expect("no AUTH event").id;
    w.mock()
        .reply(RelayMessage::Ok {
            event_id,
            accepted: false,
            message: Some(reason),
        })
        .await;
    yield_tasks().await;
}

#[then("the relay rewrites the open REQ under the same subscription ID")]
async fn relay_rewrites_open_req_same_id(w: &mut W) {
    let prev_id = w.written_sub_ids.last().expect("no previous REQ").clone();
    let msg = timeout(Duration::from_secs(3), w.mock().next_write())
        .await
        .expect("expected rewritten REQ")
        .finish();
    let ClientMessage::Req {
        subscription_id, ..
    } = msg
    else {
        panic!("expected REQ rewrite, got {msg:?}");
    };
    assert_eq!(subscription_id, prev_id);
    yield_tasks().await;
}

#[then("the relay authentication state becomes Requested")]
async fn auth_becomes_requested(w: &mut W) {
    wait_auth_state(w.relay(), |s| *s == RelayAuthState::Requested, "Requested").await;
}

#[then("the relay authentication state becomes Unauthenticated")]
async fn auth_becomes_unauthenticated(w: &mut W) {
    wait_auth_state(
        w.relay(),
        |s| *s == RelayAuthState::Unauthenticated,
        "Unauthenticated",
    )
    .await;
}

#[then(expr = "the relay authentication state is Authenticating as {word}")]
fn auth_is_authenticating(w: &mut W, who: String) {
    assert_eq!(
        *w.relay().authentication().snapshot(),
        RelayAuthState::Authenticating(account_for(&who).public_key())
    );
}

#[then(expr = "the relay authentication state becomes Authenticated as {word}")]
async fn auth_becomes_authenticated(w: &mut W, who: String) {
    let pk = account_for(&who).public_key();
    wait_auth_state(
        w.relay(),
        |s| *s == RelayAuthState::Authenticated(pk),
        "Authenticated",
    )
    .await;
}

#[then("the relay authentication state is Rejected")]
fn auth_is_rejected(w: &mut W) {
    assert!(matches!(
        *w.relay().authentication().snapshot(),
        RelayAuthState::Rejected(_)
    ));
}

#[then("the relay authentication state becomes Rejected")]
async fn auth_becomes_rejected(w: &mut W) {
    wait_auth_state(
        w.relay(),
        |s| matches!(s, RelayAuthState::Rejected(_)),
        "Rejected",
    )
    .await;
}

#[then(expr = "the relay authentication state becomes Rejected with {string}")]
async fn auth_becomes_rejected_with(w: &mut W, reason: String) {
    wait_auth_state(
        w.relay(),
        |s| *s == RelayAuthState::Rejected(reason.clone()),
        &format!("Rejected({reason:?})"),
    )
    .await;
}

#[then(expr = "{word}'s on_closed callback has received nothing")]
fn on_closed_received_nothing(w: &mut W, _caller: String) {
    assert!(w.closed_messages.lock().unwrap().is_empty());
}

#[then(expr = "{word}'s send is still pending")]
async fn send_still_pending(w: &mut W, _caller: String) {
    let handle = w.sends.last_mut().expect("no pending send");
    assert!(
        timeout(Duration::from_millis(20), handle).await.is_err(),
        "send unexpectedly resolved"
    );
}

#[then(expr = "{word}'s waiting send resolves to {word} with message {string}")]
async fn waiting_send_resolves_to(w: &mut W, _caller: String, outcome: String, message: String) {
    let handle = w.sends.pop().expect("no waiting send");
    let actual = timeout(Duration::from_secs(3), handle)
        .await
        .expect("waiting send did not resolve");
    let expected = match outcome.as_str() {
        "Accepted" => Some(SendOutcome::Accepted { message }),
        "Refused" => Some(SendOutcome::Refused { message }),
        other => panic!("unexpected outcome {other}"),
    };
    assert_eq!(actual, expected);
}

#[then(expr = "the policy chain evaluated policies {string}")]
fn policy_chain_evaluated(w: &mut W, expected_csv: String) {
    let expected: Vec<String> = expected_csv
        .split(',')
        .map(|s| s.trim().to_owned())
        .collect();
    assert_eq!(*w.policy_chain_trace.lock().unwrap(), expected);
}

#[then(expr = "the auth policy was invoked {int} time(s)")]
fn auth_policy_invoked_count(w: &mut W, expected: usize) {
    assert_eq!(w.auth_policy_calls.load(Ordering::Acquire), expected);
}

#[when("check_connection is called on the relay")]
async fn check_connection_called(w: &mut W) {
    w.relay().check_connection();
    yield_tasks().await;
}

#[then(expr = "the transport has received {int} liveness check")]
#[then(expr = "the transport has received {int} liveness checks")]
fn transport_liveness_checks(w: &mut W, expected: usize) {
    assert_eq!(w.mock().liveness_checks(), expected);
}

#[tokio::main(flavor = "current_thread", start_paused = true)]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber()
        .max_concurrent_scenarios(1)
        .fail_on_skipped()
        .run_and_exit(dir)
        .await;
}
