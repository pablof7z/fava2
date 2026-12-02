use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_model::EventInput;
use fava_live::{Changes, Live, Value};
use fava_primitives::{FilterSnapshot, PublicKey, RelayUrl};
use fava_relay::{Relay, ReqState};
use fava_routing::{
    Destination, FavaRouting, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};
use fava_scope::Scope;
use fava_subscriptions::{FavaSubscriptions, Hooks, RelayRequest, RelayRequests, SubscribeInput};
use fava_test_support::TestAccount;
use fava_transport_mock::{MockTransport, Sent};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type AuthorTable = Vec<(PublicKey, Vec<RelayUrl>)>;
type Heard = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Placement {
    table: Arc<Mutex<AuthorTable>>,
    changed: Value<u64>,
    calls: Arc<AtomicUsize>,
}

impl Placement {
    fn new(table: AuthorTable, calls: Arc<AtomicUsize>) -> Self {
        Self {
            table: Arc::new(Mutex::new(table)),
            changed: Value::new(0),
            calls,
        }
    }

    fn set(&self, table: AuthorTable) {
        *self.table.lock().unwrap() = table;
        self.changed.set(*self.changed.snapshot() + 1).unwrap();
    }
}

struct StreamingRouter(Placement);
struct StreamingRouterWork(Placement, Vec<FilterSnapshot>);

impl Router for StreamingRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        self.0.calls.fetch_add(1, Ordering::AcqRel);
        let filters = request.as_read().unwrap().filters().to_vec();
        Box::new(StreamingRouterWork(self.0.clone(), filters))
    }
}

impl RouterWork for StreamingRouterWork {
    fn changes(&self) -> Option<Changes> {
        Some(self.0.changed.live().changes())
    }

    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let named = self
            .1
            .first()
            .and_then(|filter| filter.authors.clone())
            .unwrap_or_default();
        let table = self.0.table.lock().unwrap().clone();
        let mut by_relay = BTreeMap::<RelayUrl, BTreeSet<PublicKey>>::new();
        for (author, relays) in table.iter().filter(|(author, _)| named.contains(author)) {
            for relay in relays {
                by_relay.entry(relay.clone()).or_default().insert(*author);
            }
        }
        RouterObservation {
            destinations: by_relay
                .into_iter()
                .map(|(relay, authors)| Destination {
                    relay,
                    filters: self
                        .1
                        .iter()
                        .map(|filter| FilterSnapshot {
                            authors: Some(authors.clone()),
                            ..filter.clone()
                        })
                        .collect(),
                    covers: authors,
                })
                .collect(),
            finished: false,
        }
    }
}

#[derive(World)]
#[world(init = Self::new)]
struct W {
    routing: FavaRouting,
    placement: Option<Placement>,
    router_calls: Arc<AtomicUsize>,
    transport: MockTransport,
    refusing_transport: MockTransport,
    refusing_relays: Arc<Mutex<BTreeSet<RelayUrl>>>,
    factory_calls: Arc<AtomicUsize>,
    pool: Arc<Mutex<BTreeMap<RelayUrl, Relay>>>,
    recent_check_capacity: Option<NonZeroUsize>,
    owner: Option<FavaSubscriptions>,
    filters: Option<Value<Vec<FilterSnapshot>>>,
    sub: Option<RelayRequests>,
    second_sub: Option<RelayRequests>,
    live_sub: Option<RelayRequests>,
    extra_subs: Vec<RelayRequests>,
    retained_requests: Option<Live<Arc<[RelayRequest]>>>,
    heard: Heard,
    stored_note_id: Option<String>,
    time_paused: bool,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W").finish_non_exhaustive()
    }
}

impl Drop for W {
    fn drop(&mut self) {
        self.sub = None;
        self.second_sub = None;
        self.live_sub = None;
        self.extra_subs.clear();
        self.retained_requests = None;
        self.owner = None;
        self.pool.lock().unwrap().clear();
        if self.time_paused {
            tokio::time::resume();
        }
    }
}

impl W {
    fn new() -> Self {
        let refusing_transport = MockTransport::new();
        refusing_transport.refuse(true);
        Self {
            routing: FavaRouting::new(),
            placement: None,
            router_calls: Arc::new(AtomicUsize::new(0)),
            transport: MockTransport::new(),
            refusing_transport,
            refusing_relays: Arc::new(Mutex::new(BTreeSet::new())),
            factory_calls: Arc::new(AtomicUsize::new(0)),
            pool: Arc::new(Mutex::new(BTreeMap::new())),
            recent_check_capacity: None,
            owner: None,
            filters: None,
            sub: None,
            second_sub: None,
            live_sub: None,
            extra_subs: Vec::new(),
            retained_requests: None,
            heard: Heard::default(),
            stored_note_id: None,
            time_paused: false,
        }
    }

    fn owner(&mut self) -> FavaSubscriptions {
        if let Some(owner) = &self.owner {
            return owner.clone();
        }
        let transport = self.transport.clone();
        let refusing_transport = self.refusing_transport.clone();
        let refusing_relays = Arc::clone(&self.refusing_relays);
        let factory_calls = Arc::clone(&self.factory_calls);
        let pool = Arc::clone(&self.pool);
        let mut builder = FavaSubscriptions::builder(
            self.routing.clone(),
            Arc::new(move |url, _| {
                factory_calls.fetch_add(1, Ordering::AcqRel);
                pool.lock()
                    .unwrap()
                    .entry(url.clone())
                    .or_insert_with(|| {
                        let chosen = if refusing_relays.lock().unwrap().contains(url) {
                            refusing_transport.clone()
                        } else {
                            transport.clone()
                        };
                        Relay::builder(
                            url.clone(),
                            Arc::new(chosen),
                            EventInput {
                                record: Arc::new(|record, then| {
                                    if let Some(then) = then {
                                        then(Some(record.event));
                                    }
                                }),
                                settled: Arc::new(|task| task()),
                            },
                        )
                        .build()
                    })
                    .clone()
            }),
            Arc::new(|task| task()),
        );
        if let Some(capacity) = self.recent_check_capacity {
            builder = builder.recent_check_capacity(capacity);
        }
        let owner = builder.build();
        self.owner = Some(owner.clone());
        owner
    }

    fn hooks(&self) -> Hooks {
        let (seen, eose, closed, skipped) = (
            Arc::clone(&self.heard),
            Arc::clone(&self.heard),
            Arc::clone(&self.heard),
            Arc::clone(&self.heard),
        );
        Hooks {
            on_event_seen: Some(Arc::new(move |_, event, relay| {
                seen.lock()
                    .unwrap()
                    .push(format!("seen {} {relay}", event.id));
            })),
            on_eose: Some(Arc::new(move |_, relay| {
                eose.lock().unwrap().push(format!("eose {relay}"));
            })),
            on_closed: Some(Arc::new(move |_, relay, message| {
                closed
                    .lock()
                    .unwrap()
                    .push(format!("closed {relay} {message}"));
            })),
            on_skipped: Some(Arc::new(move |_, relay| {
                skipped.lock().unwrap().push(format!("skipped {relay}"));
            })),
        }
    }

    fn reqs_to(&self, relay: &RelayUrl) -> Vec<String> {
        self.transport
            .reqs()
            .into_iter()
            .filter(|(to, _, _)| to == relay)
            .map(|(_, id, _)| id)
            .collect()
    }

    fn all_closed_on(&self, relay: &RelayUrl) -> bool {
        let ids = self.reqs_to(relay);
        !ids.is_empty()
            && ids.iter().all(|req_id| {
                self.transport.sent().iter().any(|sent| {
                    matches!(
                        sent,
                        Sent::Close { relay: to, id }
                        if to == relay && id == req_id
                    )
                })
            })
    }

    fn any_open_on(&self, relay: &RelayUrl) -> bool {
        let ids = self.reqs_to(relay);
        !ids.is_empty()
            && ids.iter().any(|req_id| {
                !self.transport.sent().iter().any(|sent| {
                    matches!(
                        sent,
                        Sent::Close { relay: to, id }
                        if to == relay && id == req_id
                    )
                })
            })
    }

    async fn until(&self, mut done: impl FnMut() -> bool) {
        if self.time_paused {
            for _ in 0..50_000 {
                if done() {
                    return;
                }
                tokio::task::yield_now().await;
            }
        } else {
            for _ in 0..3_000 {
                if done() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
        panic!("condition was never reached");
    }

    async fn check_through_eose(&mut self, relays: Vec<RelayUrl>, filter: FilterSnapshot) {
        let owner = self.owner();
        let filters = Value::new(vec![filter]);
        let scope = Scope::default().with_exclusive_relays(relays);
        let sub = owner.subscribe(SubscribeInput {
            groupable: false,
            ..SubscribeInput::new(filters.live(), scope)
        });
        let progresses: Vec<_> = sub
            .requests()
            .snapshot()
            .iter()
            .map(|request| request.progress.clone())
            .collect();
        for mut progress in progresses {
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
        }
        sub.close();
        tokio::task::yield_now().await;
    }
}

fn key(name: &str) -> PublicKey {
    let byte = match name.trim() {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        "dave" => 4,
        other => panic!("unknown author {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

fn relay_url(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{}.example", name.trim())).unwrap()
}

fn parse_relays(list: &str) -> Vec<RelayUrl> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(relay_url)
        .collect()
}

fn parse_authors(list: &str) -> BTreeSet<PublicKey> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(key)
        .collect()
}

fn parse_kinds(list: &str) -> BTreeSet<u16> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u16>().expect("valid kind"))
        .collect()
}

fn parse_table(step: &Step) -> AuthorTable {
    step.table
        .as_ref()
        .expect("step requires a table")
        .rows
        .iter()
        .map(|row| {
            let [author, relays] = row.as_slice() else {
                panic!("author-relay table row must have 2 columns");
            };
            (key(author), parse_relays(relays))
        })
        .collect()
}

fn asked_relays(sub: &RelayRequests) -> BTreeSet<RelayUrl> {
    sub.requests()
        .snapshot()
        .iter()
        .map(|request| request.relay.url().clone())
        .collect()
}

fn assert_relay_asked_authors(
    sub: &RelayRequests,
    relay: &RelayUrl,
    expected_kinds: &BTreeSet<u16>,
    expected_authors: &BTreeSet<PublicKey>,
) {
    let snapshot = sub.requests().snapshot();
    let request = snapshot
        .iter()
        .find(|request| request.relay.url() == relay)
        .unwrap_or_else(|| panic!("expected request on {relay}"));
    let mut actual_kinds = BTreeSet::new();
    let mut actual_authors = BTreeSet::new();
    for filter in request.filters.iter() {
        if let Some(kinds) = &filter.kinds {
            actual_kinds.extend(kinds.iter().copied());
        }
        if let Some(authors) = &filter.authors {
            actual_authors.extend(authors.iter().copied());
        }
    }
    assert_eq!(&actual_kinds, expected_kinds, "kinds mismatch on {relay}");
    assert_eq!(
        &actual_authors, expected_authors,
        "authors mismatch on {relay}"
    );
}

#[given("paused time")]
fn paused_time(w: &mut W) {
    tokio::time::pause();
    w.time_paused = true;
}

#[given("silent relays")]
fn silent_relays(w: &mut W) {
    w.transport.silent(true);
}

#[given(expr = "recent check capacity is set to {int}")]
fn set_recent_check_capacity(w: &mut W, cap: usize) {
    w.recent_check_capacity = Some(NonZeroUsize::new(cap).expect("non-zero capacity"));
}

#[given("a streaming router mapping authors to relays")]
fn streaming_router(w: &mut W, step: &Step) {
    let placement = Placement::new(parse_table(step), Arc::clone(&w.router_calls));
    w.routing
        .install(Routers::new().with(StreamingRouter(placement.clone())));
    w.placement = Some(placement);
}

#[when("the router updates its author-to-relay map")]
fn update_router_map(w: &mut W, step: &Step) {
    w.placement
        .as_ref()
        .expect("install a streaming router first")
        .set(parse_table(step));
}

#[given(expr = "relay {string} holds a kind 1 note by {word} saying {string}")]
async fn relay_holds_note(w: &mut W, relay: String, author: String, body: String) {
    let note = TestAccount::new(&author).note(&body, 1).await;
    w.stored_note_id = Some(note.id.to_string());
    w.transport.relay(&relay_url(&relay)).store([note]);
}

#[given(expr = "relay {string} refuses all requests")]
fn relay_refuses_all(w: &mut W, relay: String) {
    w.refusing_relays.lock().unwrap().insert(relay_url(&relay));
}

#[given(expr = "a subscription on exclusive relays {string} for kind {int}")]
fn given_sub_exclusive_kind(w: &mut W, relays: String, kind: u16) {
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    w.sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
    w.filters = Some(filters);
}

#[given(
    expr = "a subscription on exclusive relays {string} for kind {int} with a retained requests handle"
)]
fn given_sub_with_retained(w: &mut W, relays: String, kind: u16) {
    given_sub_exclusive_kind(w, relays, kind);
    w.retained_requests = Some(w.sub.as_ref().unwrap().requests());
}

#[given(expr = "a live subscription on exclusive relays {string} for kind {int}")]
fn given_live_sub(w: &mut W, relays: String, kind: u16) {
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    w.live_sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
}

#[when(expr = "a subscription opens for kind {int} authors {string} with default scope")]
fn open_sub_default(w: &mut W, kind: u16, authors: String) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    w.sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), Scope::default())));
    w.filters = Some(filters);
}

#[when(expr = "a subscription opens for kind {int} with use_relays disabled")]
fn open_sub_use_relays_false(w: &mut W, kind: u16) {
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_use_relays(false);
    w.sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
    w.filters = Some(filters);
}

#[when(expr = "a subscription opens for kind {int} authors {string} with on_relays {string}")]
fn open_sub_on_relays(w: &mut W, kind: u16, authors: String, relays: String) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_on_relays(parse_relays(&relays));
    w.sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
    w.filters = Some(filters);
}

#[when(
    expr = "a subscription opens for kind {int} authors {string} with on_relays {string} then exclusive relays {string}"
)]
fn open_sub_on_then_exclusive(
    w: &mut W,
    kind: u16,
    authors: String,
    on: String,
    exclusive: String,
) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default()
        .with_on_relays(parse_relays(&on))
        .with_exclusive_relays(parse_relays(&exclusive));
    w.sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
    w.filters = Some(filters);
}

#[when(
    expr = "a second subscription opens for kind {int} authors {string} with empty exclusive relays"
)]
fn open_second_empty_exclusive(w: &mut W, kind: u16, authors: String) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_exclusive_relays(BTreeSet::new());
    w.second_sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
}

#[when(expr = "a second subscription opens for kind {int} authors {string} with default scope")]
fn open_second_default(w: &mut W, kind: u16, authors: String) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    w.second_sub = Some(owner.subscribe(SubscribeInput::new(filters.live(), Scope::default())));
}

#[when(expr = "the live filters change to kind {int}")]
fn change_live_filters_kind(w: &mut W, kind: u16) {
    w.filters
        .as_ref()
        .expect("subscription filters exist")
        .set(vec![FilterSnapshot::new().kind(kind)])
        .unwrap();
}

#[when("the live filters become empty")]
fn change_live_filters_empty(w: &mut W) {
    w.filters
        .as_ref()
        .expect("subscription filters exist")
        .set(vec![])
        .unwrap();
}

#[when(expr = "a listening subscription opens on exclusive relays {string} for kind {int}")]
fn open_listening_exclusive(w: &mut W, relays: String, kind: u16) {
    w.heard.lock().unwrap().clear();
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    let hooks = w.hooks();
    w.sub = Some(owner.subscribe(SubscribeInput {
        hooks,
        ..SubscribeInput::new(filters.live(), scope)
    }));
    w.filters = Some(filters);
}

#[when(
    expr = "a listening close_on_eose subscription opens on exclusive relays {string} for kind {int}"
)]
fn open_listening_close_on_eose(w: &mut W, relays: String, kind: u16) {
    w.heard.lock().unwrap().clear();
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    let hooks = w.hooks();
    w.sub = Some(owner.subscribe(SubscribeInput {
        close_on_eose: true,
        hooks,
        ..SubscribeInput::new(filters.live(), scope)
    }));
    w.filters = Some(filters);
}

#[when(expr = "a second groupable subscription opens on exclusive relays {string} for kind {int}")]
async fn open_second_groupable(w: &mut W, relays: String, kind: u16) {
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    w.extra_subs
        .push(owner.subscribe(SubscribeInput::new(filters.live(), scope)));
    tokio::time::sleep(Duration::from_millis(20)).await;
}

#[when(expr = "a non-groupable subscription opens on exclusive relays {string} for kind {int}")]
fn open_non_groupable(w: &mut W, relays: String, kind: u16) {
    let owner = w.owner();
    let filters = Value::new(vec![FilterSnapshot::new().kind(kind)]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    w.extra_subs.push(owner.subscribe(SubscribeInput {
        groupable: false,
        ..SubscribeInput::new(filters.live(), scope)
    }));
}

#[when("close() is called on the subscription")]
fn close_sub(w: &mut W) {
    w.sub.as_ref().expect("subscription exists").close();
}

#[when("close() is called on the subscription again")]
async fn close_sub_again(w: &mut W) {
    tokio::task::yield_now().await;
    w.sub.as_ref().expect("subscription exists").close();
    tokio::time::sleep(Duration::from_millis(20)).await;
}

#[when("the subscription is dropped")]
fn drop_sub(w: &mut W) {
    w.retained_requests = None;
    w.sub = None;
}

#[when(expr = "relay {string} answers its held requests with EOSE")]
async fn relay_answers_held(w: &mut W, relay: String) {
    w.transport.relay(&relay_url(&relay)).answer_held().await;
}

#[when(expr = "{word} is checked through EOSE on relays {string} for kind {int}")]
async fn checked_through_eose_kind(w: &mut W, author: String, relays: String, kind: u16) {
    let filter = FilterSnapshot::new().kind(kind).author(key(&author));
    w.check_through_eose(parse_relays(&relays), filter).await;
}

#[when(
    expr = "{word} is checked through EOSE on relays {string} for addressable kind {int} identifier {string}"
)]
async fn checked_through_eose_addressable(
    w: &mut W,
    author: String,
    relays: String,
    kind: u16,
    id: String,
) {
    let filter = FilterSnapshot::new()
        .kind(kind)
        .author(key(&author))
        .identifier(id);
    w.check_through_eose(parse_relays(&relays), filter).await;
}

#[when(expr = "time advances by {int} seconds")]
async fn advance_time(w: &mut W, seconds: u64) {
    assert!(w.time_paused, "time must be paused before advancing");
    tokio::time::advance(Duration::from_secs(seconds)).await;
}

#[when(
    expr = "a subscription opens for kind {int} authors {string} with accepted_staleness {int} seconds"
)]
fn open_sub_routed_staleness(w: &mut W, kind: u16, authors: String, secs: u64) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    w.sub = Some(owner.subscribe(SubscribeInput {
        accepted_staleness: Some(Duration::from_secs(secs)),
        ..SubscribeInput::new(filters.live(), Scope::default())
    }));
    w.filters = Some(filters);
}

#[when(
    expr = "a subscription on exclusive relays {string} for kind {int} authors {string} closes before EOSE"
)]
async fn close_before_eose(w: &mut W, relays: String, kind: u16, authors: String) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    let sub = owner.subscribe(SubscribeInput::new(filters.live(), scope));
    sub.close();
    tokio::task::yield_now().await;
}

#[when("relays answer immediately")]
async fn relays_answer_immediately(w: &mut W) {
    if let Some(sub) = w.sub.take() {
        sub.close();
    }
    w.transport.silent(false);
    tokio::task::yield_now().await;
}

#[when(
    expr = "a listening subscription opens on exclusive relays {string} for kind {int} authors {string} with accepted_staleness {int} seconds"
)]
fn open_listening_exclusive_staleness(
    w: &mut W,
    relays: String,
    kind: u16,
    authors: String,
    secs: u64,
) {
    w.heard.lock().unwrap().clear();
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    let hooks = w.hooks();
    w.sub = Some(owner.subscribe(SubscribeInput {
        accepted_staleness: Some(Duration::from_secs(secs)),
        hooks,
        ..SubscribeInput::new(filters.live(), scope)
    }));
    w.filters = Some(filters);
}

#[when(
    expr = "a subscription opens on exclusive relays {string} for kind {int} authors {string} with accepted_staleness {int} seconds"
)]
fn open_exclusive_staleness(w: &mut W, relays: String, kind: u16, authors: String, secs: u64) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    w.sub = Some(owner.subscribe(SubscribeInput {
        accepted_staleness: Some(Duration::from_secs(secs)),
        ..SubscribeInput::new(filters.live(), scope)
    }));
    w.filters = Some(filters);
}

#[when(
    expr = "a subscription opens on exclusive relays {string} for kinds {string} authors {string} with accepted_staleness {int} seconds"
)]
fn open_exclusive_kinds_staleness(
    w: &mut W,
    relays: String,
    kinds: String,
    authors: String,
    secs: u64,
) {
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kinds(parse_kinds(&kinds))
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    w.sub = Some(owner.subscribe(SubscribeInput {
        accepted_staleness: Some(Duration::from_secs(secs)),
        ..SubscribeInput::new(filters.live(), scope)
    }));
    w.filters = Some(filters);
}

#[when(
    expr = "a listening subscription opens on exclusive relays {string} for addressable kind {int} identifier {string} authors {string} with accepted_staleness {int} seconds"
)]
fn open_listening_addressable_staleness(
    w: &mut W,
    relays: String,
    kind: u16,
    id: String,
    authors: String,
    secs: u64,
) {
    w.heard.lock().unwrap().clear();
    let owner = w.owner();
    let filters = Value::new(vec![
        FilterSnapshot::new()
            .kind(kind)
            .identifier(id)
            .authors(parse_authors(&authors)),
    ]);
    let scope = Scope::default().with_exclusive_relays(parse_relays(&relays));
    let hooks = w.hooks();
    w.sub = Some(owner.subscribe(SubscribeInput {
        accepted_staleness: Some(Duration::from_secs(secs)),
        hooks,
        ..SubscribeInput::new(filters.live(), scope)
    }));
    w.filters = Some(filters);
}

#[then(expr = "the active requests ask relays {string}")]
fn then_active_relays(w: &mut W, relays: String) {
    let expected: BTreeSet<_> = parse_relays(&relays).into_iter().collect();
    assert_eq!(asked_relays(w.sub.as_ref().unwrap()), expected);
}

#[then(expr = "the active requests eventually ask relays {string}")]
async fn then_eventually_active_relays(w: &mut W, relays: String) {
    let expected: BTreeSet<_> = parse_relays(&relays).into_iter().collect();
    let sub = w.sub.as_ref().unwrap().clone();
    w.until(|| asked_relays(&sub) == expected).await;
}

#[then("the active requests are empty")]
fn then_active_empty(w: &mut W) {
    assert!(w.sub.as_ref().unwrap().requests().snapshot().is_empty());
}

#[then("the active requests eventually become empty")]
async fn then_eventually_empty(w: &mut W) {
    let sub = w.sub.as_ref().unwrap().clone();
    w.until(|| sub.requests().snapshot().is_empty()).await;
}

#[then("the second subscription has no active requests")]
fn then_second_empty(w: &mut W) {
    assert!(
        w.second_sub
            .as_ref()
            .unwrap()
            .requests()
            .snapshot()
            .is_empty()
    );
}

#[then(expr = "the relay factory was called {int} times")]
fn then_factory_calls(w: &mut W, expected: usize) {
    assert_eq!(w.factory_calls.load(Ordering::Acquire), expected);
}

#[then(expr = "the router was consulted {int} times")]
fn then_router_calls(w: &mut W, expected: usize) {
    assert_eq!(w.router_calls.load(Ordering::Acquire), expected);
}

#[then(expr = "relay {string} is asked for kind {int} authors {string}")]
fn then_relay_asked_kind_authors(w: &mut W, relay: String, kind: u16, authors: String) {
    assert_relay_asked_authors(
        w.sub.as_ref().unwrap(),
        &relay_url(&relay),
        &BTreeSet::from([kind]),
        &parse_authors(&authors),
    );
}

#[then(expr = "relay {string} is asked for kinds {string} authors {string}")]
fn then_relay_asked_kinds_authors(w: &mut W, relay: String, kinds: String, authors: String) {
    assert_relay_asked_authors(
        w.sub.as_ref().unwrap(),
        &relay_url(&relay),
        &parse_kinds(&kinds),
        &parse_authors(&authors),
    );
}

#[then(expr = "the second subscription asks relay {string} for kind {int} authors {string}")]
fn then_second_relay_asked_kind_authors(w: &mut W, relay: String, kind: u16, authors: String) {
    assert_relay_asked_authors(
        w.second_sub.as_ref().unwrap(),
        &relay_url(&relay),
        &BTreeSet::from([kind]),
        &parse_authors(&authors),
    );
}

#[then(expr = "relay {string} is asked for kind {int}")]
fn then_relay_asked_kind(w: &mut W, relay: String, kind: u16) {
    let url = relay_url(&relay);
    let snapshot = w.sub.as_ref().unwrap().requests().snapshot();
    let request = snapshot
        .iter()
        .find(|request| request.relay.url() == &url)
        .unwrap_or_else(|| panic!("expected request on {url}"));
    assert_eq!(
        request.filters.as_ref(),
        &[FilterSnapshot::new().kind(kind)]
    );
}

#[then(expr = "relay {string} is eventually asked for kind {int}")]
async fn then_relay_eventually_asked_kind(w: &mut W, relay: String, kind: u16) {
    let url = relay_url(&relay);
    let expected = vec![FilterSnapshot::new().kind(kind)];
    let sub = w.sub.as_ref().unwrap().clone();
    w.until(|| {
        sub.requests()
            .snapshot()
            .iter()
            .find(|request| request.relay.url() == &url)
            .is_some_and(|request| request.filters.as_ref() == expected.as_slice())
    })
    .await;
}

#[then(expr = "relay {string} has received {int} wire REQ")]
async fn then_relay_received_reqs(w: &mut W, relay: String, count: usize) {
    let url = relay_url(&relay);
    w.until(|| w.reqs_to(&url).len() == count).await;
}

#[then(expr = "relay {string} still has {int} wire REQ total")]
fn then_relay_still_has_reqs(w: &mut W, relay: String, count: usize) {
    assert_eq!(w.reqs_to(&relay_url(&relay)).len(), count);
}

#[then(expr = "relay {string} eventually has {int} wire REQs total")]
async fn then_relay_eventually_has_reqs(w: &mut W, relay: String, count: usize) {
    let url = relay_url(&relay);
    w.until(|| w.reqs_to(&url).len() == count).await;
}

#[then(expr = "every wire REQ on relay {string} is eventually closed")]
async fn then_all_closed_on(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    w.until(|| w.all_closed_on(&url)).await;
}

#[then(expr = "relay {string} wire REQ is still open")]
fn then_wire_req_open(w: &mut W, relay: String) {
    assert!(w.any_open_on(&relay_url(&relay)));
}

#[then("the retained requests handle is empty and closed")]
async fn then_retained_empty_and_closed(w: &mut W) {
    let retained = w
        .retained_requests
        .as_ref()
        .expect("retained requests handle exists");
    assert!(retained.snapshot().is_empty());
    assert!(retained.changes().changed().await.is_err());
}

#[then(expr = "relay {string} eventually reports event seen then EOSE")]
async fn then_event_seen_then_eose(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    let note_id = w.stored_note_id.clone().expect("stored note exists");
    let expected = vec![format!("seen {note_id} {url}"), format!("eose {url}")];
    w.until(|| {
        let got: Vec<_> = w
            .heard
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.ends_with(&format!(" {url}")) || line.contains(&format!(" {url} ")))
            .cloned()
            .collect();
        got == expected
    })
    .await;
}

#[then(expr = "relay {string} progress reads EOSE")]
fn then_progress_eose(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    let snapshot = w.sub.as_ref().unwrap().requests().snapshot();
    let request = snapshot
        .iter()
        .find(|request| request.relay.url() == &url)
        .unwrap();
    assert!(request.progress.snapshot().eose);
}

#[then(expr = "relay {string} eventually reports CLOSED with {string}")]
async fn then_reports_closed(w: &mut W, relay: String, message: String) {
    let url = relay_url(&relay);
    let expected = format!("closed {url} {message}");
    w.until(|| w.heard.lock().unwrap().iter().any(|line| line == &expected))
        .await;
}

#[then(expr = "relay {string} progress reads CLOSED with {string}")]
fn then_progress_closed(w: &mut W, relay: String, message: String) {
    let url = relay_url(&relay);
    let snapshot = w.sub.as_ref().unwrap().requests().snapshot();
    let request = snapshot
        .iter()
        .find(|request| request.relay.url() == &url)
        .unwrap();
    assert_eq!(request.progress.snapshot().state, ReqState::Closed(message));
}

#[then(expr = "the hooks have heard EOSE for {string}")]
fn then_heard_eose(w: &mut W, relay: String) {
    let expected = format!("eose {}", relay_url(&relay));
    assert!(w.heard.lock().unwrap().iter().any(|line| line == &expected));
}

#[then(expr = "the hooks have heard skipped for {string}")]
fn then_heard_skipped(w: &mut W, relay: String) {
    let expected = format!("skipped {}", relay_url(&relay));
    assert_eq!(*w.heard.lock().unwrap(), [expected]);
}

#[then("the hooks have heard no skips")]
fn then_heard_no_skips(w: &mut W) {
    assert!(
        w.heard
            .lock()
            .unwrap()
            .iter()
            .all(|line| !line.starts_with("skipped"))
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber()
        .max_concurrent_scenarios(1)
        .fail_on_skipped()
        .run_and_exit(dir)
        .await;
}
