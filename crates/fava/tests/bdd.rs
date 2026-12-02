use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava::{
    By, Decrypted, Draft, Encrypted, EncryptionError, Fava, Filter, LiveQuery, PreparedRouter,
    RelayRequest, Seen, SignError, Signer, Subscription, ValueSubscription,
};
use fava_encryption_store::EncryptionStore;
use fava_event_builder::{BuildError, EventBuilder};
use fava_event_model::{EventChange, EventWithRelays};
use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_live::Live;
use fava_primitives::{
    Event, EventId, KIND_TEXT_NOTE, PublicKey, RelayUrl, Signature, Timestamp, public_keys,
};
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, PublishError, RelayAnswer, StoreFailure,
};
use fava_relay_pools::FavaRelayPools;
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use fava_signer::{Encryption, SignerFuture};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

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
    router_lookup_inside_build: Arc<Mutex<Option<bool>>>,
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
        self.cache().write(&EventChange {
            event: Some(record),
            intended_relays: BTreeSet::new(),
            intended_relays_changed: false,
            superseded: false,
            replaces: Vec::new(),
            deletes: Vec::new(),
            mark_deleted: Vec::new(),
        });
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
        routing_finished: true,
        stopped: false,
    });
}

#[given(expr = "ordered prepared routers {string} and {string} routing to relay {string}")]
fn ordered_prepared_routers(w: &mut W, first: String, second: String, relay: String) {
    let order_first = Arc::clone(&w.router_build_order);
    let lookup_inside = Arc::clone(&w.router_lookup_inside_build);
    let target = relay_url(&relay);
    let r1 = PreparedRouter::new(move |fava| {
        order_first.lock().unwrap().push(first.clone());
        *lookup_inside.lock().unwrap() = Some(fava.router::<FirstRouter>().is_some());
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

#[then("looking up the first router inside its build closure returned none")]
fn check_router_none_inside_build(w: &mut W) {
    assert_eq!(*w.router_lookup_inside_build.lock().unwrap(), Some(false));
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
    w.query_result = w.fava().query(Filter::new().kinds(kind)).get();
}

#[when(expr = "a one-shot query runs for kind {int} restricted to relay {string}")]
fn run_one_shot_query_restricted(w: &mut W, kind: u16, relay: String) {
    w.query_result = w
        .fava()
        .query(Filter::new().kinds(kind))
        .only_on_relays([relay_url(&relay)])
        .get();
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
        .get();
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

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
