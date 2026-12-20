use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_event_model::{EventCallback, EventInput, EventWithRelays};
use fava_live::{Changes, Value};
use fava_primitives::{Event, EventId, KIND_TEXT_NOTE, PublicKey, RelayUrl, Signature, Timestamp};
use fava_publications::{
    FavaPublications, PublicationId, PublicationRecord, PublicationState, PublicationStore,
    PublishError, RelayAnswer, StoreFailure,
};
use fava_relay::Relay;
use fava_routing::{
    Destination, FavaRouting, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};
use fava_scope::Scope;
use fava_signer::{SignError, Signer, SignerError, SignerFuture};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StoreMode {
    #[default]
    Normal,
    AlwaysFail,
    FailAfterAdmission,
}

#[derive(Clone, Default)]
struct TestStore {
    records: Arc<Mutex<Vec<PublicationRecord>>>,
    mode: Arc<Mutex<StoreMode>>,
    saves: Arc<AtomicUsize>,
}

impl TestStore {
    fn with_mode(mode: StoreMode) -> Self {
        Self {
            records: Arc::default(),
            mode: Arc::new(Mutex::new(mode)),
            saves: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn all(&self) -> Vec<PublicationRecord> {
        self.records.lock().unwrap().clone()
    }
}

impl PublicationStore for TestStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.records.lock().unwrap().clone())
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        let count = self.saves.fetch_add(1, Ordering::SeqCst);
        let mode = *self.mode.lock().unwrap();
        match mode {
            StoreMode::AlwaysFail => return Err(StoreFailure::new("store unavailable")),
            StoreMode::FailAfterAdmission if count > 0 => {
                return Err(StoreFailure::new("later save failed"));
            }
            StoreMode::Normal | StoreMode::FailAfterAdmission => {}
        }
        let mut records = self.records.lock().unwrap();
        records.retain(|record| record.id != publication.id);
        records.push(publication.clone());
        Ok(())
    }
}

/// Async signer that waits on a channel before delegating to a real `Signer`.
struct DeferredSigner {
    inner: Arc<dyn Signer>,
    release: Mutex<Option<oneshot::Receiver<()>>>,
}

impl DeferredSigner {
    fn new(inner: Arc<dyn Signer>) -> (Arc<Self>, oneshot::Sender<()>) {
        let (tx, rx) = oneshot::channel();
        (
            Arc::new(Self {
                inner,
                release: Mutex::new(Some(rx)),
            }),
            tx,
        )
    }
}

impl Signer for DeferredSigner {
    fn public_key(&self) -> PublicKey {
        self.inner.public_key()
    }

    fn signature(&self, event: &Event) -> SignerFuture<Signature> {
        let inner = Arc::clone(&self.inner);
        let event = event.clone();
        let rx = self.release.lock().unwrap().take();
        Box::pin(async move {
            if let Some(rx) = rx {
                let _ = rx.await;
            }
            inner.signature(&event).await
        })
    }
}

struct RefusingSigner {
    pubkey: PublicKey,
    reason: String,
}

impl Signer for RefusingSigner {
    fn public_key(&self) -> PublicKey {
        self.pubkey
    }

    fn signature(&self, _: &Event) -> SignerFuture<Signature> {
        let reason = self.reason.clone();
        Box::pin(async move { Err(SignerError::new(reason)) })
    }
}

struct CountingRouter(Arc<AtomicUsize>);

impl Router for CountingRouter {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::new(EmptyFinishedWork)
    }
}

struct EmptyFinishedWork;

impl RouterWork for EmptyFinishedWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: Vec::new(),
            finished: true,
        }
    }
}

struct DynamicRouter(Value<RouterObservation>);

impl Router for DynamicRouter {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(DynamicWork(self.0.clone()))
    }
}

struct DynamicWork(Value<RouterObservation>);

impl RouterWork for DynamicWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        self.0.snapshot().as_ref().clone()
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.0.live().changes())
    }
}

type IntendedLog = Arc<Mutex<Vec<(EventId, BTreeSet<RelayUrl>)>>>;

#[derive(Default, World)]
struct W {
    store: TestStore,
    transport: MockTransport,
    relays: Arc<Mutex<BTreeMap<RelayUrl, Relay>>>,
    routing: Option<FavaRouting>,
    counting_router_opens: Arc<AtomicUsize>,
    dynamic_route: Option<Value<RouterObservation>>,
    publications: Option<FavaPublications>,
    emitted: Arc<Mutex<Vec<EventWithRelays>>>,
    emitted_seen: usize,
    intended: IntendedLog,
    stops: Arc<Mutex<Vec<EventId>>>,
    signed_event: Option<Arc<Event>>,
    deferred_signer: Option<Arc<DeferredSigner>>,
    deferred_release: Option<oneshot::Sender<()>>,
    refusing_signer: Option<Arc<dyn Signer>>,
    last_publish: Option<Result<PublicationId, PublishError>>,
    first_id: Option<PublicationId>,
    second_id: Option<PublicationId>,
    original_event_id: Option<EventId>,
    live_wake: Option<oneshot::Receiver<()>>,
}

impl fmt::Debug for W {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("W")
            .field("first_id", &self.first_id)
            .field("second_id", &self.second_id)
            .field("last_publish", &self.last_publish)
            .finish_non_exhaustive()
    }
}

fn discarded() -> EventCallback {
    Arc::new(|_| {})
}

fn relay_input(emitted: Arc<Mutex<Vec<EventWithRelays>>>) -> EventInput {
    EventInput {
        record: Arc::new(move |record, _| {
            emitted.lock().unwrap().push(record);
        }),
        settled: Arc::new(|task| task()),
    }
}

fn parse_relay(url: &str) -> RelayUrl {
    RelayUrl::parse(url).expect("valid relay url")
}

fn table_relays(step: &Step) -> BTreeSet<RelayUrl> {
    let Some(table) = step.table.as_ref() else {
        return BTreeSet::new();
    };
    table
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("a relay table has one relay URL per row");
            };
            parse_relay(cell)
        })
        .collect()
}

impl W {
    fn account(name: &str) -> TestAccount {
        TestAccount::new(name)
    }

    fn pubs(&self) -> &FavaPublications {
        self.publications
            .as_ref()
            .expect("open publications before using it")
    }

    fn current_id(&self) -> PublicationId {
        self.last_publish
            .as_ref()
            .expect("publish an event first")
            .as_ref()
            .copied()
            .expect("publishing should have succeeded")
    }

    fn current_state(&self) -> Arc<PublicationState> {
        self.pubs()
            .publication(self.current_id())
            .expect("retained publication")
            .snapshot()
    }

    fn attach_callbacks(&mut self, publications: &FavaPublications) {
        self.emitted = Arc::default();
        self.emitted_seen = 0;
        self.intended = Arc::default();
        self.stops = Arc::default();
        let emitted = Arc::clone(&self.emitted);
        publications.on_event(Arc::new(move |record| {
            emitted.lock().unwrap().push(record);
        }));
        let intended = Arc::clone(&self.intended);
        publications.on_intended_relays(Arc::new(move |id, relays| {
            intended.lock().unwrap().push((id, relays));
        }));
        let stops = Arc::clone(&self.stops);
        publications.on_stop(Arc::new(move |id| {
            stops.lock().unwrap().push(id);
        }));
    }

    fn open_with_store(&mut self, store: TestStore) {
        self.store = store.clone();
        self.transport = MockTransport::new();
        self.relays = Arc::default();
        self.routing = Some(FavaRouting::new());
        let publications = FavaPublications::open(store).expect("open store");
        self.attach_callbacks(&publications);
        self.publications = Some(publications);
    }

    fn start_delivery_now(&mut self) {
        let routing = self.routing.clone().unwrap_or_default();
        let transport = self.transport.clone();
        let relays = Arc::clone(&self.relays);
        let emitted = Arc::clone(&self.emitted);
        self.pubs().start_delivery(routing, move |url, _account| {
            let mut map = relays.lock().unwrap();
            map.entry(url.clone())
                .or_insert_with(|| {
                    Relay::builder(
                        url,
                        Arc::new(transport.clone()),
                        relay_input(Arc::clone(&emitted)),
                    )
                    .build()
                })
                .clone()
        });
    }

    fn record_publish(&mut self, result: Result<PublicationId, PublishError>) {
        if let Ok(id) = result {
            if self.first_id.is_none() {
                self.first_id = Some(id);
            } else {
                self.second_id = Some(id);
            }
            if let Some(live) = self.pubs().publication(id) {
                self.original_event_id = Some(live.snapshot().record.event.id);
            }
        }
        self.last_publish = Some(result);
    }
}

async fn wait_until(what: &str, mut predicate: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !predicate() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for: {what}"));
}

#[given("an open publications instance")]
fn open_publications(w: &mut W) {
    w.open_with_store(TestStore::default());
}

#[given("an open publications instance with delivery started")]
fn open_publications_with_delivery(w: &mut W) {
    w.open_with_store(TestStore::default());
    w.start_delivery_now();
}

#[given("an open publications instance with delivery started and a counting router")]
fn open_with_counting_router(w: &mut W) {
    w.open_with_store(TestStore::default());
    let opens = Arc::new(AtomicUsize::new(0));
    w.counting_router_opens = Arc::clone(&opens);
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(CountingRouter(opens)));
    w.routing = Some(routing);
    w.start_delivery_now();
}

#[given("an open publications instance with delivery started and a dynamic router")]
fn open_with_dynamic_router(w: &mut W) {
    w.open_with_store(TestStore::default());
    let observation = Value::new(RouterObservation {
        destinations: Vec::new(),
        finished: false,
    });
    w.dynamic_route = Some(observation.clone());
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(DynamicRouter(observation)));
    w.routing = Some(routing);
    w.start_delivery_now();
}

#[given("an open publications instance backed by a store that always fails saves")]
fn open_always_failing_store(w: &mut W) {
    w.open_with_store(TestStore::with_mode(StoreMode::AlwaysFail));
}

#[given("an open publications instance backed by a store that fails after admission")]
fn open_fail_after_admission_store(w: &mut W) {
    w.open_with_store(TestStore::with_mode(StoreMode::FailAfterAdmission));
}

#[given(expr = "an already-signed event by {word} with content {string}")]
async fn already_signed_event(w: &mut W, author: String, content: String) {
    let account = W::account(&author);
    let event = account.note(&content, 1).await;
    w.signed_event = Some(Arc::new(event));
}

#[given(expr = "a deferred async signer for {word}")]
fn deferred_async_signer(w: &mut W, author: String) {
    let account = W::account(&author);
    let (signer, release) = DeferredSigner::new(account.signer());
    w.deferred_signer = Some(signer);
    w.deferred_release = Some(release);
}

#[given(expr = "a refusing signer for {word} with error {string}")]
fn refusing_signer(w: &mut W, author: String, error: String) {
    let pubkey = W::account(&author).public_key();
    w.refusing_signer = Some(Arc::new(RefusingSigner {
        pubkey,
        reason: error,
    }));
}

#[given(expr = "relay {string} is silent")]
fn relay_is_silent(w: &mut W, url: String) {
    w.transport.relay(&parse_relay(&url)).silent(true);
}

#[when(expr = "{word} publishes a kind {int} builder with content {string} to exclusive relays")]
fn publish_builder_exclusive(w: &mut W, caller: String, kind: u16, content: String, step: &Step) {
    let signer = W::account(&caller).signer();
    let builder = EventBuilder::new().kind(kind).set_content(content);
    let scope = Scope::default()
        .with_session(signer)
        .with_exclusive_relays(table_relays(step));
    let result = w.pubs().publish(builder, scope);
    w.record_publish(result);
}

#[when(
    expr = "{word} publishes a kind {int} builder at creation time {int} with content {string} using the deferred signer to exclusive relays"
)]
fn publish_builder_deferred_at_time(
    w: &mut W,
    _caller: String,
    kind: u16,
    seconds: u64,
    content: String,
    step: &Step,
) {
    let signer: Arc<dyn Signer> = w
        .deferred_signer
        .as_ref()
        .expect("configure a deferred signer first")
        .clone();
    let builder = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(seconds))
        .set_content(content);
    let scope = Scope::default()
        .with_session(signer)
        .with_exclusive_relays(table_relays(step));
    let result = w.pubs().publish(builder, scope);
    w.record_publish(result);
}

#[when(
    expr = "{word} publishes a kind {int} builder with content {string} using the deferred signer to exclusive relays"
)]
fn publish_builder_deferred(w: &mut W, _caller: String, kind: u16, content: String, step: &Step) {
    let signer: Arc<dyn Signer> = w
        .deferred_signer
        .as_ref()
        .expect("configure a deferred signer first")
        .clone();
    let builder = EventBuilder::new().kind(kind).set_content(content);
    let scope = Scope::default()
        .with_session(signer)
        .with_exclusive_relays(table_relays(step));
    let result = w.pubs().publish(builder, scope);
    w.record_publish(result);
}

#[when(
    expr = "{word} publishes a kind {int} builder with content {string} using the refusing signer to exclusive relays"
)]
fn publish_builder_refusing(w: &mut W, _caller: String, kind: u16, content: String, step: &Step) {
    let signer = w
        .refusing_signer
        .as_ref()
        .expect("configure a refusing signer first")
        .clone();
    let builder = EventBuilder::new().kind(kind).set_content(content);
    let scope = Scope::default()
        .with_session(signer)
        .with_exclusive_relays(table_relays(step));
    let result = w.pubs().publish(builder, scope);
    w.record_publish(result);
}

#[when(expr = "{word} republishes that signed event to exclusive relays")]
fn republish_signed_exclusive(w: &mut W, caller: String, step: &Step) {
    let signer = W::account(&caller).signer();
    let event = w
        .signed_event
        .as_ref()
        .expect("signed event fixture")
        .clone();
    let scope = Scope::default()
        .with_session(signer)
        .with_exclusive_relays(table_relays(step));
    let result = w.pubs().publish(event, scope);
    w.record_publish(result);
}

#[when(expr = "{word} republishes that signed event a second time to exclusive relays")]
fn republish_signed_second_time(w: &mut W, caller: String, step: &Step) {
    republish_signed_exclusive(w, caller, step);
}

#[when(expr = "{word} publishes that signed event with relays disabled")]
fn publish_relays_disabled(w: &mut W, caller: String) {
    let signer = W::account(&caller).signer();
    let event = w
        .signed_event
        .as_ref()
        .expect("signed event fixture")
        .clone();
    let scope = Scope::default().with_session(signer).with_use_relays(false);
    let result = w.pubs().publish(event, scope);
    w.record_publish(result);
}

#[when(
    expr = "{word} publishes an unsigned event authored by {word} with no signer to exclusive relay {string}"
)]
fn publish_unsigned_no_signer(w: &mut W, _caller: String, author: String, relay: String) {
    let author_pk = W::account(&author).public_key();
    let unsigned = Arc::new(
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("unsigned")
            .finalize(author_pk)
            .unwrap(),
    );
    let scope = Scope::default().with_exclusive_relays([parse_relay(&relay)]);
    let result = w.pubs().publish(unsigned, scope);
    w.record_publish(result);
}

#[when(
    expr = "{word} publishes an unsigned event authored by {word} with {word}'s signer to exclusive relay {string}"
)]
fn publish_unsigned_wrong_signer(
    w: &mut W,
    _caller: String,
    author: String,
    signer_name: String,
    relay: String,
) {
    let author_pk = W::account(&author).public_key();
    let signer = W::account(&signer_name).signer();
    let unsigned = Arc::new(
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("mismatch")
            .finalize(author_pk)
            .unwrap(),
    );
    let scope = Scope::default()
        .with_session(signer)
        .with_exclusive_relays([parse_relay(&relay)]);
    let result = w.pubs().publish(unsigned, scope);
    w.record_publish(result);
}

#[when(
    expr = "{word} publishes that signed event with on_relays {string} and exclusive_relays {string}"
)]
fn publish_on_and_exclusive(w: &mut W, caller: String, on_relay: String, exclusive_relay: String) {
    let signer = W::account(&caller).signer();
    let event = w
        .signed_event
        .as_ref()
        .expect("signed event fixture")
        .clone();
    let scope = Scope::default()
        .with_session(signer)
        .with_on_relays([parse_relay(&on_relay)])
        .with_exclusive_relays([parse_relay(&exclusive_relay)]);
    let result = w.pubs().publish(event, scope);
    w.record_publish(result);
}

#[when(expr = "{word} publishes that signed event with on_relays {string}")]
fn publish_on_relays(w: &mut W, caller: String, on_relay: String) {
    let signer = W::account(&caller).signer();
    let event = w
        .signed_event
        .as_ref()
        .expect("signed event fixture")
        .clone();
    let scope = Scope::default()
        .with_session(signer)
        .with_on_relays([parse_relay(&on_relay)]);
    let result = w.pubs().publish(event, scope);
    w.record_publish(result);
}

#[when(expr = "{word}'s deferred signer resolves with a valid signature")]
fn resolve_deferred_signer(w: &mut W, _author: String) {
    let release = w
        .deferred_release
        .take()
        .expect("deferred signer release handle");
    let _ = release.send(());
}

#[when(expr = "relay {string} answers accepted with {string}")]
fn relay_answers_accepted(w: &mut W, relay: String, message: String) {
    let id = w.current_id();
    w.emitted_seen = w.emitted.lock().unwrap().len();
    w.pubs()
        .answer(id, parse_relay(&relay), RelayAnswer::Accepted { message });
}

#[when(expr = "relay {string} answers refused with {string}")]
fn relay_answers_refused(w: &mut W, relay: String, message: String) {
    let id = w.current_id();
    w.emitted_seen = w.emitted.lock().unwrap().len();
    w.pubs()
        .answer(id, parse_relay(&relay), RelayAnswer::Refused { message });
}

#[when("publications is reopened from the same store")]
fn reopen_same_store(w: &mut W) {
    let store = w.store.clone();
    let publications = FavaPublications::open(store).expect("reopen store");
    publications.on_event(discarded());
    w.publications = Some(publications);
}

#[when("publications is reopened from the same store with fresh callbacks")]
fn reopen_same_store_fresh_callbacks(w: &mut W) {
    let store = w.store.clone();
    w.transport = MockTransport::new();
    w.relays = Arc::default();
    w.routing = Some(FavaRouting::new());
    let publications = FavaPublications::open(store).expect("reopen store");
    w.attach_callbacks(&publications);
    w.publications = Some(publications);
}

#[when("restore_events runs")]
fn run_restore_events(w: &mut W) {
    w.pubs().restore_events();
}

#[when("delivery starts on the reopened instance")]
fn start_delivery_reopened(w: &mut W) {
    w.start_delivery_now();
}

#[when(expr = "{word}'s signer is bound via bind_signer")]
fn bind_signer_for_author(w: &mut W, author: String) {
    let signer = W::account(&author).signer();
    w.pubs().bind_signer(signer);
}

#[when(expr = "the dynamic router adds relay {string} and finishes")]
fn dynamic_router_adds_and_finishes(w: &mut W, relay: String) {
    let value = w
        .dynamic_route
        .as_ref()
        .expect("configure dynamic router first");
    value
        .set(RouterObservation {
            destinations: vec![Destination {
                relay: parse_relay(&relay),
                filters: Vec::new(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        })
        .unwrap();
}

#[when(expr = "{word} stops the publication")]
fn stop_current_publication(w: &mut W, _caller: String) {
    let id = w.current_id();
    w.pubs().stop(id);
}

#[when(expr = "{word} stops the first publication")]
fn stop_first_publication(w: &mut W, _caller: String) {
    let id = w.first_id.expect("first publication id");
    w.pubs().stop(id);
}

#[when(expr = "{word} stops the second publication")]
fn stop_second_publication(w: &mut W, _caller: String) {
    let id = w.second_id.expect("second publication id");
    w.pubs().stop(id);
}

#[then("publishing succeeds")]
fn publishing_succeeds(w: &mut W) {
    let result = w.last_publish.as_ref().expect("publish first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("publishing fails with no delivery path")]
fn publishing_fails_no_delivery_path(w: &mut W) {
    assert!(matches!(
        w.last_publish.as_ref(),
        Some(Err(PublishError::NoDeliveryPath))
    ));
}

#[then("publishing fails with no signer")]
fn publishing_fails_no_signer(w: &mut W) {
    assert!(matches!(
        w.last_publish.as_ref(),
        Some(Err(PublishError::NoSigner))
    ));
}

#[then("publishing fails with signer mismatch")]
fn publishing_fails_signer_mismatch(w: &mut W) {
    assert!(matches!(
        w.last_publish.as_ref(),
        Some(Err(PublishError::SignerMismatch { .. }))
    ));
}

#[then("publishing fails with a store error")]
fn publishing_fails_store(w: &mut W) {
    assert!(matches!(
        w.last_publish.as_ref(),
        Some(Err(PublishError::Store(_)))
    ));
}

#[then(expr = "the stored record for the publication is authored by {word} with session {word}")]
fn stored_record_author_session(w: &mut W, author: String, session: String) {
    let author_pk = W::account(&author).public_key();
    let session_pk = W::account(&session).public_key();
    let id = w.current_id();
    let record = w
        .store
        .all()
        .into_iter()
        .find(|record| record.id == id)
        .expect("record in store");
    assert_eq!(record.event.pubkey, author_pk);
    assert_eq!(record.session, Some(session_pk));
}

#[then("the stored record for the publication is unsigned")]
fn stored_record_unsigned(w: &mut W) {
    let id = w.current_id();
    let record = w
        .store
        .all()
        .into_iter()
        .find(|record| record.id == id)
        .expect("record in store");
    assert!(record.event.sig.is_none());
}

#[then("the stored record for the publication keeps the original event id and signature")]
fn stored_record_keeps_event(w: &mut W) {
    let expected = w.signed_event.as_ref().expect("signed event fixture");
    let id = w.current_id();
    let record = w
        .store
        .all()
        .into_iter()
        .find(|record| record.id == id)
        .expect("record in store");
    assert_eq!(record.event.id, expected.id);
    assert_eq!(record.event.sig, expected.sig);
    assert!(record.event.sig.is_some());
}

#[then("the two publications have distinct publication ids")]
fn two_distinct_ids(w: &mut W) {
    let first = w.first_id.expect("first publication id");
    let second = w.second_id.expect("second publication id");
    assert_ne!(first, second);
}

#[then(expr = "the store contains {int} publication records")]
fn store_contains_count(w: &mut W, count: usize) {
    assert_eq!(w.store.all().len(), count);
}

#[then(expr = "on_event emitted {int} events")]
fn on_event_emitted_count(w: &mut W, count: usize) {
    assert_eq!(w.emitted.lock().unwrap().len(), count);
}

#[then("on_event did not emit a new event")]
fn on_event_no_new_event(w: &mut W) {
    assert_eq!(w.emitted.lock().unwrap().len(), w.emitted_seen);
}

#[then("on_event emitted the publication event with confirmed relays")]
fn on_event_emitted_with_relays(w: &mut W, step: &Step) {
    let expected_id = w.current_state().record.event.id;
    let expected_relays = table_relays(step);
    let emitted = w.emitted.lock().unwrap();
    let last = emitted.last().expect("at least one emitted event");
    assert_eq!(last.event.id, expected_id);
    assert_eq!(last.relays, expected_relays);
}

#[then(
    expr = "on_event emitted the publication event unsigned at creation time {int} with empty confirmed relays"
)]
fn on_event_emitted_unsigned_at_time(w: &mut W, seconds: u64) {
    let expected_id = w.current_state().record.event.id;
    let emitted = w.emitted.lock().unwrap();
    let last = emitted.last().expect("at least one emitted event");
    assert_eq!(last.event.id, expected_id);
    assert!(last.event.sig.is_none());
    assert_eq!(last.event.created_at, Timestamp::from_secs(seconds));
    assert!(last.relays.is_empty());
}

#[then("on_event emitted the signed publication event with confirmed relays")]
fn on_event_emitted_signed_with_relays(w: &mut W, step: &Step) {
    let expected_id = w.current_state().record.event.id;
    let expected_relays = table_relays(step);
    let emitted = w.emitted.lock().unwrap();
    let last = emitted.last().expect("at least one emitted event");
    assert_eq!(last.event.id, expected_id);
    assert!(last.event.sig.is_some());
    assert_eq!(last.relays, expected_relays);
}

#[then("on_intended_relays projected the publication event with relays")]
fn on_intended_projected_relays(w: &mut W, step: &Step) {
    let expected_id = w.current_state().record.event.id;
    let expected_relays = table_relays(step);
    let intended = w.intended.lock().unwrap();
    let (id, relays) = intended.last().expect("at least one intended projection");
    assert_eq!(*id, expected_id);
    assert_eq!(*relays, expected_relays);
}

#[then(expr = "on_stop emitted {int} stops")]
fn on_stop_count(w: &mut W, count: usize) {
    assert_eq!(w.stops.lock().unwrap().len(), count);
}

#[then("on_stop emitted the publication event id")]
fn on_stop_emitted_id(w: &mut W) {
    let expected_id = w.current_state().record.event.id;
    let stops = w.stops.lock().unwrap();
    assert_eq!(stops.last().copied(), Some(expected_id));
}

#[then(expr = "the publication eventually reaches relay {string} as accepted")]
async fn eventually_accepted_on_relay(w: &mut W, url: String) {
    let relay = parse_relay(&url);
    let id = w.current_id();
    let pubs = w.pubs().clone();
    wait_until("relay accepted", || {
        pubs.publication(id).is_some_and(|live| {
            matches!(
                live.snapshot().record.answers.get(&relay),
                Some(RelayAnswer::Accepted { .. })
            )
        })
    })
    .await;
}

#[then(expr = "relay {string} received the exact signed event")]
fn relay_received_exact_signed_event(w: &mut W, url: String) {
    let relay = parse_relay(&url);
    let expected = w.signed_event.as_ref().expect("signed event fixture");
    let received: Vec<Event> = w
        .transport
        .events()
        .into_iter()
        .filter(|(r, _)| r == &relay)
        .map(|(_, e)| e)
        .collect();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].id, expected.id);
    assert_eq!(received[0].pubkey, expected.pubkey);
    assert_eq!(received[0].sig, expected.sig);
}

#[then(expr = "relay {string} received {int} connection attempts")]
async fn relay_connection_attempts(w: &mut W, url: String, expected: usize) {
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(w.transport.relay(&parse_relay(&url)).connects(), expected);
}

#[then(expr = "relay {string} eventually receives a connection attempt")]
async fn relay_eventually_connects(w: &mut W, url: String) {
    let relay = parse_relay(&url);
    let transport = w.transport.clone();
    wait_until("relay connection attempt", || {
        transport.relay(&relay).connects() > 0
    })
    .await;
}

#[then(expr = "the publication's live signature state is {string}")]
fn live_signature_state(w: &mut W, expected: String) {
    assert_eq!(w.current_state().signature_state().to_string(), expected);
}

#[then(
    expr = "the publication eventually becomes signed keeping its original id and creation time {int}"
)]
async fn eventually_signed_with_metadata(w: &mut W, seconds: u64) {
    let id = w.current_id();
    let original_id = w.original_event_id.expect("original event id");
    let pubs = w.pubs().clone();
    wait_until("publication signed", || {
        pubs.publication(id)
            .is_some_and(|live| live.snapshot().record.event.sig.is_some())
    })
    .await;
    let state = w.current_state();
    assert_eq!(state.record.event.id, original_id);
    assert_eq!(state.record.event.created_at, Timestamp::from_secs(seconds));
    assert!(state.record.event.sig.is_some());
}

#[then("the publication eventually becomes signed")]
async fn eventually_signed(w: &mut W) {
    let id = w.current_id();
    let pubs = w.pubs().clone();
    wait_until("publication signed", || {
        pubs.publication(id)
            .is_some_and(|live| live.snapshot().record.event.sig.is_some())
    })
    .await;
}

#[then(expr = "the publication eventually reports a signing error containing {string}")]
async fn eventually_signing_error(w: &mut W, needle: String) {
    let id = w.current_id();
    let pubs = w.pubs().clone();
    wait_until("signing error", || {
        pubs.publication(id).is_some_and(|live| {
            live.snapshot()
                .signing_error
                .as_ref()
                .is_some_and(|err| err.to_string().contains(&needle))
        })
    })
    .await;
}

#[then(expr = "the publication eventually reports signer unavailable for {word}")]
async fn eventually_signer_unavailable(w: &mut W, author: String) {
    let expected_pk = W::account(&author).public_key();
    let id = w.current_id();
    let pubs = w.pubs().clone();
    wait_until("signer unavailable", || {
        pubs.publication(id).is_some_and(|live| {
            matches!(
                live.snapshot().signing_error,
                Some(SignError::SignerUnavailable(pk)) if pk == expected_pk
            )
        })
    })
    .await;
}

#[then("the reopened publication has no signing error")]
fn reopened_no_signing_error(w: &mut W) {
    assert!(w.current_state().signing_error.is_none());
}

#[then("the publication is terminal")]
fn publication_is_terminal(w: &mut W) {
    assert!(w.current_state().record.is_terminal());
}

#[then("the publication is not terminal")]
fn publication_is_not_terminal(w: &mut W) {
    assert!(!w.current_state().record.is_terminal());
}

#[then("the publication is stopped and terminal")]
fn publication_stopped_and_terminal(w: &mut W) {
    let state = w.current_state();
    assert!(state.record.stopped);
    assert!(state.record.is_terminal());
}

#[then("the publication remains inspectable by id")]
fn publication_inspectable(w: &mut W) {
    assert!(w.pubs().publication(w.current_id()).is_some());
}

#[then(expr = "the counting router was opened {int} times")]
fn counting_router_opens(w: &mut W, expected: usize) {
    assert_eq!(w.counting_router_opens.load(Ordering::SeqCst), expected);
}

#[then(expr = "the publication has routing_finished {word}")]
fn routing_finished_now(w: &mut W, flag: String) {
    let expected: bool = flag.parse().expect("true or false");
    assert_eq!(w.current_state().record.routing_finished, expected);
}

#[then(expr = "the publication eventually has routing_finished {word}")]
async fn eventually_routing_finished(w: &mut W, flag: String) {
    let expected: bool = flag.parse().expect("true or false");
    let id = w.current_id();
    let pubs = w.pubs().clone();
    wait_until("routing_finished", || {
        pubs.publication(id)
            .is_some_and(|live| live.snapshot().record.routing_finished == expected)
    })
    .await;
}

#[then("the publication targets are")]
fn publication_targets_are(w: &mut W, step: &Step) {
    assert_eq!(w.current_state().record.targets, table_relays(step));
}

#[then("the publication's live view watches for changes")]
fn live_view_watches(w: &mut W) {
    let mut live = w
        .pubs()
        .publication(w.current_id())
        .expect("retained publication");
    let (tx, rx) = oneshot::channel();
    tokio::spawn(async move {
        if live.changed().await.is_ok() {
            let _ = tx.send(());
        }
    });
    w.live_wake = Some(rx);
}

#[then("the live view wakes with an update")]
async fn live_view_wakes(w: &mut W) {
    let rx = w.live_wake.take().expect("watch live view first");
    tokio::time::timeout(Duration::from_secs(2), rx)
        .await
        .expect("live view did not wake")
        .expect("watcher sender dropped");
}

#[then(expr = "the publication's live state shows relay {string} as {string}")]
fn live_state_relay_status(w: &mut W, relay: String, expected: String) {
    let url = parse_relay(&relay);
    let state = w.current_state();
    let delivery = state
        .record
        .deliveries()
        .into_iter()
        .find(|d| d.relay == url)
        .unwrap_or_else(|| panic!("relay {url} not found in deliveries"));
    assert_eq!(delivery.status(), expected);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
