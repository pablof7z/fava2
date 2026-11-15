use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_model::EventInput;
use fava_primitives::{FilterSnapshot, PublicKey, RelayUrl};
use fava_relay::{Connection, Relay, Req, ReqOptions};
use fava_transport_mock::{MockTransport, Sent};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{Instant, advance, timeout};

const DEBOUNCE: Duration = Duration::from_millis(5);
const PROBE_KIND: u16 = u16::MAX;

#[derive(Default, World)]
struct W {
    fixture: Option<Fixture>,
    staged: Vec<(Duration, FilterSnapshot, bool)>,
    requests: Vec<Option<Req>>,
    shared: Option<String>,
    separate: Vec<String>,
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

#[given("relay1 is connected")]
async fn connected(w: &mut W) {
    let transport = MockTransport::new();
    let relay = Relay::with_req_debounce(
        RelayUrl::parse("wss://relay1.example").unwrap(),
        Arc::new(transport.clone()),
        EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        },
        DEBOUNCE,
    );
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
