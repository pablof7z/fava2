use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava::{
    AcceptUserRelays, AuthenticationChallenge, AuthenticationDecision,
    AuthenticationDecisionFuture, AuthenticationPolicy, By, Decrypted, Encrypted, EncryptionError,
    Fava, Filter, LiveQuery, PreparedAuthPolicy, PreparedRouter, RelayAuthState, RelayRequest,
    Seen, SignError, Signer, Subscription, ValueSubscription,
};
use fava_encryption_store::EncryptionStore;
use fava_event_builder::{BuildError, EventBuilder};
use fava_event_model::{EventChange, EventWithRelays};
use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_live::Live;
use fava_primitives::{
    Event, EventId, KIND_AUTH, KIND_METADATA, KIND_RELAY_LIST, KIND_TEXT_NOTE, PublicKey, RelayUrl,
    Signature, Tag, Timestamp, public_keys,
};
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, PublishError, RelayAnswer, StoreFailure,
};
use fava_relay::{ClientMessage, RelayMessage};
use fava_relay_pools::FavaRelayPools;
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use fava_signer::{Encryption, SignerFuture};
use fava_test_support::TestAccount;
use fava_transport_mock::{MockSession, MockTransport};
use tokio::sync::oneshot;

const WAIT_TIMEOUT: Duration = Duration::from_secs(3);

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn relay_url(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).expect("valid relay URL")
}

fn split_csv(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    text.split(',').map(|item| item.trim().to_owned()).collect()
}

fn key_name(key: &PublicKey) -> String {
    for name in ["alice", "bob", "carol", "dave"] {
        if account(name).public_key() == *key {
            return name.to_owned();
        }
    }
    key.to_hex()
}

#[derive(Clone, Default)]
struct MemoryPublicationStore(Arc<Mutex<Vec<PublicationRecord>>>);

impl MemoryPublicationStore {
    fn insert(&self, record: PublicationRecord) {
        let mut records = self.0.lock().unwrap();
        records.retain(|existing| existing.id != record.id);
        records.push(record);
    }
}

impl PublicationStore for MemoryPublicationStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        self.insert(publication.clone());
        Ok(())
    }
}

type KeptPlaintexts = Arc<Mutex<HashMap<(PublicKey, PublicKey, String), String>>>;

#[derive(Clone, Default)]
struct MemoryEncryptionStore(KeptPlaintexts);

impl EncryptionStore for MemoryEncryptionStore {
    fn plaintext(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap()
            .get(&(reader, peer, ciphertext.to_owned()))
            .cloned()
    }

    fn record(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str, plaintext: &str) {
        self.0
            .lock()
            .unwrap()
            .insert((reader, peer, ciphertext.to_owned()), plaintext.to_owned());
    }
}

struct CountingEncryption {
    inner: Arc<dyn Signer>,
    nip44: bool,
    decrypt_calls: Arc<AtomicUsize>,
}

impl Encryption for CountingEncryption {
    fn encrypt(&self, peer: PublicKey, plaintext: &str) -> SignerFuture<String> {
        let enc = if self.nip44 {
            self.inner.nip44()
        } else {
            self.inner.nip04()
        }
        .expect("test signer supports encryption");
        enc.encrypt(peer, plaintext)
    }

    fn decrypt(&self, peer: PublicKey, ciphertext: &str) -> SignerFuture<String> {
        self.decrypt_calls.fetch_add(1, Ordering::SeqCst);
        let enc = if self.nip44 {
            self.inner.nip44()
        } else {
            self.inner.nip04()
        }
        .expect("test signer supports encryption");
        enc.decrypt(peer, ciphertext)
    }
}

struct CountingSigner {
    inner: Arc<dyn Signer>,
    nip04: CountingEncryption,
    nip44: CountingEncryption,
}

impl CountingSigner {
    fn wrap(inner: Arc<dyn Signer>, decrypt_calls: Arc<AtomicUsize>) -> Arc<dyn Signer> {
        let nip04 = CountingEncryption {
            inner: Arc::clone(&inner),
            nip44: false,
            decrypt_calls: Arc::clone(&decrypt_calls),
        };
        let nip44 = CountingEncryption {
            inner: Arc::clone(&inner),
            nip44: true,
            decrypt_calls,
        };
        Arc::new(Self {
            inner,
            nip04,
            nip44,
        })
    }
}

impl Signer for CountingSigner {
    fn public_key(&self) -> PublicKey {
        self.inner.public_key()
    }

    fn signature(&self, event: &Event) -> SignerFuture<Signature> {
        self.inner.signature(event)
    }

    fn nip04(&self) -> Option<&dyn Encryption> {
        Some(&self.nip04)
    }

    fn nip44(&self) -> Option<&dyn Encryption> {
        Some(&self.nip44)
    }
}

#[derive(Clone)]
struct FirstRouter(RelayUrl);

#[derive(Clone)]
struct SecondRouter;

struct StaticWork(Option<RelayUrl>);

impl RouterWork for StaticWork {
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        let destinations = self
            .0
            .iter()
            .cloned()
            .map(|relay| Destination {
                relay,
                filters: Vec::new(),
                covers: BTreeSet::new(),
            })
            .collect();
        RouterObservation {
            destinations,
            finished: true,
        }
    }
}

impl Router for FirstRouter {
    fn open(&self, _request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(StaticWork(Some(self.0.clone())))
    }
}

impl Router for SecondRouter {
    fn open(&self, _request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(StaticWork(None))
    }
}

async fn wait_until(mut check: impl FnMut() -> bool, description: &str) {
    tokio::time::timeout(WAIT_TIMEOUT, async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for: {description}"));
}

#[derive(Default, World)]
struct W {
    fava: Option<Fava>,
    cache: Option<Arc<EventStore<MemoryStoreBackend>>>,
    pub_store: MemoryPublicationStore,
    transport: Option<MockTransport>,
    prepared_routers: Vec<PreparedRouter>,
    router_build_order: Arc<Mutex<Vec<String>>>,
    router_saw_restored_in_ctx: Arc<Mutex<Option<bool>>>,
    current_pubkey_watch: Option<Live<Option<PublicKey>>>,
    current_pubkey_changed_after_repeat: bool,
    query_result: Vec<Arc<Event>>,
    mutable_filter: Option<Filter>,
    subscription: Option<Subscription>,
    extra_subscriptions: Vec<Subscription>,
    held_requests: Option<Live<Arc<[RelayRequest]>>>,
    collected_events: Arc<Mutex<BTreeMap<EventId, Arc<Event>>>>,
    set_results: BTreeMap<String, BTreeSet<PublicKey>>,
    sorted_count_result: Vec<(PublicKey, Seen)>,
    sorted_newest_result: Vec<(PublicKey, Seen)>,
    composed_sub: Option<ValueSubscription<PublicKey>>,
    composed_seen_states: Arc<Mutex<Vec<BTreeSet<PublicKey>>>>,
    composed_observer: Option<tokio::task::JoinHandle<()>>,
    sign_result: Option<Result<Event, SignError>>,
    decrypt_calls: Arc<AtomicUsize>,
    encrypted_event: Option<Event>,
    decrypt_result: Option<Result<Decrypted, EncryptionError>>,
    pending_draft: Option<EventBuilder>,
    publish_result: Option<Result<PublicationId, PublishError>>,
    last_publication_id: Option<PublicationId>,
    restored_events_by_label: HashMap<String, EventId>,
    auth: AuthWorld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ObservedChallenge {
    account: Option<PublicKey>,
}

#[derive(Default)]
struct AuthWorld {
    spy_relays: Arc<Mutex<Vec<RelayUrl>>>,
    closed_messages: Arc<Mutex<Vec<(RelayUrl, String)>>>,
    delivered_notes: HashMap<RelayUrl, EventId>,
    shared_session: Option<MockSession>,
    alice_shared_sub_id: Option<String>,
    alice_shared_events: Arc<Mutex<Vec<EventId>>>,
    bob_pub_id: Option<PublicationId>,
    repub_event_id: Option<EventId>,
    logged_out_observed: Arc<Mutex<Option<ObservedChallenge>>>,
    prompt_seen: Option<oneshot::Receiver<()>>,
    prompt_decision: Option<oneshot::Sender<AuthenticationDecision>>,
    prompt_session: Option<MockSession>,
    prompt_event_id: Option<EventId>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").finish_non_exhaustive()
    }
}

impl W {
    fn init_fresh(&mut self, with_encryption_store: bool) {
        let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1_000).unwrap(),
        )));
        let transport = MockTransport::new();
        let mut builder = Fava::builder(
            self.pub_store.clone(),
            Arc::clone(&cache) as Arc<dyn EventCache>,
            FavaRelayPools::builder(Arc::new(transport.clone())),
        );
        if with_encryption_store {
            builder = builder.encryption_store(MemoryEncryptionStore::default());
        }
        let fava = builder.build().expect("Fava::builder succeeds");
        self.cache = Some(cache);
        self.transport = Some(transport);
        self.fava = Some(fava);
    }

    fn fava(&self) -> &Fava {
        self.fava.as_ref().expect("Fava must be initialized")
    }

    fn transport(&self) -> &MockTransport {
        self.transport
            .as_ref()
            .expect("MockTransport must be initialized")
    }

    fn cache(&self) -> &Arc<EventStore<MemoryStoreBackend>> {
        self.cache.as_ref().expect("EventStore must be initialized")
    }

    fn seed_cached(&self, event: Event, relays: impl IntoIterator<Item = RelayUrl>) {
        let record = EventWithRelays {
            event: Arc::new(event),
            relays: relays.into_iter().collect(),
        };
        self.cache().write(&[EventChange {
            event: Some(record),
            intended_relays: BTreeSet::new(),
            intended_relays_changed: false,
            superseded: false,
            replaces: Vec::new(),
            deletes: Vec::new(),
            mark_deleted: Vec::new(),
        }]);
    }

    fn collected_contents(&self) -> BTreeSet<String> {
        self.collected_events
            .lock()
            .unwrap()
            .values()
            .map(|event| event.content.clone())
            .collect()
    }
}

#[given("a fresh Fava instance")]
fn fresh_fava(w: &mut W) {
    w.init_fresh(false);
}

#[given("a fresh Fava instance with an encryption store")]
fn fresh_fava_with_encryption_store(w: &mut W) {
    w.init_fresh(true);
}

#[given(expr = "a fresh Fava instance with silent relays {string}")]
fn fresh_fava_with_silent_relays(w: &mut W, relays: String) {
    w.init_fresh(false);
    for name in split_csv(&relays) {
        w.transport().relay(&relay_url(&name)).silent(true);
    }
}

fn test_publication_id(n: u8) -> PublicationId {
    let hex = format!("\"{n:032x}\"");
    serde_json::from_str(&hex).expect("valid PublicationId hex")
}

#[given(expr = "a publication store with a pre-signed note {string} by {word}")]
async fn pub_store_presigned(w: &mut W, content: String, author_name: String) {
    let author = account(&author_name);
    let event = author.note(&content, 1_000).await;
    w.restored_events_by_label.insert(content, event.id);
    w.pub_store.insert(PublicationRecord {
        id: test_publication_id(1),
        event: Arc::new(event),
        session: Some(author.public_key()),
        targets: BTreeSet::new(),
        answers: BTreeMap::new(),
        gave_up: BTreeSet::new(),
        routing_finished: false,
        stopped: false,
    });
}

#[given(
    expr = "a publication store with an unsigned note {string} by {word} targeting relay {string}"
)]
fn pub_store_unsigned(w: &mut W, content: String, author_name: String, relay: String) {
    let author = account(&author_name);
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content(&content)
        .created_at(Timestamp::from_secs(1_000))
        .finalize(author.public_key())
        .expect("finalize unsigned draft");
    w.restored_events_by_label.insert(content, event.id);
    w.pub_store.insert(PublicationRecord {
        id: test_publication_id(1),
        event: Arc::new(event),
        session: Some(author.public_key()),
        targets: BTreeSet::from([relay_url(&relay)]),
        answers: BTreeMap::new(),
        gave_up: BTreeSet::new(),
        routing_finished: true,
        stopped: false,
    });
}

#[given(expr = "ordered prepared routers {string} and {string} routing to relay {string}")]
fn ordered_prepared_routers(w: &mut W, first: String, second: String, relay: String) {
    let order_first = Arc::clone(&w.router_build_order);
    let saw_restored = Arc::clone(&w.router_saw_restored_in_ctx);
    let target = relay_url(&relay);
    let r1 = PreparedRouter::new(move |ctx| {
        order_first.lock().unwrap().push(first.clone());
        let restored_present = !ctx
            .events()
            .query(
                &[fava_primitives::FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                None,
            )
            .unwrap()
            .is_empty();
        *saw_restored.lock().unwrap() = Some(restored_present);
        FirstRouter(target.clone())
    });
    let order_second = Arc::clone(&w.router_build_order);
    let r2 = PreparedRouter::new(move |_| {
        order_second.lock().unwrap().push(second.clone());
        SecondRouter
    });
    w.prepared_routers = vec![r1, r2];
}

#[when("Fava is assembled with those routers")]
fn assemble_with_routers(w: &mut W) {
    let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
        std::num::NonZeroUsize::new(1_000).unwrap(),
    )));
    let transport = MockTransport::new();
    let routers = std::mem::take(&mut w.prepared_routers);
    let fava = Fava::builder(
        w.pub_store.clone(),
        Arc::clone(&cache) as Arc<dyn EventCache>,
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers(routers)
    .build()
    .expect("Fava::builder succeeds");
    w.cache = Some(cache);
    w.transport = Some(transport);
    w.fava = Some(fava);
}

#[when("Fava is assembled with no routers")]
fn assemble_without_routers(w: &mut W) {
    w.prepared_routers.clear();
    assemble_with_routers(w);
}

#[then(expr = "the routers were built in order {string}")]
fn check_router_order(w: &mut W, expected: String) {
    assert_eq!(*w.router_build_order.lock().unwrap(), split_csv(&expected));
}

#[then("the first router build closure received RouterContext with the restored note")]
fn check_router_saw_restored_in_ctx(w: &mut W) {
    assert_eq!(*w.router_saw_restored_in_ctx.lock().unwrap(), Some(true));
}

#[then("looking up the first router on the assembled Fava succeeds")]
fn check_router_some_after_build(w: &mut W) {
    assert!(w.fava().router::<FirstRouter>().is_some());
}

#[then(expr = "relay {string} receives and accepts the note {string}")]
async fn check_relay_accepted_note(w: &mut W, relay: String, label: String) {
    let target = relay_url(&relay);
    let expected_id = *w
        .restored_events_by_label
        .get(&label)
        .expect("known restored note label");
    let transport = w.transport().clone();
    wait_until(
        || {
            transport
                .events()
                .iter()
                .any(|(url, event)| url == &target && event.id == expected_id)
        },
        "relay accepts restored note",
    )
    .await;
}

#[then(expr = "relay {string} has not received the note {string}")]
async fn check_relay_not_received(w: &mut W, relay: String, label: String) {
    tokio::time::sleep(Duration::from_millis(80)).await;
    let target = relay_url(&relay);
    let expected_id = *w
        .restored_events_by_label
        .get(&label)
        .expect("known restored note label");
    let received = w
        .transport()
        .events()
        .iter()
        .any(|(url, event)| url == &target && event.id == expected_id);
    assert!(!received, "unsigned note should wait for its signer");
}

#[given(expr = "{word} logs in with a signer")]
#[when(expr = "{word} logs in with a signer")]
fn log_in_signer(w: &mut W, name: String) {
    let signer = CountingSigner::wrap(account(&name).signer(), Arc::clone(&w.decrypt_calls));
    w.fava().log_in(signer);
    w.current_pubkey_watch = Some(w.fava().current_pubkey());
}

#[when(expr = "{word} logs in again with the same signer")]
async fn log_in_same_signer_again(w: &mut W, name: String) {
    let mut watch = w
        .current_pubkey_watch
        .clone()
        .unwrap_or_else(|| w.fava().current_pubkey());
    let signer = CountingSigner::wrap(account(&name).signer(), Arc::clone(&w.decrypt_calls));
    w.fava().log_in(signer);
    w.current_pubkey_changed_after_repeat =
        tokio::time::timeout(Duration::from_millis(60), watch.changed())
            .await
            .is_ok();
}

#[then("current_pubkey did not emit an extra change")]
fn check_no_extra_pubkey_change(w: &mut W) {
    assert!(
        !w.current_pubkey_changed_after_repeat,
        "repeating log_in with the same key must not wake current_pubkey"
    );
}

#[when(expr = "{word} logs in read-only")]
fn log_in_readonly(w: &mut W, name: String) {
    w.fava().log_in(account(&name).public_key());
}

#[when("the session logs out")]
fn log_out_session(w: &mut W) {
    w.fava().log_out();
}

#[then(expr = "current_pubkey is {word} and can_sign is true")]
fn check_logged_in_signer_state(w: &mut W, name: String) {
    assert_eq!(
        *w.fava().current_pubkey().snapshot(),
        Some(account(&name).public_key())
    );
    assert!(*w.fava().can_sign().snapshot());
}

#[then(expr = "current_pubkey is {word} and can_sign is false")]
fn check_logged_in_readonly_or_none_state(w: &mut W, name: String) {
    let expected = (name != "none").then(|| account(&name).public_key());
    assert_eq!(*w.fava().current_pubkey().snapshot(), expected);
    assert!(!*w.fava().can_sign().snapshot());
}

#[given(expr = "cached kind {int} note {string} by {word} seen on relay {string}")]
async fn seed_cached_note(
    w: &mut W,
    kind: u16,
    content: String,
    author_name: String,
    relay: String,
) {
    let author = account(&author_name);
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(&content)
        .created_at(Timestamp::from_secs(1_000));
    let event = author.signer().sign(draft).await.expect("sign note");
    w.seed_cached(event, [relay_url(&relay)]);
}

#[given(expr = "cached kind {int} list by {word} tagging pubkeys {string}")]
async fn seed_cached_list(w: &mut W, kind: u16, author_name: String, pubkeys: String) {
    let author = account(&author_name);
    let mut draft = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(1_000));
    for key in split_csv(&pubkeys) {
        draft = draft.tag_pubkey(account(&key).public_key());
    }
    let event = author.signer().sign(draft).await.expect("sign list");
    w.seed_cached(event, [relay_url("r1")]);
}

#[given(expr = "cached kind {int} event by {word} at timestamp {int} tagging pubkeys {string}")]
async fn seed_cached_event_at_ts(
    w: &mut W,
    kind: u16,
    author_name: String,
    seconds: u64,
    pubkeys: String,
) {
    let author = account(&author_name);
    let mut draft = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(seconds));
    for key in split_csv(&pubkeys) {
        draft = draft.tag_pubkey(account(&key).public_key());
    }
    let event = author.signer().sign(draft).await.expect("sign event");
    w.seed_cached(event, [relay_url("r1")]);
}

#[when(expr = "a one-shot query runs for kind {int}")]
fn run_one_shot_query(w: &mut W, kind: u16) {
    w.query_result = w.fava().query(Filter::new().kinds(kind)).get().unwrap();
}

#[when(expr = "a one-shot query runs for kind {int} restricted to relay {string}")]
fn run_one_shot_query_restricted(w: &mut W, kind: u16, relay: String) {
    w.query_result = w
        .fava()
        .query(Filter::new().kinds(kind))
        .only_on_relays([relay_url(&relay)])
        .get()
        .unwrap();
}

#[when(
    expr = "a one-shot query runs for kind {int} authored by {word}'s kind {int} list with use_relays enabled"
)]
fn run_one_shot_nested_query(w: &mut W, outer_kind: u16, author_name: String, inner_kind: u16) {
    let inner = w
        .fava()
        .subscribe(
            Filter::new()
                .kinds(inner_kind)
                .authors(account(&author_name).public_key()),
        )
        .use_relays(true)
        .only_on_relays([relay_url("r1")])
        .flat_map(public_keys);
    w.query_result = w
        .fava()
        .query(Filter::new().kinds(outer_kind).authors(inner))
        .get()
        .unwrap();
}

#[then(expr = "the query result contains notes {string}")]
fn check_query_result_notes(w: &mut W, expected: String) {
    let actual: BTreeSet<String> = w.query_result.iter().map(|e| e.content.clone()).collect();
    let expected: BTreeSet<String> = split_csv(&expected).into_iter().collect();
    assert_eq!(actual, expected);
}

#[then(expr = "relays {string} received zero REQs")]
async fn check_zero_reqs(w: &mut W, relays: String) {
    tokio::time::sleep(Duration::from_millis(60)).await;
    let targets: BTreeSet<RelayUrl> = split_csv(&relays)
        .into_iter()
        .map(|r| relay_url(&r))
        .collect();
    let matching: Vec<_> = w
        .transport()
        .reqs()
        .into_iter()
        .filter(|(url, _, _)| targets.contains(url))
        .collect();
    assert!(
        matching.is_empty(),
        "expected zero REQs on {relays}, saw {matching:?}"
    );
}

#[when(expr = "a local subscription starts on a mutable Filter for kind {int}")]
fn start_local_mutable_sub(w: &mut W, kind: u16) {
    let filter = Filter::new().kinds(kind);
    let collected = Arc::clone(&w.collected_events);
    let sub = w
        .fava()
        .subscribe(&filter)
        .use_relays(false)
        .on_change(move |change| {
            let mut held = collected.lock().unwrap();
            for id in change.removed {
                held.remove(&id);
            }
            for event in change.added_or_updated {
                held.insert(event.id, event);
            }
        })
        .start();
    w.mutable_filter = Some(filter);
    w.subscription = Some(sub);
}

#[when(expr = "the mutable Filter kinds are changed to {string}")]
fn mutate_filter_kinds(w: &mut W, kinds: String) {
    let kinds: Vec<u16> = split_csv(&kinds)
        .into_iter()
        .map(|k| k.parse::<u16>().expect("u16 kind"))
        .collect();
    w.mutable_filter
        .as_ref()
        .expect("mutable filter exists")
        .kinds(kinds);
}

#[when(
    expr = "a local subscription starts for kind {int} authored by current_pubkey's kind {int} list"
)]
fn start_reactive_nested_sub(w: &mut W, outer_kind: u16, inner_kind: u16) {
    let inner = w
        .fava()
        .subscribe(
            Filter::new()
                .kinds(inner_kind)
                .authors(w.fava().current_pubkey()),
        )
        .flat_map(public_keys);
    let collected = Arc::clone(&w.collected_events);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(outer_kind).authors(inner))
        .use_relays(false)
        .on_change(move |change| {
            let mut held = collected.lock().unwrap();
            for id in change.removed {
                held.remove(&id);
            }
            for event in change.added_or_updated {
                held.insert(event.id, event);
            }
        })
        .start();
    w.subscription = Some(sub);
}

#[then(expr = "the subscription holds notes {string}")]
async fn check_subscription_notes(w: &mut W, expected: String) {
    let expected_set: BTreeSet<String> = split_csv(&expected).into_iter().collect();
    let collected = Arc::clone(&w.collected_events);
    wait_until(
        || {
            let actual: BTreeSet<String> = collected
                .lock()
                .unwrap()
                .values()
                .map(|event| event.content.clone())
                .collect();
            actual == expected_set
        },
        &format!("subscription holds {expected_set:?}"),
    )
    .await;
    assert_eq!(w.collected_contents(), expected_set);
}

#[when(
    expr = "an outer subscription on only relay {string} uses an unpinned nested kind {int} LiveQuery"
)]
fn start_outer_with_unpinned_nested(w: &mut W, relay: String, inner_kind: u16) {
    let inner = w
        .fava()
        .subscribe(Filter::new().kinds(inner_kind))
        .flat_map(public_keys);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(inner))
        .only_on_relays([relay_url(&relay)])
        .start();
    w.extra_subscriptions.push(sub);
}

#[when(
    expr = "an outer subscription on only relay {string} uses a nested kind {int} LiveQuery pinned to relay {string}"
)]
fn start_outer_with_pinned_nested(
    w: &mut W,
    outer_relay: String,
    inner_kind: u16,
    inner_relay: String,
) {
    let inner = w
        .fava()
        .subscribe(Filter::new().kinds(inner_kind))
        .only_on_relays([relay_url(&inner_relay)])
        .flat_map(public_keys);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(inner))
        .only_on_relays([relay_url(&outer_relay)])
        .start();
    w.extra_subscriptions.push(sub);
}

#[then(expr = "relay {string} has a kind {int} REQ and relay {string} has zero kind {int} REQs")]
async fn check_inherited_nested_req(w: &mut W, r1: String, k1: u16, r2: String, k2: u16) {
    let url1 = relay_url(&r1);
    let url2 = relay_url(&r2);
    let transport = w.transport().clone();
    wait_until(
        || {
            transport.reqs().iter().any(|(url, _, filters)| {
                url == &url1
                    && filters
                        .iter()
                        .any(|f| f.kinds.as_ref().is_some_and(|ks| ks.contains(&k1)))
            })
        },
        "nested query opens REQ on inherited relay",
    )
    .await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    let r2_has_req = transport.reqs().iter().any(|(url, _, filters)| {
        url == &url2
            && filters
                .iter()
                .any(|f| f.kinds.as_ref().is_some_and(|ks| ks.contains(&k2)))
    });
    assert!(!r2_has_req, "expected zero kind {k2} REQs on {r2}");
}

#[then(expr = "relay {string} has a kind {int} REQ")]
async fn check_relay_has_kind_req(w: &mut W, relay: String, kind: u16) {
    let target = relay_url(&relay);
    let transport = w.transport().clone();
    wait_until(
        || {
            transport.reqs().iter().any(|(url, _, filters)| {
                url == &target
                    && filters
                        .iter()
                        .any(|f| f.kinds.as_ref().is_some_and(|ks| ks.contains(&kind)))
            })
        },
        &format!("relay {relay} receives kind {kind} REQ"),
    )
    .await;
}

#[when(expr = "LiveQuery set operations run over {word}'s lists")]
fn run_live_query_set_ops(w: &mut W, author_name: String) {
    let author = account(&author_name).public_key();
    let list = |kind: u16| -> LiveQuery<PublicKey> {
        w.fava()
            .subscribe(Filter::new().kinds(kind).authors(author))
            .use_relays(false)
            .flat_map(public_keys)
    };
    let without_sub = list(10_000).without(list(10_001)).start();
    let intersect_sub = list(10_000).intersect(list(10_001)).start();
    let union_sub = list(10_000).union(list(10_002)).start();
    let intersect_by_sub = list(10_000)
        .intersect_by([account("carol").public_key()], |pk| *pk)
        .start();

    w.set_results.insert(
        "without".to_owned(),
        (*without_sub.live().snapshot()).clone(),
    );
    w.set_results.insert(
        "intersect".to_owned(),
        (*intersect_sub.live().snapshot()).clone(),
    );
    w.set_results
        .insert("union".to_owned(), (*union_sub.live().snapshot()).clone());
    w.set_results.insert(
        "intersect_by".to_owned(),
        (*intersect_by_sub.live().snapshot()).clone(),
    );
}

#[then(expr = "the {string} result is {string}")]
fn check_set_op_result(w: &mut W, op: String, expected: String) {
    let actual: BTreeSet<String> = w
        .set_results
        .get(&op)
        .expect("set op recorded")
        .iter()
        .map(key_name)
        .collect();
    let expected: BTreeSet<String> = split_csv(&expected).into_iter().collect();
    assert_eq!(actual, expected);
}

#[then(expr = "the {string} result for {string} is {string}")]
fn check_intersect_by_result(w: &mut W, op: String, _filter: String, expected: String) {
    check_set_op_result(w, op, expected);
}

#[when(expr = "sorted queries over kind {int} public_keys start by count and by newest")]
fn run_sorted_queries(w: &mut W, kind: u16) {
    let query = w
        .fava()
        .subscribe(Filter::new().kinds(kind))
        .use_relays(false)
        .flat_map(public_keys);
    let by_count = query.clone().sorted(By::Count).start();
    let by_newest = query.sorted(By::Newest).start();
    w.sorted_count_result = (*by_count.live().snapshot()).clone();
    w.sorted_newest_result = (*by_newest.live().snapshot()).clone();
}

fn format_sorted(entries: &[(PublicKey, Seen)]) -> String {
    entries
        .iter()
        .map(|(pk, seen)| format!("{}:{}:{}", key_name(pk), seen.events, seen.newest.as_secs()))
        .collect::<Vec<_>>()
        .join(",")
}

#[then(expr = "the count-sorted result is {string}")]
fn check_count_sorted(w: &mut W, expected: String) {
    assert_eq!(format_sorted(&w.sorted_count_result), expected);
}

#[then(expr = "the newest-sorted result is {string}")]
fn check_newest_sorted(w: &mut W, expected: String) {
    assert_eq!(format_sorted(&w.sorted_newest_result), expected);
}

#[when(expr = "a composed query for current_pubkey's kind {int} without kind {int} starts")]
fn start_composed_meeting_point(w: &mut W, left_kind: u16, right_kind: u16) {
    let me = w.fava().current_pubkey();
    let left = w
        .fava()
        .subscribe(Filter::new().kinds(left_kind).authors(me.clone()))
        .use_relays(false)
        .flat_map(public_keys);
    let right = w
        .fava()
        .subscribe(Filter::new().kinds(right_kind).authors(me))
        .use_relays(false)
        .flat_map(public_keys);
    let sub = left.without(right).start();
    let seen = Arc::clone(&w.composed_seen_states);
    let mut live = sub.live();
    seen.lock().unwrap().push((*live.snapshot()).clone());
    let handle = tokio::spawn(async move {
        while live.changed().await.is_ok() {
            seen.lock().unwrap().push((*live.snapshot()).clone());
        }
    });
    w.composed_sub = Some(sub);
    w.composed_observer = Some(handle);
}

#[then(expr = "the composed query holds {string}")]
async fn check_composed_holds(w: &mut W, expected: String) {
    let expected_keys: BTreeSet<PublicKey> = split_csv(&expected)
        .into_iter()
        .map(|name| account(&name).public_key())
        .collect();
    let live = w
        .composed_sub
        .as_ref()
        .expect("composed query started")
        .live();
    wait_until(
        || *live.snapshot() == expected_keys,
        &format!("composed query holds {expected}"),
    )
    .await;
}

#[then(expr = "every observed composed query state was either {string} or {string}")]
async fn check_composed_only_consistent(w: &mut W, first: String, second: String) {
    tokio::time::sleep(Duration::from_millis(40)).await;
    if let Some(handle) = w.composed_observer.take() {
        handle.abort();
    }
    let set_a: BTreeSet<PublicKey> = split_csv(&first)
        .into_iter()
        .map(|n| account(&n).public_key())
        .collect();
    let set_b: BTreeSet<PublicKey> = split_csv(&second)
        .into_iter()
        .map(|n| account(&n).public_key())
        .collect();
    let states = w.composed_seen_states.lock().unwrap();
    assert!(!states.is_empty());
    for state in states.iter() {
        assert!(
            state == &set_a || state == &set_b,
            "unexpected intermediate cross-account set: {:?}",
            state.iter().map(key_name).collect::<Vec<_>>()
        );
    }
}

#[when("signing a note draft is attempted")]
async fn attempt_sign_draft(w: &mut W) {
    let draft = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("hello");
    w.sign_result = Some(w.fava().sign(draft).await);
}

#[then("signing fails with NoSigner")]
fn check_sign_no_signer(w: &mut W) {
    assert!(matches!(w.sign_result, Some(Err(SignError::NoSigner))));
}

#[then(expr = "signing succeeds with author {word}")]
fn check_sign_ok(w: &mut W, author_name: String) {
    let event = w
        .sign_result
        .as_ref()
        .expect("sign was attempted")
        .as_ref()
        .expect("sign should succeed");
    assert_eq!(event.pubkey, account(&author_name).public_key());
}

#[given(expr = "an encrypted kind 4 message {string} from {word} to {word}")]
async fn create_encrypted_message(w: &mut W, text: String, from: String, to: String) {
    let sender = account(&from);
    let recipient = account(&to).public_key();
    w.fava().log_in(sender.signer());
    let draft = EventBuilder::new()
        .kind(4)
        .tag_pubkey(recipient)
        .set_content(Encrypted::to(recipient, text));
    let encrypted = draft
        .encrypt(w.fava())
        .await
        .expect("encrypt message via Fava");
    let signed = w.fava().sign(encrypted).await.expect("sign encrypted");
    w.fava().log_out();
    w.encrypted_event = Some(signed);
}

#[when(expr = "{word} decrypts an empty-content event while logged out")]
async fn decrypt_empty_logged_out(w: &mut W, author_name: String) {
    w.fava().log_out();
    let empty = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("")
        .finalize(account(&author_name).public_key())
        .unwrap();
    w.decrypt_result = Some(w.fava().decrypt(&empty).await);
}

#[when(expr = "{word} decrypts the encrypted message")]
#[when(expr = "{word} attempts to decrypt the encrypted message")]
async fn decrypt_stored_message(w: &mut W, _who: String) {
    let event = w
        .encrypted_event
        .as_ref()
        .expect("encrypted message exists");
    w.decrypt_result = Some(w.fava().decrypt(event).await);
}

#[then(expr = "decryption succeeds with plaintext {string}")]
fn check_decrypt_plaintext(w: &mut W, expected: String) {
    let decrypted = w
        .decrypt_result
        .as_ref()
        .expect("decrypt ran")
        .as_ref()
        .expect("decrypt succeeded");
    assert_eq!(decrypted.plaintext, expected);
}

#[then(expr = "decryption succeeds with plaintext {string} and leaves the event untouched")]
fn check_decrypt_plaintext_untouched(w: &mut W, expected: String) {
    let decrypted = w
        .decrypt_result
        .as_ref()
        .expect("decrypt ran")
        .as_ref()
        .expect("decrypt succeeded");
    assert_eq!(decrypted.plaintext, expected);
    assert_eq!(
        &decrypted.event,
        w.encrypted_event
            .as_ref()
            .expect("encrypted message exists")
    );
}

#[then(expr = "the signer decrypted {int} time")]
fn check_signer_decrypt_count(w: &mut W, expected: usize) {
    assert_eq!(w.decrypt_calls.load(Ordering::SeqCst), expected);
}

#[then("decryption fails with NoSigner")]
fn check_decrypt_no_signer(w: &mut W) {
    assert!(matches!(
        w.decrypt_result,
        Some(Err(EncryptionError::NoSigner))
    ));
}

#[when(
    expr = "{word} publishes an unencrypted draft with pending encrypted content to relay {string}"
)]
fn publish_unencrypted_draft(w: &mut W, _author: String, relay: String) {
    let draft = EventBuilder::new()
        .kind(30_078)
        .set_content(Encrypted::to_self("private-payload"));
    w.pending_draft = Some(draft.clone());
    w.publish_result = Some(
        w.fava()
            .publish(draft)
            .only_on_relays([relay_url(&relay)])
            .start(),
    );
}

#[then("publishing fails with unencrypted build error")]
fn check_publish_unencrypted_error(w: &mut W) {
    assert!(matches!(
        w.publish_result,
        Some(Err(PublishError::Build(BuildError::Unencrypted)))
    ));
}

#[when(expr = "{word} encrypts that draft with Fava and publishes it to relay {string}")]
async fn encrypt_and_publish_draft(w: &mut W, _author: String, relay: String) {
    let draft = w.pending_draft.take().expect("pending draft exists");
    let encrypted = draft.encrypt(w.fava()).await.expect("encrypt via Fava");
    let result = w
        .fava()
        .publish(encrypted)
        .only_on_relays([relay_url(&relay)])
        .start();
    if let Ok(id) = result {
        w.last_publication_id = Some(id);
    }
    w.publish_result = Some(result);
}

#[then(expr = "publishing succeeds and relay {string} accepts the event")]
async fn check_publish_accepted_on_relay(w: &mut W, relay: String) {
    let id = *w
        .publish_result
        .as_ref()
        .expect("publish ran")
        .as_ref()
        .expect("publish succeeded");
    let target = relay_url(&relay);
    let state = w.fava().publication(id).expect("publication handle exists");
    wait_until(
        || {
            state
                .snapshot()
                .record
                .answers
                .get(&target)
                .is_some_and(|answer| matches!(answer, RelayAnswer::Accepted { .. }))
        },
        "relay accepts published event",
    )
    .await;
}

#[then(expr = "Fava's publication state reports relay {string} accepted")]
fn check_publication_state_accepted(w: &mut W, relay: String) {
    let id = w.last_publication_id.expect("publication id exists");
    let state = w.fava().publication(id).expect("publication handle exists");
    assert!(matches!(
        state.snapshot().record.answers.get(&relay_url(&relay)),
        Some(RelayAnswer::Accepted { .. })
    ));
}

#[when(
    expr = "a relay subscription starts for kind {int} on relay {string} while holding requests"
)]
fn start_relay_sub_holding_requests(w: &mut W, kind: u16, relay: String) {
    let collected = Arc::clone(&w.collected_events);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(kind))
        .only_on_relays([relay_url(&relay)])
        .on_change(move |change| {
            let mut held = collected.lock().unwrap();
            for id in change.removed {
                held.remove(&id);
            }
            for event in change.added_or_updated {
                held.insert(event.id, event);
            }
        })
        .start();
    w.held_requests = Some(sub.requests());
    w.subscription = Some(sub);
}

#[then(expr = "relay {string} has an active REQ and subscriptions_open is {int}")]
async fn check_active_req_and_open_count(w: &mut W, relay: String, open: usize) {
    let target = relay_url(&relay);
    let transport = w.transport().clone();
    wait_until(
        || transport.reqs().iter().any(|(url, _, _)| url == &target),
        "relay receives active REQ",
    )
    .await;
    assert_eq!(w.fava().subscriptions_open(), open);
}

#[when("the subscription is closed")]
fn close_subscription(w: &mut W) {
    w.subscription
        .as_ref()
        .expect("subscription exists")
        .close();
}

#[when("the subscription is stopped")]
fn stop_subscription(w: &mut W) {
    w.subscription.as_ref().expect("subscription exists").stop();
}

#[when("the subscription is closed and stopped again")]
fn close_and_stop_again(w: &mut W) {
    let sub = w.subscription.as_ref().expect("subscription exists");
    sub.close();
    sub.stop();
}

#[when("the subscription and its requests handle are dropped")]
fn drop_subscription_and_requests(w: &mut W) {
    w.held_requests = None;
    w.subscription = None;
}

#[then(expr = "relay {string} receives a wire CLOSE")]
async fn check_wire_close(w: &mut W, relay: String) {
    let target = relay_url(&relay);
    let transport = w.transport().clone();
    wait_until(
        || {
            let req_ids: Vec<String> = transport
                .reqs()
                .into_iter()
                .filter(|(url, _, _)| url == &target)
                .map(|(_, id, _)| id)
                .collect();
            !req_ids.is_empty() && req_ids.iter().all(|id| transport.closed(id))
        },
        "relay receives wire CLOSE",
    )
    .await;
}

#[then("the held requests handle is empty and closed")]
async fn check_held_requests_empty_and_closed(w: &mut W) {
    let requests = w
        .held_requests
        .as_ref()
        .expect("requests handle held")
        .clone();
    wait_until(
        || requests.snapshot().is_empty() && requests.is_closed(),
        "held requests becomes empty and closed",
    )
    .await;
}

#[then(expr = "subscriptions_open is {int}")]
async fn check_subscriptions_open(w: &mut W, expected: usize) {
    let fava = w.fava().clone();
    wait_until(
        || fava.subscriptions_open() == expected,
        &format!("subscriptions_open becomes {expected}"),
    )
    .await;
    assert_eq!(w.fava().subscriptions_open(), expected);
}

#[when(expr = "{word} publishes a kind {int} note {string} to relay {string}")]
async fn publish_note_to_relay(
    w: &mut W,
    _author: String,
    kind: u16,
    content: String,
    relay: String,
) {
    let id = w
        .fava()
        .publish(EventBuilder::new().kind(kind).set_content(&content))
        .only_on_relays([relay_url(&relay)])
        .start()
        .expect("publish note");
    let state = w.fava().publication(id).expect("publication state");
    let target = relay_url(&relay);
    wait_until(
        || state.snapshot().record.answers.contains_key(&target),
        "published note accepted by relay",
    )
    .await;
    tokio::time::sleep(Duration::from_millis(40)).await;
}

struct FnAuthPolicy<F>(F);

impl<F, Fut> AuthenticationPolicy for FnAuthPolicy<F>
where
    F: Fn(AuthenticationChallenge) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Option<AuthenticationDecision>> + Send + 'static,
{
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        Box::pin((self.0)(challenge))
    }
}

fn init_with_auth_policies(
    w: &mut W,
    policies: Vec<PreparedAuthPolicy>,
    stepped_relays: &[String],
) {
    let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
        std::num::NonZeroUsize::new(1_000).unwrap(),
    )));
    let transport = w.transport.clone().unwrap_or_default();
    for relay in stepped_relays {
        transport.relay(&relay_url(relay)).stepped(true);
    }
    let mut builder = Fava::builder(
        w.pub_store.clone(),
        Arc::clone(&cache) as Arc<dyn EventCache>,
        FavaRelayPools::builder(Arc::new(transport.clone())),
    );
    if !policies.is_empty() {
        builder = builder.auth_policies(policies);
    }
    let fava = builder.build().expect("Fava::builder succeeds");
    w.cache = Some(cache);
    w.transport = Some(transport);
    w.fava = Some(fava);
}

#[given("Fava is assembled with AcceptUserRelays and a declining spy fallback policy")]
fn assemble_accept_user_relays_with_spy(w: &mut W) {
    let spy = Arc::clone(&w.auth.spy_relays);
    let fallback = FnAuthPolicy(move |challenge: AuthenticationChallenge| {
        let spy = Arc::clone(&spy);
        async move {
            spy.lock().unwrap().push(challenge.relay);
            Some(AuthenticationDecision::Decline)
        }
    });
    init_with_auth_policies(w, vec![AcceptUserRelays::prepare(), fallback.into()], &[]);
}

#[given(expr = "cached kind 10002 relay list for {word} lists {string}")]
async fn seed_nip65_relay_list(w: &mut W, user_name: String, entries: String) {
    let user = account(&user_name);
    let mut builder = EventBuilder::new()
        .kind(KIND_RELAY_LIST)
        .created_at(Timestamp::from_secs(10));
    for entry in split_csv(&entries) {
        let tag = match entry.split_once(':') {
            Some((name, marker)) => Tag::parse(["r", relay_url(name).as_str(), marker]).unwrap(),
            None => Tag::parse(["r", relay_url(&entry).as_str()]).unwrap(),
        };
        builder = builder.tag(tag);
    }
    let event = user
        .sign(builder.finalize(user.public_key()).unwrap())
        .await;
    w.seed_cached(event, []);
}

#[when(expr = "{word} subscribes to private notes on challenging relays {string}")]
async fn subscribe_private_challenging_relays(w: &mut W, user_name: String, relays: String) {
    let user = account(&user_name);
    for name in split_csv(&relays) {
        let url = relay_url(&name);
        let mock = w.transport().relay(&url);
        mock.stepped(true);

        let private_note = user.note(&format!("private-{name}"), 100).await;
        let received = Arc::clone(&w.collected_events);
        let sub = w
            .fava()
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([url.clone()])
            .on_change(move |change| {
                let mut held = received.lock().unwrap();
                for event in change.added_or_updated {
                    held.insert(event.id, event);
                }
            })
            .start();

        let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
            .await
            .expect("connect in time")
            .accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
            .await
            .expect("first REQ in time")
            .finish()
        else {
            panic!("expected initial REQ on {url}");
        };
        session
            .reply(RelayMessage::Auth {
                challenge: format!("challenge-{name}"),
            })
            .await;
        session
            .reply(RelayMessage::Closed {
                subscription_id,
                message: "auth-required: login".into(),
            })
            .await;

        let ClientMessage::Auth(auth_event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
            .await
            .expect("AUTH response in time")
            .finish()
        else {
            panic!("expected AUTH response on {url}");
        };
        assert_eq!(auth_event.kind, KIND_AUTH);
        assert_eq!(auth_event.pubkey, user.public_key());
        assert!(auth_event.verify().is_ok());

        session
            .reply(RelayMessage::Ok {
                event_id: auth_event.id,
                accepted: true,
                message: String::new(),
            })
            .await;

        let ClientMessage::Req {
            subscription_id: retry_id,
            ..
        } = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
            .await
            .expect("rewritten REQ in time")
            .finish()
        else {
            panic!("expected rewritten REQ on {url}");
        };
        session
            .reply(RelayMessage::Event {
                subscription_id: retry_id.clone(),
                event: private_note.clone(),
            })
            .await;
        session
            .reply(RelayMessage::Eose {
                subscription_id: retry_id,
            })
            .await;

        w.auth.delivered_notes.insert(url, private_note.id);
        w.extra_subscriptions.push(sub);
    }
}

#[then(expr = "each of relays {string} authenticated as {word} and delivered its private note")]
async fn check_each_relay_authed_and_delivered(w: &mut W, relays: String, user_name: String) {
    let expected_pk = account(&user_name).public_key();
    for name in split_csv(&relays) {
        let url = relay_url(&name);
        let note_id = *w
            .auth
            .delivered_notes
            .get(&url)
            .expect("expected note id recorded");
        let collected = Arc::clone(&w.collected_events);
        wait_until(
            || collected.lock().unwrap().contains_key(&note_id),
            &format!("private note delivered from {url}"),
        )
        .await;
        let relay = w
            .fava()
            .pool()
            .relays()
            .snapshot()
            .iter()
            .find(|r| r.url() == &url)
            .cloned()
            .expect("pooled relay exists");
        assert_eq!(
            *relay.authentication().snapshot(),
            RelayAuthState::Authenticated(expected_pk)
        );
    }
}

#[then(expr = "the fallback spy policy was invoked for relays {string}")]
fn check_fallback_spy_relays(w: &mut W, expected: String) {
    let expected: Vec<RelayUrl> = split_csv(&expected)
        .into_iter()
        .map(|n| relay_url(&n))
        .collect();
    assert_eq!(*w.auth.spy_relays.lock().unwrap(), expected);
}

#[when(expr = "{word} subscribes to private notes on challenging relay {string}")]
async fn subscribe_private_challenging_single_relay(w: &mut W, _user_name: String, relay: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    mock.stepped(true);

    let closed = Arc::clone(&w.auth.closed_messages);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([url.clone()])
        .on_closed(move |_, relay, message| {
            closed
                .lock()
                .unwrap()
                .push((relay.clone(), message.to_owned()));
        })
        .start();

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("connect in time")
        .accept();
    let ClientMessage::Req {
        subscription_id, ..
    } = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("first REQ in time")
        .finish()
    else {
        panic!("expected REQ on {url}");
    };
    session
        .reply(RelayMessage::Auth {
            challenge: format!("challenge-{relay}"),
        })
        .await;
    session
        .reply(RelayMessage::Closed {
            subscription_id,
            message: "auth-required: login".into(),
        })
        .await;
    w.extra_subscriptions.push(sub);
}

#[then(expr = "relay {string} received zero AUTH frames and closed the subscription")]
async fn check_zero_auth_and_closed(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    let closed = Arc::clone(&w.auth.closed_messages);
    wait_until(
        || closed.lock().unwrap().iter().any(|(r, _)| r == &url),
        &format!("on_closed called for {url}"),
    )
    .await;
    assert!(
        !w.transport().auths().iter().any(|(r, _)| r == &url),
        "expected zero AUTH frames on {url}"
    );
}

#[given(
    expr = "a publication store with a pre-signed note {string} by {word} targeting challenging relay {string}"
)]
async fn pub_store_presigned_targeting_challenging(
    w: &mut W,
    content: String,
    author_name: String,
    relay: String,
) {
    let author = account(&author_name);
    let url = relay_url(&relay);
    let event = author.note(&content, 1_000).await;
    w.restored_events_by_label.insert(content, event.id);
    let id = test_publication_id(3);
    w.last_publication_id = Some(id);
    w.pub_store.insert(PublicationRecord {
        id,
        event: Arc::new(event),
        session: Some(author.public_key()),
        targets: BTreeSet::from([url.clone()]),
        routing_finished: true,
        answers: BTreeMap::new(),
        gave_up: BTreeSet::new(),
        stopped: false,
    });
    let transport = MockTransport::new();
    transport.relay(&url).stepped(true);
    w.transport = Some(transport);
}

#[when(expr = "Fava is assembled with a startup policy granting {word}'s signer")]
fn assemble_with_startup_policy(w: &mut W, user_name: String) {
    let user = account(&user_name);
    let expected_pk = user.public_key();
    let signer = user.signer();
    let policy = FnAuthPolicy(move |challenge: AuthenticationChallenge| {
        let signer = Arc::clone(&signer);
        async move {
            if challenge.account == Some(expected_pk) {
                Some(AuthenticationDecision::Authenticate { signer })
            } else {
                Some(AuthenticationDecision::Decline)
            }
        }
    });
    init_with_auth_policies(w, vec![policy.into()], &[]);
}

#[then(
    expr = "relay {string} challenges and accepts the restored note {string} after AUTH as {word}"
)]
async fn relay_challenges_and_accepts_restored_note(
    w: &mut W,
    relay: String,
    label: String,
    user_name: String,
) {
    let url = relay_url(&relay);
    let expected_pk = account(&user_name).public_key();
    let expected_id = *w.restored_events_by_label.get(&label).expect("note id");
    let mock = w.transport().relay(&url);

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("startup delivery connects in time")
        .accept();
    let ClientMessage::Event(sent_event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("startup EVENT written in time")
        .finish()
    else {
        panic!("expected restored EVENT on {url}");
    };
    assert_eq!(sent_event.id, expected_id);

    session
        .reply(RelayMessage::Auth {
            challenge: "startup-challenge".into(),
        })
        .await;
    session
        .reply(RelayMessage::Ok {
            event_id: sent_event.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;

    let ClientMessage::Auth(auth_event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("startup AUTH written in time")
        .finish()
    else {
        panic!("expected AUTH after auth-required on startup");
    };
    assert_eq!(auth_event.kind, KIND_AUTH);
    assert_eq!(auth_event.pubkey, expected_pk);
    assert!(auth_event.verify().is_ok());

    session
        .reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let ClientMessage::Event(resent) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("resent EVENT written in time")
        .finish()
    else {
        panic!("expected resent EVENT after AUTH OK");
    };
    assert_eq!(resent.id, expected_id);
    session
        .reply(RelayMessage::Ok {
            event_id: resent.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let pub_id = w.last_publication_id.expect("publication id");
    let state = w.fava().publication(pub_id).expect("publication state");
    wait_until(
        || {
            matches!(
                state.snapshot().record.answers.get(&url),
                Some(RelayAnswer::Accepted { .. })
            )
        },
        "restored publication accepted after startup AUTH",
    )
    .await;
}

#[given(
    expr = "Fava is assembled with a multi-account app auth policy for {string} and stepped relay {string}"
)]
fn assemble_multi_account_stepped(w: &mut W, names_csv: String, relay: String) {
    let signers: Arc<HashMap<PublicKey, Arc<dyn fava_signer::Signer>>> = Arc::new(
        names_csv
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| {
                let acct = account(name);
                (
                    acct.public_key(),
                    acct.signer() as Arc<dyn fava_signer::Signer>,
                )
            })
            .collect(),
    );
    let policy = FnAuthPolicy(move |challenge: AuthenticationChallenge| {
        let signers = Arc::clone(&signers);
        async move {
            challenge.account.and_then(|pk| {
                signers
                    .get(&pk)
                    .cloned()
                    .map(|signer| AuthenticationDecision::Authenticate { signer })
            })
        }
    });
    init_with_auth_policies(w, vec![policy.into()], &[relay]);
}

#[given(expr = "Fava is assembled with a session-backed auth policy and stepped relay {string}")]
fn assemble_session_backed_stepped(w: &mut W, relay: String) {
    let policy = PreparedAuthPolicy::new(|ctx| {
        let session = ctx.session();
        FnAuthPolicy(move |challenge: AuthenticationChallenge| {
            let session = session.clone();
            async move {
                let account = challenge.account?;
                match session.snapshot().as_ref() {
                    Some(fava::Session::Signer(signer)) if signer.public_key() == account => {
                        Some(AuthenticationDecision::Authenticate {
                            signer: Arc::clone(signer),
                        })
                    }
                    _ => None,
                }
            }
        })
    });
    init_with_auth_policies(w, vec![policy], &[relay]);
}

#[when(expr = "{word} and {word} share an unauthenticated socket on relay {string}")]
async fn accounts_share_unauthenticated_socket(
    w: &mut W,
    _first: String,
    second: String,
    relay: String,
) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let second_account = account(&second);

    let alice_events = Arc::clone(&w.auth.alice_shared_events);
    let alice_sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([url.clone()])
        .groupable(false)
        .on_change(move |change| {
            let mut ids = alice_events.lock().unwrap();
            for event in change.added_or_updated {
                ids.push(event.id);
            }
        })
        .start();

    let session1 = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("first connect in time")
        .accept();
    let write1 = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("alice REQ in time");
    assert_eq!(write1.session(), session1);
    let ClientMessage::Req {
        subscription_id: alice_sub_id,
        ..
    } = write1.finish()
    else {
        panic!("expected alice REQ");
    };
    session1
        .reply(RelayMessage::Eose {
            subscription_id: alice_sub_id.clone(),
        })
        .await;

    let bob_sub = w
        .fava()
        .subscribe(Filter::new().kinds(30023))
        .with_session(second_account.signer())
        .only_on_relays([url])
        .groupable(false)
        .start();

    let write2 = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("bob REQ in time");
    assert_eq!(
        write2.session(),
        session1,
        "bob should share alice's unauthenticated socket"
    );
    let ClientMessage::Req {
        subscription_id: bob_sub_id,
        ..
    } = write2.finish()
    else {
        panic!("expected bob REQ");
    };
    session1
        .reply(RelayMessage::Eose {
            subscription_id: bob_sub_id,
        })
        .await;

    w.auth.shared_session = Some(session1);
    w.auth.alice_shared_sub_id = Some(alice_sub_id);
    w.extra_subscriptions.push(alice_sub);
    w.extra_subscriptions.push(bob_sub);
}

#[then(expr = "relay {string} has {int} connection and {int} pooled relay")]
fn check_relay_connections_and_pool(w: &mut W, relay: String, connects: usize, pooled: usize) {
    let url = relay_url(&relay);
    assert_eq!(w.transport().relay(&url).connects(), connects);
    assert_eq!(w.transport().relay(&url).sessions().len(), connects);
    let pooled_for_url = w
        .fava()
        .pool()
        .relays()
        .snapshot()
        .iter()
        .filter(|r| r.url() == &url)
        .count();
    assert_eq!(pooled_for_url, pooled);
}

#[when(expr = "{word} publishes a note on relay {string} and authenticates in place")]
async fn publish_and_authenticate_in_place(w: &mut W, user_name: String, relay: String) {
    let user = account(&user_name);
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let session1 = w.auth.shared_session.clone().expect("shared session");

    let pub_id = w
        .fava()
        .publish(EventBuilder::new().kind(30023).set_content("bob-in-place"))
        .with_session(user.signer())
        .only_on_relays([url])
        .start()
        .expect("start bob publish");
    w.auth.bob_pub_id = Some(pub_id);

    let write = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("bob EVENT in time");
    assert_eq!(write.session(), session1);
    let ClientMessage::Event(bob_event) = write.finish() else {
        panic!("expected bob EVENT");
    };

    session1
        .reply(RelayMessage::Auth {
            challenge: "bob-in-place-ch".into(),
        })
        .await;
    session1
        .reply(RelayMessage::Ok {
            event_id: bob_event.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;

    let auth_write = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("bob AUTH in time");
    assert_eq!(auth_write.session(), session1);
    let ClientMessage::Auth(auth_event) = auth_write.finish() else {
        panic!("expected AUTH from bob");
    };
    assert_eq!(auth_event.pubkey, user.public_key());
    assert!(auth_event.verify().is_ok());

    session1
        .reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    // After AUTH OK, the relay rewrites both open REQs and resends Bob's parked EVENT on session1.
    let mut resent_event = false;
    let mut rewritten_reqs = 0usize;
    while !resent_event || rewritten_reqs < 2 {
        let next = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
            .await
            .expect("post-AUTH write in time");
        assert_eq!(next.session(), session1);
        match next.finish() {
            ClientMessage::Event(event) if event.id == bob_event.id => {
                resent_event = true;
                session1
                    .reply(RelayMessage::Ok {
                        event_id: event.id,
                        accepted: true,
                        message: String::new(),
                    })
                    .await;
            }
            ClientMessage::Req {
                subscription_id,
                filters,
            } => {
                rewritten_reqs += 1;
                if filters.iter().any(|f| {
                    f.kinds
                        .as_ref()
                        .is_some_and(|ks| ks.contains(&KIND_TEXT_NOTE))
                }) {
                    w.auth.alice_shared_sub_id = Some(subscription_id.clone());
                }
                session1.reply(RelayMessage::Eose { subscription_id }).await;
            }
            other => panic!("unexpected post-AUTH message: {other:?}"),
        }
    }
}

#[then(
    expr = "{word}'s publication on relay {string} is accepted and {word}'s existing subscription still receives live events"
)]
async fn check_in_place_publish_and_existing_sub(
    w: &mut W,
    _publisher: String,
    relay: String,
    _subscriber: String,
) {
    let url = relay_url(&relay);
    let pub_id = w.auth.bob_pub_id.expect("bob pub id");
    let state = w.fava().publication(pub_id).expect("bob pub state");
    wait_until(
        || {
            matches!(
                state.snapshot().record.answers.get(&url),
                Some(RelayAnswer::Accepted { .. })
            )
        },
        "bob publication accepted",
    )
    .await;

    let session1 = w.auth.shared_session.clone().expect("shared session");
    let sub_id = w
        .auth
        .alice_shared_sub_id
        .clone()
        .expect("alice sub id on session1");
    let live_note = account("carol").note("still-alive-after-auth", 200).await;
    let live_id = live_note.id;
    session1
        .reply(RelayMessage::Event {
            subscription_id: sub_id,
            event: live_note,
        })
        .await;

    let alice_events = Arc::clone(&w.auth.alice_shared_events);
    wait_until(
        || alice_events.lock().unwrap().contains(&live_id),
        "alice's existing subscription receives live event on session1",
    )
    .await;
}

#[when(expr = "{word} opens a new subscription on relay {string}")]
async fn open_second_subscription_on_split_relay(w: &mut W, _user: String, relay: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let session1 = w.auth.shared_session.clone().expect("session1");

    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_METADATA))
        .only_on_relays([url])
        .groupable(false)
        .start();

    let session2 = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("second socket connects in time")
        .accept();
    assert_ne!(session2, session1, "must open a second distinct socket");
    let write = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("second socket REQ in time");
    assert_eq!(write.session(), session2);
    let ClientMessage::Req {
        subscription_id, ..
    } = write.finish()
    else {
        panic!("expected REQ on second socket");
    };
    session2.reply(RelayMessage::Eose { subscription_id }).await;
    w.extra_subscriptions.push(sub);
}

#[then(
    expr = "relay {string} has {int} concurrent connections and the second pooled relay is unauthenticated"
)]
fn check_concurrent_connections_and_second_unauthed(w: &mut W, relay: String, count: usize) {
    let url = relay_url(&relay);
    assert_eq!(w.transport().relay(&url).connects(), count);
    assert_eq!(w.transport().relay(&url).sessions().len(), count);
    let pooled: Vec<_> = w
        .fava()
        .pool()
        .relays()
        .snapshot()
        .iter()
        .filter(|r| r.url() == &url)
        .cloned()
        .collect();
    assert_eq!(pooled.len(), count);
    assert_eq!(
        *pooled[1].authentication().snapshot(),
        RelayAuthState::Unauthenticated
    );
}

#[when(expr = "{word} publishes {word}'s pre-signed note {string} to challenging relay {string}")]
async fn publish_other_authors_presigned_note(
    w: &mut W,
    _actor: String,
    author_name: String,
    content: String,
    relay: String,
) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let presigned = account(&author_name).note(&content, 500).await;
    w.auth.repub_event_id = Some(presigned.id);

    let pub_id = w
        .fava()
        .publish(presigned.clone())
        .only_on_relays([url])
        .start()
        .expect("publish presigned note");
    w.last_publication_id = Some(pub_id);

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("connect in time")
        .accept();
    let ClientMessage::Event(sent) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("first EVENT in time")
        .finish()
    else {
        panic!("expected EVENT");
    };
    assert_eq!(sent.id, presigned.id);

    session
        .reply(RelayMessage::Auth {
            challenge: "repub-ch".into(),
        })
        .await;
    session
        .reply(RelayMessage::Ok {
            event_id: sent.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;

    w.auth.shared_session = Some(session);
}

#[then(
    expr = "relay {string} receives AUTH signed by {word} and accepts the publication under {word}'s session"
)]
async fn check_repub_auth_and_session(
    w: &mut W,
    relay: String,
    signer_name: String,
    session_name: String,
) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let session = w.auth.shared_session.clone().expect("session");
    let expected_signer = account(&signer_name).public_key();
    let expected_session = account(&session_name).public_key();
    let expected_event_id = w.auth.repub_event_id.expect("repub event id");

    let ClientMessage::Auth(auth_event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("AUTH in time")
        .finish()
    else {
        panic!("expected AUTH");
    };
    assert_eq!(auth_event.kind, KIND_AUTH);
    assert_eq!(auth_event.pubkey, expected_signer);
    assert!(auth_event.verify().is_ok());

    session
        .reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let ClientMessage::Event(resent) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("resent EVENT in time")
        .finish()
    else {
        panic!("expected resent EVENT");
    };
    assert_eq!(resent.id, expected_event_id);
    session
        .reply(RelayMessage::Ok {
            event_id: resent.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let pub_id = w.last_publication_id.expect("pub id");
    let state = w.fava().publication(pub_id).expect("pub state");
    wait_until(
        || {
            matches!(
                state.snapshot().record.answers.get(&url),
                Some(RelayAnswer::Accepted { .. })
            )
        },
        "republish accepted",
    )
    .await;
    assert_eq!(state.snapshot().record.session, Some(expected_session));
}

#[given(
    expr = "Fava is assembled with a logged-out sign-in policy for {word} and stepped relay {string}"
)]
fn assemble_logged_out_signin_policy(w: &mut W, user_name: String, relay: String) {
    let signer = account(&user_name).signer();
    let observed = Arc::clone(&w.auth.logged_out_observed);
    let (sign_in_req_tx, sign_in_req_rx) = oneshot::channel::<()>();
    let (sign_in_done_tx, sign_in_done_rx) = oneshot::channel::<()>();
    let sign_in_req_tx = Arc::new(Mutex::new(Some(sign_in_req_tx)));
    let sign_in_done_rx = Arc::new(Mutex::new(Some(sign_in_done_rx)));
    let policy_signer = Arc::clone(&signer);
    let policy =
        PreparedAuthPolicy::from(FnAuthPolicy(move |challenge: AuthenticationChallenge| {
            let sign_in_req_tx = Arc::clone(&sign_in_req_tx);
            let sign_in_done_rx = Arc::clone(&sign_in_done_rx);
            let signer = Arc::clone(&policy_signer);
            let observed = Arc::clone(&observed);
            async move {
                *observed.lock().unwrap() = Some(ObservedChallenge {
                    account: challenge.account,
                });
                if let Some(tx) = sign_in_req_tx.lock().unwrap().take() {
                    let _ = tx.send(());
                }
                let rx = sign_in_done_rx.lock().unwrap().take();
                if let Some(rx) = rx {
                    let _ = rx.await;
                }
                Some(AuthenticationDecision::Authenticate { signer })
            }
        }));
    init_with_auth_policies(w, vec![policy], &[relay]);
    let fava = w.fava().clone();
    tokio::spawn(async move {
        if sign_in_req_rx.await.is_ok() {
            fava.log_in(signer);
            let _ = sign_in_done_tx.send(());
        }
    });
}

#[when(expr = "an anonymous subscription starts on challenging relay {string}")]
async fn anonymous_subscription_on_challenging_relay(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    assert_eq!(*w.fava().current_pubkey().snapshot(), None);

    let collected = Arc::clone(&w.collected_events);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([url])
        .on_change(move |change| {
            let mut held = collected.lock().unwrap();
            for event in change.added_or_updated {
                held.insert(event.id, event);
            }
        })
        .start();

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("connect in time")
        .accept();
    let ClientMessage::Req {
        subscription_id, ..
    } = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("REQ in time")
        .finish()
    else {
        panic!("expected REQ");
    };
    session
        .reply(RelayMessage::Auth {
            challenge: "anon-ch".into(),
        })
        .await;
    session
        .reply(RelayMessage::Closed {
            subscription_id,
            message: "auth-required: login".into(),
        })
        .await;

    w.auth.shared_session = Some(session);
    w.extra_subscriptions.push(sub);
}

#[then(
    expr = "the policy observed no account, logged {word} in, authenticated as {word}, and delivered the note"
)]
async fn check_logged_out_policy_signin_and_delivery(
    w: &mut W,
    user_name: String,
    auth_name: String,
) {
    let url = relay_url("anon-r");
    let mock = w.transport().relay(&url);
    let session = w.auth.shared_session.clone().expect("session");
    let expected_user = account(&user_name).public_key();
    let expected_auth = account(&auth_name).public_key();

    let ClientMessage::Auth(auth_event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("AUTH in time")
        .finish()
    else {
        panic!("expected AUTH");
    };
    assert_eq!(auth_event.pubkey, expected_auth);
    assert!(auth_event.verify().is_ok());
    assert_eq!(
        *w.auth.logged_out_observed.lock().unwrap(),
        Some(ObservedChallenge { account: None })
    );
    assert_eq!(*w.fava().current_pubkey().snapshot(), Some(expected_user));

    session
        .reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let ClientMessage::Req {
        subscription_id: retry_id,
        ..
    } = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("rewritten REQ in time")
        .finish()
    else {
        panic!("expected rewritten REQ");
    };
    let secret = account(&user_name).note("logged-in-on-demand", 300).await;
    let secret_id = secret.id;
    session
        .reply(RelayMessage::Event {
            subscription_id: retry_id.clone(),
            event: secret,
        })
        .await;
    session
        .reply(RelayMessage::Eose {
            subscription_id: retry_id,
        })
        .await;

    let collected = Arc::clone(&w.collected_events);
    wait_until(
        || collected.lock().unwrap().contains_key(&secret_id),
        "note delivered after logged-out policy signed in",
    )
    .await;
}

#[given(
    expr = "Fava is assembled with an interactive oneshot auth policy and stepped relay {string}"
)]
fn assemble_interactive_oneshot_policy(w: &mut W, relay: String) {
    let (seen_tx, seen_rx) = oneshot::channel::<()>();
    let (decision_tx, decision_rx) = oneshot::channel::<AuthenticationDecision>();
    let seen_tx = Arc::new(Mutex::new(Some(seen_tx)));
    let decision_rx = Arc::new(Mutex::new(Some(decision_rx)));
    let policy = FnAuthPolicy(move |_challenge: AuthenticationChallenge| {
        let seen_tx = Arc::clone(&seen_tx);
        let decision_rx = Arc::clone(&decision_rx);
        async move {
            if let Some(tx) = seen_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let rx = decision_rx
                .lock()
                .unwrap()
                .take()
                .expect("interactive prompt called once");
            rx.await.ok()
        }
    });
    w.auth.prompt_seen = Some(seen_rx);
    w.auth.prompt_decision = Some(decision_tx);
    init_with_auth_policies(w, vec![policy.into()], &[relay]);
}

#[when(
    expr = "{word} publishes a note to challenging relay {string} and waits for the auth prompt"
)]
async fn publish_and_wait_for_prompt(w: &mut W, _user: String, relay: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let pub_id = w
        .fava()
        .publish(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("gated"),
        )
        .only_on_relays([url])
        .start()
        .expect("start publish");
    w.last_publication_id = Some(pub_id);

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("connect in time")
        .accept();
    let ClientMessage::Event(event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("EVENT in time")
        .finish()
    else {
        panic!("expected EVENT");
    };
    w.auth.prompt_event_id = Some(event.id);
    w.auth.prompt_session = Some(session.clone());

    session
        .reply(RelayMessage::Auth {
            challenge: "interactive-ch".into(),
        })
        .await;
    session
        .reply(RelayMessage::Ok {
            event_id: event.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;

    let seen_rx = w.auth.prompt_seen.take().expect("prompt_seen receiver");
    tokio::time::timeout(WAIT_TIMEOUT, seen_rx)
        .await
        .expect("interactive policy invoked in time")
        .expect("prompt signal sent");
}

#[then(expr = "the publication on relay {string} is still parked with zero AUTH frames")]
async fn check_publication_parked(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    tokio::time::sleep(Duration::from_millis(30)).await;
    let pub_id = w.last_publication_id.expect("pub id");
    let state = w.fava().publication(pub_id).expect("pub state");
    assert!(
        !state.snapshot().record.answers.contains_key(&url),
        "publication should remain parked until user answers"
    );
    assert!(
        !w.transport().auths().iter().any(|(r, _)| r == &url),
        "no AUTH should be sent while prompt is pending"
    );
}

#[when(expr = "the interactive prompt approves authentication as {word}")]
fn prompt_approves(w: &mut W, user_name: String) {
    let tx = w
        .auth
        .prompt_decision
        .take()
        .expect("prompt decision sender");
    tx.send(AuthenticationDecision::Authenticate {
        signer: account(&user_name).signer(),
    })
    .expect("send approve decision");
}

#[when("the interactive prompt declines authentication")]
fn prompt_declines(w: &mut W) {
    let tx = w
        .auth
        .prompt_decision
        .take()
        .expect("prompt decision sender");
    tx.send(AuthenticationDecision::Decline)
        .expect("send decline decision");
}

#[then(expr = "relay {string} receives AUTH as {word} and accepts the publication")]
async fn check_prompt_auth_and_accept(w: &mut W, relay: String, user_name: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let session = w.auth.prompt_session.clone().expect("prompt session");
    let expected_pk = account(&user_name).public_key();
    let expected_event_id = w.auth.prompt_event_id.expect("prompt event id");

    let ClientMessage::Auth(auth_event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("AUTH after approval")
        .finish()
    else {
        panic!("expected AUTH");
    };
    assert_eq!(auth_event.pubkey, expected_pk);
    assert!(auth_event.verify().is_ok());

    session
        .reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let ClientMessage::Event(resent) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("resent EVENT after approval")
        .finish()
    else {
        panic!("expected resent EVENT");
    };
    assert_eq!(resent.id, expected_event_id);
    session
        .reply(RelayMessage::Ok {
            event_id: resent.id,
            accepted: true,
            message: String::new(),
        })
        .await;

    let pub_id = w.last_publication_id.expect("pub id");
    let state = w.fava().publication(pub_id).expect("pub state");
    wait_until(
        || {
            matches!(
                state.snapshot().record.answers.get(&url),
                Some(RelayAnswer::Accepted { .. })
            )
        },
        "publication accepted after approval",
    )
    .await;
}

#[then(expr = "relay {string} received zero AUTH frames and the publication is refused")]
async fn check_zero_auth_and_refused(w: &mut W, relay: String) {
    let url = relay_url(&relay);
    let pub_id = w.last_publication_id.expect("pub id");
    let state = w.fava().publication(pub_id).expect("pub state");
    wait_until(
        || {
            matches!(
                state.snapshot().record.answers.get(&url),
                Some(RelayAnswer::Refused { .. })
            )
        },
        &format!("publication refused on {url}"),
    )
    .await;
    assert!(
        !w.transport().auths().iter().any(|(r, _)| r == &url),
        "expected zero AUTH frames on {url}"
    );
}

#[given(expr = "Fava is assembled with default empty auth policies and stepped relays {string}")]
fn assemble_default_empty_auth_policies(w: &mut W, relays: String) {
    let relays = split_csv(&relays);
    init_with_auth_policies(w, Vec::new(), &relays);
}

#[when(expr = "{word} publishes a note to challenging relay {string} with no auth policy")]
async fn publish_challenging_no_policy(w: &mut W, _user: String, relay: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let pub_id = w
        .fava()
        .publish(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("no-policy"),
        )
        .only_on_relays([url])
        .start()
        .expect("start publish");
    w.last_publication_id = Some(pub_id);

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("connect in time")
        .accept();
    let ClientMessage::Event(event) = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("EVENT in time")
        .finish()
    else {
        panic!("expected EVENT");
    };
    session
        .reply(RelayMessage::Auth {
            challenge: "default-pub-ch".into(),
        })
        .await;
    session
        .reply(RelayMessage::Ok {
            event_id: event.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;
}

#[when(expr = "{word} subscribes to challenging relay {string} with no auth policy")]
async fn subscribe_challenging_no_policy(w: &mut W, _user: String, relay: String) {
    let url = relay_url(&relay);
    let mock = w.transport().relay(&url);
    let closed = Arc::clone(&w.auth.closed_messages);
    let sub = w
        .fava()
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .only_on_relays([url])
        .on_closed(move |_, relay, message| {
            closed
                .lock()
                .unwrap()
                .push((relay.clone(), message.to_owned()));
        })
        .start();

    let session = tokio::time::timeout(WAIT_TIMEOUT, mock.next_connect())
        .await
        .expect("connect in time")
        .accept();
    let ClientMessage::Req {
        subscription_id, ..
    } = tokio::time::timeout(WAIT_TIMEOUT, mock.next_write())
        .await
        .expect("REQ in time")
        .finish()
    else {
        panic!("expected REQ");
    };
    session
        .reply(RelayMessage::Auth {
            challenge: "default-sub-ch".into(),
        })
        .await;
    session
        .reply(RelayMessage::Closed {
            subscription_id,
            message: "auth-required: login".into(),
        })
        .await;
    w.extra_subscriptions.push(sub);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
