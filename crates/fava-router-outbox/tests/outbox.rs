//! Outbox picks relays from relay lists, asks indexers only about pubkeys it
//! cannot find locally, and keeps up with relay lists however they arrive.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Scope, Sources, Stores, Update};
use fava_accounts::{Signer, SignerAvailability, SignerError};
use fava_event_model::{EventRecord, Source, SystemClock, VerifiedEvent};
use fava_event_store::{EventStore, EventStoreError};
use fava_event_store_sqlite::SqliteEventStore;
use fava_publications::MemoryUnpublishedQueue;
use fava_relay::channel_transport::{ChannelConnection, ChannelTransport, Control};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, Decline, InboundFrame, OutboundFrame,
};
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::{Route, RouteRequest, RouteState, Routers, Routing};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
    SecretKey, Signature, Tag, Tags, Timestamp, UnsignedEvent,
};

type App = Fava;
static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn event_owner() -> SqliteEventStore {
    SqliteEventStore::<SystemClock>::create(store_path("plain"), Default::default()).unwrap()
}
fn accept(fava: &App, event: Event) {
    fava.accept(event).unwrap();
}
/// Counts the stored copies of `id` in the cache alone, with no relay work.
fn stored(fava: &App, id: EventId) -> u64 {
    fava.scoped(Scope {
        sources: Sources {
            relays: Some(false),
            cache: Some(true),
            ..Sources::default()
        },
        ..Scope::default()
    })
    .unwrap()
    .count(&[Filter::new().id(id)])
    .unwrap()
}
struct Offline(Keys);

impl Signer for Offline {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Unavailable
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        panic!("an unavailable signer must not be called")
    }
}

fn app(cache: impl EventStore) -> (App, Control) {
    app_with_policy(cache, Decline)
}
/// Routes through Outbox (and Fallback, when asked) without opening any REQ
/// for the picked relays, so every connection seen comes from Outbox itself.
fn engine(fava: &App, fallback: bool) -> Routing {
    let mut routers = Routers::new().with(Outbox::new(fava, [relay("indexer")]).unwrap());
    if fallback {
        routers = routers.with(Fallback::new([relay("fallback")]));
    }
    let routing = Routing::new();
    routing.install(routers);
    routing
}
fn engine_with_indexers(fava: &App, indexers: &[RelayUrl]) -> Routing {
    let routers = Routers::new().with(Outbox::new(fava, indexers.to_vec()).unwrap());
    let routing = Routing::new();
    routing.install(routers);
    routing
}
fn store_path(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "fava-router-outbox-{label}-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ))
}
fn counting_event_owner() -> (CountingStore, Arc<AtomicUsize>) {
    let queries = Arc::new(AtomicUsize::new(0));
    let store = CountingStore {
        inner: SqliteEventStore::<SystemClock>::create(store_path("counting"), Default::default())
            .unwrap(),
        queries: queries.clone(),
    };
    (store, queries)
}
fn faulty_event_owner() -> (FaultyStore, Arc<AtomicBool>) {
    let failing = Arc::new(AtomicBool::new(false));
    let store = FaultyStore {
        inner: SqliteEventStore::<SystemClock>::create(store_path("faulty"), Default::default())
            .unwrap(),
        failing: failing.clone(),
    };
    (store, failing)
}
fn blind_event_owner() -> (BlindStore, Arc<AtomicBool>) {
    let blind = Arc::new(AtomicBool::new(true));
    let store = BlindStore {
        inner: SqliteEventStore::<SystemClock>::create(store_path("blind"), Default::default())
            .unwrap(),
        blind: blind.clone(),
    };
    (store, blind)
}
fn relay_list(keys: &Keys, time: u64, write: &[&str], read: &[&str]) -> Event {
    relay_list_builder(time, write, read)
        .finalize(keys)
        .unwrap()
}
fn relay_list_builder(time: u64, write: &[&str], read: &[&str]) -> EventBuilder {
    let mut builder =
        EventBuilder::new(Kind::RelayList, "").custom_created_at(Timestamp::from_secs(time));
    for name in write {
        builder = builder.tag(Tag::parse(["r", relay(name).as_str(), "write"]).unwrap());
    }
    for name in read {
        builder = builder.tag(Tag::parse(["r", relay(name).as_str(), "read"]).unwrap());
    }
    builder
}
fn pubkeys(keys: &[&Keys]) -> BTreeSet<PublicKey> {
    keys.iter().map(|keys| keys.public_key()).collect()
}
fn read(authors: &[&Keys]) -> RouteRequest {
    RouteRequest::read(
        [Filter::new().kind(Kind::TextNote).authors(pubkeys(authors))],
        [],
    )
}
/// Each selected relay, with the authors of each filter sent there.
fn authors_by_relay(state: &RouteState) -> BTreeMap<RelayUrl, BTreeSet<BTreeSet<PublicKey>>> {
    state
        .destinations()
        .iter()
        .map(|destination| {
            (
                destination.relay().clone(),
                destination
                    .filters()
                    .iter()
                    .map(|filter| filter.authors.clone().unwrap_or_default())
                    .collect(),
            )
        })
        .collect()
}
fn relays(state: &RouteState) -> BTreeSet<RelayUrl> {
    state
        .destinations()
        .iter()
        .map(|destination| destination.relay().clone())
        .collect()
}
async fn wait_route(route: &Route, predicate: impl Fn(&RouteState) -> bool) -> Arc<RouteState> {
    let mut live = route.live();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let state = live.snapshot();
            if predicate(&state) {
                return state;
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .expect("route reached the expected selection")
}
async fn req(connection: &mut ChannelConnection) -> (String, Vec<Filter>) {
    let write = tokio::time::timeout(Duration::from_secs(2), connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    let frame = write.frame.clone();
    write.complete();
    match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => (subscription_id, filters),
        other => panic!("expected REQ, got {other:?}"),
    }
}
async fn send_event(connection: &ChannelConnection, subscription_id: String, event: Event) {
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id,
            event,
        }))
        .await
        .unwrap();
}
async fn send_eose(connection: &ChannelConnection, subscription_id: String) {
    connection
        .incoming
        .send(Ok(InboundFrame::Eose { subscription_id }))
        .await
        .unwrap();
}
async fn send_closed(connection: &ChannelConnection, subscription_id: String, message: &str) {
    connection
        .incoming
        .send(Ok(InboundFrame::Closed {
            subscription_id,
            message: message.to_owned(),
        }))
        .await
        .unwrap();
}

/// A valid, deterministic key: cheaper than `Keys::generate()` for building
/// many distinct authors.
fn deterministic_keys(seed: u64) -> Keys {
    let mut bytes = [0u8; 32];
    bytes[24..].copy_from_slice(&(seed + 1).to_be_bytes());
    Keys::new(SecretKey::from_slice(&bytes).unwrap())
}

/// A NIP-09 deletion of one event, from its own author.
fn delete_event(keys: &Keys, time: u64, target: &Event) -> Event {
    EventBuilder::new(Kind::EventDeletion, "")
        .custom_created_at(Timestamp::from_secs(time))
        .tag(Tag::event(target.id))
        .finalize(keys)
        .unwrap()
}

/// Authenticates as a fixed account whenever asked, recording every challenge
/// it was asked to decide, including the account the connection required.
#[derive(Clone)]
struct RecordingAuth {
    challenges: Arc<Mutex<Vec<AuthenticationChallenge>>>,
    account: Keys,
}
impl AuthenticationPolicy for RecordingAuth {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        self.challenges.lock().unwrap().push(challenge);
        let account = self.account.public_key();
        Box::pin(async move { AuthenticationDecision::Authenticate { account } })
    }
}
impl RecordingAuth {
    fn new() -> Self {
        Self {
            challenges: Arc::new(Mutex::new(Vec::new())),
            account: Keys::generate(),
        }
    }
}

fn app_with_policy(cache: impl EventStore, policy: impl AuthenticationPolicy) -> (App, Control) {
    let (transport, control) = ChannelTransport::new();
    let fava = Fava::builder(Stores {
        event_cache: cache,
        unpublished_queue: MemoryUnpublishedQueue::new(),
    })
    .transport(transport)
    .auth_policy(policy)
    .build()
    .unwrap();
    (fava, control)
}

/// Wraps a SQLite store and counts every `query` call, so a test can prove a
/// held pubkey is never read from the cache again.
#[derive(Clone)]
struct CountingStore {
    inner: SqliteEventStore,
    queries: Arc<AtomicUsize>,
}
impl EventStore for CountingStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        self.inner.has_event_id(id)
    }
    fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
        self.inner.save(events, source)
    }
    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        self.queries.fetch_add(1, Ordering::SeqCst);
        self.inner.query(filters, sources)
    }
    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError> {
        self.inner.count(filters, sources)
    }
}

/// Wraps a SQLite store whose `query` fails while `failing` is set, modeling
/// a store that cannot open a subscription's initial history.
#[derive(Clone)]
struct FaultyStore {
    inner: SqliteEventStore,
    failing: Arc<AtomicBool>,
}
impl EventStore for FaultyStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        self.inner.has_event_id(id)
    }
    fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
        self.inner.save(events, source)
    }
    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(EventStoreError::new(std::io::Error::other(
                "induced store failure",
            )));
        }
        self.inner.query(filters, sources)
    }
    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError> {
        self.inner.count(filters, sources)
    }
}

/// Wraps a SQLite store whose `query` answers nothing for RelayList filters
/// while `blind` is set, modeling a store that does not answer a
/// subscription's initial history at once.
#[derive(Clone)]
struct BlindStore {
    inner: SqliteEventStore,
    blind: Arc<AtomicBool>,
}
impl EventStore for BlindStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        self.inner.has_event_id(id)
    }
    fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
        self.inner.save(events, source)
    }
    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        if self.blind.load(Ordering::SeqCst) && filters.iter().any(|f| f.kinds.is_some()) {
            return Ok(Vec::new());
        }
        self.inner.query(filters, sources)
    }
    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError> {
        self.inner.count(filters, sources)
    }
}

#[tokio::test]
async fn ten_authors_share_relays_while_unknown_authors_get_one_indexer_request_and_fallback() {
    let [
        alice,
        bob,
        carol,
        damon,
        sussie,
        frank,
        grace,
        heidi,
        ivan,
        judy,
    ] = std::array::from_fn(|_| Keys::generate());
    let (fava, mut transport) = app(event_owner());
    for (keys, write) in [
        (&alice, vec!["r1", "r2"]),
        (
            &bob,
            vec!["r1", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10"],
        ),
        (&carol, vec!["r1", "r5"]),
        (&damon, vec!["r5", "r9"]),
        (&sussie, vec!["r2", "r7", "r9"]),
    ] {
        accept(&fava, relay_list(keys, 100, &write, &[]));
    }
    // Lists already cached when Outbox starts are used in the very first answer.
    let routing = engine(&fava, true);
    let everyone = [
        &alice, &bob, &carol, &damon, &sussie, &frank, &grace, &heidi, &ivan, &judy,
    ];
    let unknown = [&frank, &grace, &heidi, &ivan, &judy];
    let route = routing.route(read(&everyone));
    assert_eq!(
        authors_by_relay(&route.snapshot()),
        BTreeMap::from([
            (
                relay("r1"),
                BTreeSet::from([pubkeys(&[&alice, &bob, &carol])])
            ),
            (
                relay("r5"),
                BTreeSet::from([pubkeys(&[&bob, &carol, &damon])])
            ),
            (relay("r2"), BTreeSet::from([pubkeys(&[&alice, &sussie])])),
            (relay("r9"), BTreeSet::from([pubkeys(&[&damon, &sussie])])),
            (relay("fallback"), BTreeSet::from([pubkeys(&unknown)])),
        ]),
        "four relays cover the five known authors twice each; fallback covers the rest"
    );

    let indexer = transport.connects.recv().await.unwrap();
    assert_eq!(indexer.relay, relay("indexer"));
    let mut indexer = indexer.succeed();
    let (lookup, filters) = req(&mut indexer).await;
    assert_eq!(
        filters,
        vec![
            Filter::new()
                .kind(Kind::RelayList)
                .authors(pubkeys(&unknown))
        ],
        "one indexer request for every author without a cached list"
    );

    // Frank's list arrives; he joins r1, where Outbox already reads others.
    send_event(&indexer, lookup, relay_list(&frank, 100, &["r1"], &[])).await;
    let state = wait_route(&route, |state| {
        authors_by_relay(state)
            .get(&relay("r1"))
            .is_some_and(|filters| {
                filters
                    .iter()
                    .any(|authors| authors.contains(&frank.public_key()))
            })
    })
    .await;
    assert!(
        authors_by_relay(&state)[&relay("fallback")].contains(&pubkeys(&unknown)),
        "the route only grows: fallback keeps what it already covers"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_newer_list_from_anywhere_changes_the_next_picks_without_asking_the_indexer() {
    let alice = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&alice, 100, &["old"], &[]));
    fava.apply(Scope {
        account: Update::set(Some(alice.public_key())),
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay("hidden")]))),
            cache: Some(false),
            ..Sources::default()
        },
    })
    .unwrap();
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&alice]));
    assert_eq!(relays(&route.snapshot()), BTreeSet::from([relay("old")]));

    // An unrelated source (say, an app subscription) brings in a newer list.
    accept(&fava, relay_list(&alice, 200, &["new"], &[]));
    wait_route(&route, |state| relays(state).contains(&relay("new"))).await;
    assert!(
        transport.connects.try_recv().is_err(),
        "a cached pubkey causes no indexer request and the cache subscription opens no connection"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_selected_equal_time_list_replaces_the_bootstrap_list_before_held_runs() {
    let alice = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let a = relay_list(&alice, 100, &["a"], &[]);
    let b = relay_list(&alice, 100, &["b"], &[]);
    let (initial, initial_relay, selected, selected_relay) = if a.id < b.id {
        (b, relay("b"), a, relay("a"))
    } else {
        (a, relay("a"), b, relay("b"))
    };
    accept(&fava, initial);
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&alice]));
    assert_eq!(relays(&route.snapshot()), BTreeSet::from([initial_relay]));

    // No await has let the held task read its first level. Its first event
    // is the replacement, so it cannot rely on an earlier Removed item.
    let selected_id = selected.id;
    accept(&fava, selected);
    let current = fava
        .query(&[Filter::new()
            .kind(Kind::RelayList)
            .author(alice.public_key())])
        .unwrap();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].event().id, selected_id);
    wait_route(&route, |state| relays(state).contains(&selected_relay)).await;

    // Existing routes grow, so a fresh route proves only the selected list
    // is remembered for subsequent reads.
    let fresh = routing.route(read(&[&alice]));
    assert_eq!(relays(&fresh.snapshot()), BTreeSet::from([selected_relay]));
    assert!(transport.connects.try_recv().is_err());
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_queued_relay_list_updates_routing_through_the_fava_event_level() {
    let alice = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let accounts = fava.accounts();
    accounts
        .add_signer(Arc::new(Offline(alice.clone())))
        .unwrap();
    accounts.select_account(alice.public_key()).unwrap();
    fava.apply(Scope {
        account: Update::set(Some(alice.public_key())),
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay("hidden")]))),
            cache: Some(false),
            ..Sources::default()
        },
    })
    .unwrap();
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&alice]));
    assert!(relays(&route.snapshot()).is_empty());

    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(attempt.relay, relay("indexer"));
    let publication = fava
        .publish(relay_list_builder(100, &["queued"], &[]))
        .unwrap();
    let list = publication.current().unwrap().event().clone();
    assert_eq!(list.sig, Signature::from_byte_array([0; 64]));
    // The exclusive scope admits the app's own queued event (scope A6).
    assert_eq!(stored(&fava, list.id), 1);

    let state = wait_route(&route, |state| relays(state).contains(&relay("queued"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("queued")]));
    assert_eq!(stored(&fava, list.id), 1);

    drop(attempt);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_list_without_write_relays_leaves_the_author_to_fallback() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&bob, 100, &[], &["inbox"]));
    let routing = engine(&fava, true);
    let route = routing.route(read(&[&bob]));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("fallback")])
    );
    assert!(transport.connects.try_recv().is_err());
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn alice_replies_to_bob_before_her_list_is_known() {
    let alice = Keys::generate();
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&bob, 100, &["bob-out"], &["bob-inbox"]));
    let routing = engine(&fava, true);
    let tags = Tags::from_list(vec![
        Tag::parse(["p", bob.public_key().to_hex().as_str()]).unwrap(),
    ]);
    let event = EventBuilder::new(Kind::TextNote, "hi Bob")
        .tags(tags)
        .finalize(&alice)
        .unwrap();
    let route = routing.route(RouteRequest::publication(event));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("bob-inbox"), relay("fallback")]),
        "Bob's read relay for Bob; fallback for Alice, whose list is unknown"
    );

    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (lookup, filters) = req(&mut indexer).await;
    assert_eq!(
        filters,
        vec![
            Filter::new()
                .kind(Kind::RelayList)
                .author(alice.public_key())
        ]
    );
    send_event(
        &indexer,
        lookup,
        relay_list(&alice, 100, &["alice-out"], &[]),
    )
    .await;
    let state = wait_route(&route, |state| relays(state).contains(&relay("alice-out"))).await;
    assert_eq!(
        relays(&state),
        BTreeSet::from([relay("bob-inbox"), relay("fallback"), relay("alice-out")])
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

fn mention(pubkeys: &[&Keys]) -> Tags {
    Tags::from_list(
        pubkeys
            .iter()
            .map(|keys| Tag::parse(["p", keys.public_key().to_hex().as_str()]).unwrap())
            .collect(),
    )
}

#[tokio::test]
async fn a_read_naming_only_p_tags_goes_to_those_pubkeys_read_relays_two_each() {
    let bob = Keys::generate();
    let (fava, _transport) = app(event_owner());
    accept(
        &fava,
        relay_list(&bob, 100, &["bob-out"], &["r1", "r2", "r3"]),
    );
    let routing = engine(&fava, false);
    let route = routing.route(RouteRequest::read(
        [Filter::new().kind(Kind::Reaction).pubkey(bob.public_key())],
        [],
    ));
    let state = route.snapshot();
    assert_eq!(relays(&state), BTreeSet::from([relay("r1"), relay("r2")]));
    for destination in state.destinations() {
        assert_eq!(
            destination.filters(),
            [Filter::new().kind(Kind::Reaction).pubkey(bob.public_key())]
        );
    }
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_recipient_with_five_read_relays_gets_two_of_them() {
    let alice = Keys::generate();
    let bob = Keys::generate();
    let (fava, _transport) = app(event_owner());
    accept(
        &fava,
        relay_list(&bob, 100, &[], &["r1", "r2", "r3", "r4", "r5"]),
    );
    let routing = engine(&fava, false);
    let event = EventBuilder::new(Kind::TextNote, "hi")
        .tags(mention(&[&bob]))
        .finalize(&alice)
        .unwrap();
    let route = routing.route(RouteRequest::publication(event));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("r1"), relay("r2")])
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn recipients_sharing_a_read_relay_get_it_once_and_each_is_on_two() {
    let alice = Keys::generate();
    let bob = Keys::generate();
    let carol = Keys::generate();
    let (fava, _transport) = app(event_owner());
    accept(&fava, relay_list(&bob, 100, &[], &["a", "b", "c"]));
    accept(&fava, relay_list(&carol, 100, &[], &["a", "d", "e"]));
    let routing = engine(&fava, false);
    let event = EventBuilder::new(Kind::TextNote, "hi")
        .tags(mention(&[&bob, &carol]))
        .finalize(&alice)
        .unwrap();
    let route = routing.route(RouteRequest::publication(event));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("a"), relay("b"), relay("d")])
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn profiles_contact_lists_and_replaceable_events_reach_the_indexers_and_notes_do_not() {
    let alice = Keys::generate();
    let (fava, _transport) = app(event_owner());
    let routing = engine(&fava, false);
    let indexers = BTreeSet::from([relay("indexer")]);
    for (kind, expected) in [
        (Kind::Metadata, indexers.clone()),
        (Kind::ContactList, indexers.clone()),
        (Kind::RelayList, indexers.clone()),
        (Kind::Custom(19_999), indexers.clone()),
        (Kind::Custom(20_000), BTreeSet::new()),
        (Kind::TextNote, BTreeSet::new()),
    ] {
        let event = EventBuilder::new(kind, "").finalize(&alice).unwrap();
        let route = routing.route(RouteRequest::publication(event));
        assert_eq!(relays(&route.snapshot()), expected, "{kind}");
    }
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn offline_the_first_answer_needs_no_network_and_online_adds_the_rest() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, true);
    let route = routing.route(read(&[&bob]));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("fallback")])
    );

    // Offline: the indexer connection attempt is left waiting.
    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(attempt.relay, relay("indexer"));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("fallback")])
    );

    // Online: the connection succeeds and Bob's list arrives.
    let mut indexer = attempt.succeed();
    let (lookup, _) = req(&mut indexer).await;
    send_event(&indexer, lookup, relay_list(&bob, 100, &["bob-out"], &[])).await;
    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert_eq!(
        relays(&state),
        BTreeSet::from([relay("fallback"), relay("bob-out")])
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

// --- 2.1: `held` ------------------------------------------------------

#[tokio::test]
async fn held_opens_no_req() {
    let (fava, mut transport) = app(event_owner());
    let _outbox = Outbox::new(&fava, [relay("indexer")]).unwrap();
    assert!(
        transport.connects.try_recv().is_err(),
        "constructing Outbox opens no relay connection"
    );
    fava.shutdown().await;
}

#[tokio::test]
async fn a_stored_relay_list_reaches_the_route_through_held_with_no_second_indexer_request() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    assert!(relays(&route.snapshot()).is_empty());

    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (_lookup, _filters) = req(&mut indexer).await;

    // The stored list reaches `held` directly, not through the lookup's reply.
    accept(&fava, relay_list(&bob, 100, &["bob-out"], &[]));
    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("bob-out")]));
    assert!(
        transport.connects.try_recv().is_err(),
        "no second indexer connection opens once the stored list is held"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_held_list_deleted_removes_its_entry_and_a_later_route_looks_it_up_again() {
    // A route's own destinations only grow while it is held (the engine never
    // removes one), so the deletion is observed through a fresh route, not
    // through the first route shrinking.
    let alice = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let list = relay_list(&alice, 100, &["r1"], &[]);
    accept(&fava, list.clone());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&alice]));
    assert_eq!(relays(&route.snapshot()), BTreeSet::from([relay("r1")]));
    assert!(transport.connects.try_recv().is_err());

    // `open_for`'s in-hand read finds alice's list directly and answers the
    // route synchronously, but `held`'s own background task still needs to
    // run its refilter (grown to include alice) before it can see her list
    // itself, and so before it can later notice it being deleted. Let it run
    // first, or the deletion below races held's very first refilter and is
    // missed entirely.
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }

    accept(&fava, delete_event(&alice, 200, &list));
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(route);

    let route = routing.route(read(&[&alice]));
    assert!(relays(&route.snapshot()).is_empty());
    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(
        attempt.relay,
        relay("indexer"),
        "the deleted pubkey's entry is gone, so it is looked up again"
    );
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

// --- 3.2: lookups -------------------------------------------------------

#[tokio::test]
async fn a_dropped_route_keeps_what_its_lookup_found() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (lookup, _) = req(&mut indexer).await;
    send_event(&indexer, lookup, relay_list(&bob, 100, &["bob-out"], &[])).await;
    wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;

    drop(route);
    let route = routing.route(read(&[&bob]));
    assert_eq!(
        relays(&route.snapshot()),
        BTreeSet::from([relay("bob-out")])
    );
    assert!(
        transport.connects.try_recv().is_err(),
        "a later route asks no indexer: the entry survived the drop"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_slower_indexer_answers_while_the_route_is_held() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine_with_indexers(&fava, &[relay("fast"), relay("slow")]);
    let route = routing.route(read(&[&bob]));

    let mut connections = BTreeMap::new();
    for _ in 0..2 {
        let request = transport.connects.recv().await.unwrap();
        connections.insert(request.relay.clone(), request);
    }
    let mut fast = connections.remove(&relay("fast")).unwrap().succeed();
    let mut slow = connections.remove(&relay("slow")).unwrap().succeed();
    let (fast_sub, _) = req(&mut fast).await;
    let (slow_sub, _) = req(&mut slow).await;

    send_eose(&fast, fast_sub).await;
    send_event(&slow, slow_sub, relay_list(&bob, 100, &["bob-out"], &[])).await;

    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("bob-out")]));
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_slower_indexer_after_the_route_drops_leaves_nolist_until_an_unrelated_list_arrives() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (lookup, _) = req(&mut indexer).await;
    send_eose(&indexer, lookup).await;

    drop(route);
    // An EOSE already read by the lookup's task is still applied even though
    // the route (and so the lookup) is dropped right after; let it settle.
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }

    // An unrelated subscription brings bob's list into fava. If the earlier
    // EOSE had not recorded "no list", bob would have left `held`'s authors
    // entirely and this would never reach the route.
    accept(&fava, relay_list(&bob, 100, &["bob-out"], &[]));
    let route = routing.route(read(&[&bob]));
    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("bob-out")]));
    assert!(
        transport.connects.try_recv().is_err(),
        "the NoList entry was replaced without a fresh indexer request"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn one_unreachable_indexer_and_one_eose_records_nolist() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine_with_indexers(&fava, &[relay("reachable"), relay("unreachable")]);
    let route = routing.route(read(&[&bob]));

    let mut connections = BTreeMap::new();
    for _ in 0..2 {
        let request = transport.connects.recv().await.unwrap();
        connections.insert(request.relay.clone(), request);
    }
    let _unreachable = connections.remove(&relay("unreachable")).unwrap();
    let mut reachable = connections.remove(&relay("reachable")).unwrap().succeed();
    let (sub, _) = req(&mut reachable).await;
    send_eose(&reachable, sub).await;

    // NoList persists: an unrelated later list still reaches the route with
    // no further indexer request.
    accept(&fava, relay_list(&bob, 100, &["bob-out"], &[]));
    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("bob-out")]));
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn no_indexers_opens_no_lookup() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine_with_indexers(&fava, &[]);
    let route = routing.route(read(&[&bob]));
    assert!(relays(&route.snapshot()).is_empty());
    assert!(
        transport.connects.try_recv().is_err(),
        "no indexers means no lookup subscription and nothing asked"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn no_indexers_means_the_route_is_finished_at_once() {
    let bob = Keys::generate();
    let (fava, _transport) = app(event_owner());
    let routing = engine_with_indexers(&fava, &[]);
    let route = routing.route(read(&[&bob]));
    assert!(route.snapshot().finished());
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_route_is_finished_when_the_indexer_answers_with_a_list_or_eose() {
    let bob = Keys::generate();
    let carol = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob, &carol]));
    assert!(!route.snapshot().finished(), "the indexer has not answered");
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (lookup, _) = req(&mut indexer).await;

    send_event(
        &indexer,
        lookup.clone(),
        relay_list(&bob, 100, &["bob-out"], &[]),
    )
    .await;
    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert!(!state.finished(), "carol is still being looked up");

    send_eose(&indexer, lookup).await;
    let state = wait_route(&route, |state| state.finished()).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("bob-out")]));
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn reads_use_alices_relay_before_bobs_lookup_answers() {
    let alice = Keys::generate();
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&alice, 100, &["alice-out"], &[]));
    let fava =
        fava.routers(|fava| Routers::new().with(Outbox::new(fava, [relay("indexer")]).unwrap()));
    let mut subscription = fava
        .subscribe(
            Filter::new()
                .kind(Kind::TextNote)
                .authors([alice.public_key(), bob.public_key()]),
        )
        .unwrap();
    let mut indexer = None;
    let mut alice_connection = None;
    for _ in 0..2 {
        let attempt = tokio::time::timeout(Duration::from_secs(2), transport.connects.recv())
            .await
            .unwrap()
            .unwrap();
        let url = attempt.relay.clone();
        let mut connection = attempt.succeed();
        let (id, filters) = req(&mut connection).await;
        if url == relay("indexer") {
            assert_eq!(
                filters,
                vec![Filter::new().kind(Kind::RelayList).author(bob.public_key())]
            );
            indexer = Some((connection, id));
        } else {
            assert_eq!(url, relay("alice-out"));
            assert_eq!(
                filters,
                vec![
                    Filter::new()
                        .kind(Kind::TextNote)
                        .author(alice.public_key())
                ]
            );
            alice_connection = Some((connection, id));
        }
    }
    let (alice_connection, alice_req) = alice_connection.unwrap();
    let note = EventBuilder::new(Kind::TextNote, "Alice arrives before Bob's relays")
        .finalize(&alice)
        .unwrap();
    send_event(&alice_connection, alice_req, note.clone()).await;
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(fava::Item::Event(record)) = subscription.next().await {
                if record.event().id == note.id {
                    break;
                }
            }
        }
    })
    .await
    .expect("Alice's event must arrive before Bob's lookup is answered");

    let (indexer, lookup) = indexer.unwrap();
    send_event(&indexer, lookup, relay_list(&bob, 100, &["bob-out"], &[])).await;
    let attempt = tokio::time::timeout(Duration::from_secs(2), transport.connects.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(attempt.relay, relay("bob-out"));
    let (_, filters) = req(&mut attempt.succeed()).await;
    assert_eq!(
        filters,
        vec![Filter::new().kind(Kind::TextNote).author(bob.public_key())]
    );
    fava.shutdown().await;
}

#[tokio::test]
async fn publications_send_to_known_relays_before_bobs_lookup_answers() {
    let author = Keys::generate();
    let alice = Keys::generate();
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&author, 100, &["own-out"], &[]));
    accept(&fava, relay_list(&alice, 100, &[], &["alice-in"]));
    let fava =
        fava.routers(|fava| Routers::new().with(Outbox::new(fava, [relay("indexer")]).unwrap()));
    let event = EventBuilder::new(Kind::TextNote, "deliver without waiting for Bob")
        .tags(mention(&[&alice, &bob]))
        .finalize(&author)
        .unwrap();
    let publication = fava.publish(event.clone()).unwrap();
    let route = publication.route().unwrap();
    let mut indexer = None;
    let mut sent_to = BTreeSet::new();
    let mut deliveries = Vec::new();
    for _ in 0..3 {
        let attempt = tokio::time::timeout(Duration::from_secs(2), transport.connects.recv())
            .await
            .unwrap()
            .unwrap();
        let url = attempt.relay.clone();
        let mut connection = attempt.succeed();
        if url == relay("indexer") {
            let (id, filters) = req(&mut connection).await;
            assert_eq!(
                filters,
                vec![Filter::new().kind(Kind::RelayList).author(bob.public_key())]
            );
            indexer = Some((connection, id));
        } else {
            let write = tokio::time::timeout(Duration::from_secs(2), connection.writes.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                write.frame,
                OutboundFrame::Event {
                    event: event.clone()
                }
            );
            write.complete();
            sent_to.insert(url);
            deliveries.push(connection);
        }
    }
    assert_eq!(
        sent_to,
        BTreeSet::from([relay("own-out"), relay("alice-in")])
    );
    assert!(
        !route.snapshot().finished(),
        "Bob's lookup is deliberately unanswered"
    );
    assert!(publication.current().unwrap().routing());

    let (indexer, lookup) = indexer.unwrap();
    send_event(&indexer, lookup, relay_list(&bob, 100, &[], &["bob-in"])).await;
    let attempt = tokio::time::timeout(Duration::from_secs(2), transport.connects.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(attempt.relay, relay("bob-in"));
    let mut connection = attempt.succeed();
    let write = tokio::time::timeout(Duration::from_secs(2), connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(write.frame, OutboundFrame::Event { event });
    write.complete();
    let final_route = wait_route(&route, RouteState::finished).await;
    assert_eq!(
        relays(&final_route),
        BTreeSet::from([relay("own-out"), relay("alice-in"), relay("bob-in")])
    );
    assert_eq!(
        publication.current().unwrap().answers().count(),
        0,
        "discovery completion is not delivery completion"
    );
    fava.shutdown().await;
}

#[tokio::test]
async fn an_indexer_closes_the_request_records_nothing() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (sub, _) = req(&mut indexer).await;
    send_closed(&indexer, sub, "auth-required: no").await;

    accept(&fava, relay_list(&bob, 100, &["bob-out"], &[]));
    let state = wait_route(&route, |state| relays(state).contains(&relay("bob-out"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("bob-out")]));
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn an_indexer_asks_for_authentication_with_no_route_account() {
    let alice = Keys::generate();
    let bob = Keys::generate();
    let policy = RecordingAuth::new();
    let (fava, mut transport) = app_with_policy(event_owner(), policy.clone());
    fava.apply(Scope {
        account: Update::set(Some(alice.public_key())),
        ..Scope::default()
    })
    .unwrap();
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (sub, _) = req(&mut indexer).await;
    indexer
        .incoming
        .send(Ok(InboundFrame::Auth {
            challenge: "please".to_owned(),
        }))
        .await
        .unwrap();
    send_closed(&indexer, sub, "auth-required: members only").await;

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if !policy.challenges.lock().unwrap().is_empty() {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the indexer's AUTH challenge was never decided");
    {
        let challenges = policy.challenges.lock().unwrap();
        assert_eq!(challenges.len(), 1);
        assert_eq!(
            challenges[0].required_account, None,
            "the lookup carries no route account, so the policy sees none required"
        );
    }
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_route_dropped_before_any_eose_releases_the_request_and_a_later_route_retries() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (_sub, _) = req(&mut indexer).await;

    drop(route);
    tokio::time::timeout(Duration::from_secs(2), indexer.closed)
        .await
        .expect("the indexer request was released within a bounded wait")
        .unwrap();

    let route = routing.route(read(&[&bob]));
    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(attempt.relay, relay("indexer"), "a fresh lookup is opened");
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn two_routes_for_the_same_unknown_pubkey_ask_each_indexer_once() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine_with_indexers(&fava, &[relay("i1"), relay("i2")]);
    let route_a = routing.route(read(&[&bob]));
    let route_b = routing.route(read(&[&bob]));

    let mut seen = BTreeSet::new();
    for _ in 0..2 {
        let request = transport.connects.recv().await.unwrap();
        seen.insert(request.relay.clone());
    }
    assert_eq!(seen, BTreeSet::from([relay("i1"), relay("i2")]));
    assert!(
        transport.connects.try_recv().is_err(),
        "each indexer is asked exactly once, shared by both routes"
    );
    drop(route_a);
    drop(route_b);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn store_failure_after_construction_leaves_pubkeys_unknown_for_retry() {
    // `held`'s retained watch opens over an empty author set (nothing is
    // tracked yet), so it never reads the store at construction and always
    // succeeds; `EventStoreError` is exercised through the in-hand read
    // and the lookup subscribe inside `open_for`, both driven by non-empty
    // author filters.
    let bob = Keys::generate();
    let (events, failing) = faulty_event_owner();
    let (fava, mut transport) = app(events);
    let outbox = Outbox::new(&fava, [relay("indexer")]).unwrap();
    let routing = Routing::new();
    routing.install(Routers::new().with(outbox));

    failing.store(true, Ordering::SeqCst);
    let route = routing.route(read(&[&bob]));
    assert!(relays(&route.snapshot()).is_empty());
    assert!(
        transport.connects.try_recv().is_err(),
        "both the in-hand read and the lookup subscribe fail while the store fails; nothing is asked"
    );

    failing.store(false, Ordering::SeqCst);
    drop(route);
    let route = routing.route(read(&[&bob]));
    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(
        attempt.relay,
        relay("indexer"),
        "a later route retries once the store recovers"
    );
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn held_observation_fails_to_open_when_the_store_fails_with_a_pending_publication() {
    // With no pending publication, `held`'s own filter (empty authors) and
    // the publications support watch (no publications) both collapse to no
    // store call at all, so construction cannot fail. A queued, still-unsent
    // publication gives the support watch a non-empty filter, making
    // construction-time failure reachable.
    let (events, failing) = faulty_event_owner();
    let (fava, _transport) = app(events);
    let accounts = fava.accounts();
    let author = Keys::generate();
    accounts
        .add_signer(Arc::new(Offline(author.clone())))
        .unwrap();
    accounts.select_account(author.public_key()).unwrap();
    let _publication = fava
        .publish(EventBuilder::new(Kind::TextNote, "queued"))
        .unwrap();

    failing.store(true, Ordering::SeqCst);
    let outcome = Outbox::new(&fava, [relay("indexer")]);
    assert!(
        outcome.is_err(),
        "construction propagates a store failure while opening held"
    );

    failing.store(false, Ordering::SeqCst);
    Outbox::new(&fava, [relay("indexer")]).unwrap();
    fava.shutdown().await;
}

#[tokio::test]
async fn hostile_defaults_do_not_redirect_indexer_lookups() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    fava.apply(Scope {
        sources: Sources {
            on_relays: Some(BTreeSet::from([relay("hostile")])),
            exclusive_relays: Update::set(Some(BTreeSet::from([relay("hostile")]))),
            routing: Some(false),
            ..Sources::default()
        },
        ..Scope::default()
    })
    .unwrap();
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(
        attempt.relay,
        relay("indexer"),
        "the lookup still asks only its fixed indexer, never the app's hostile defaults"
    );
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn eviction_during_a_lookup_is_never_recorded_as_nolist() {
    // A pubkey found mid-lookup, then evicted by unrelated LRU pressure
    // before its lookup's EOSE, must not freeze as `NoList`: the EOSE
    // handler excludes a pubkey it already found, regardless of whether
    // that pubkey's entry still exists.
    const CAPACITY: usize = 10_000;
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route_bob = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (lookup, _) = req(&mut indexer).await;

    // Bob's list arrives mid-lookup, before any EOSE.
    send_event(
        &indexer,
        lookup.clone(),
        relay_list(&bob, 100, &["bob-out"], &[]),
    )
    .await;
    wait_route(&route_bob, |state| {
        relays(state).contains(&relay("bob-out"))
    })
    .await;

    // Unrelated LRU pressure: fill the map past its bound with pubkeys whose
    // lists are already cached, evicting bob (the oldest entry) without ever
    // touching him again.
    let keys: Vec<Keys> = (0..CAPACITY as u64).map(deterministic_keys).collect();
    let built: Vec<Event> = keys
        .iter()
        .map(|key| relay_list(key, 100, &["bulk"], &[]))
        .collect();
    for event in built {
        accept(&fava, event);
    }
    let bulk: Vec<&Keys> = keys.iter().collect();
    let route_bulk = routing.route(read(&bulk));
    assert_eq!(
        relays(&route_bulk.snapshot()),
        BTreeSet::from([relay("bulk")])
    );
    drop(route_bulk);

    // Bob's still-open lookup now answers EOSE with nothing further; bob was
    // found earlier, so this must record nothing for him.
    send_eose(&indexer, lookup).await;
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }

    // Release bob's route, and so his lookup. Bob's list was delivered by a
    // relay and so already reached the durable cache (the same way any
    // relay-sourced event does); a later route resolves him again from that
    // cache with no fresh indexer request. If he had wrongly been recorded
    // `NoList`, `open_for` would treat him as already resolved and never
    // read the cache for him again, so his relay would never reappear.
    drop(route_bob);
    let route_again = routing.route(read(&[&bob]));
    wait_route(&route_again, |state| {
        relays(state).contains(&relay("bob-out"))
    })
    .await;
    assert!(
        transport.connects.try_recv().is_err(),
        "bob was evicted, not recorded as having no list: he resolves again from the \
         durable cache, asking no indexer"
    );
    drop(route_again);
    routing.shutdown().await;
    fava.shutdown().await;
}

// --- 3.3: warm start, by store -------------------------------------------

#[tokio::test]
async fn warm_start_with_a_store_that_answers_at_once_uses_the_cache_with_no_indexer_request() {
    let alice = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&alice, 100, &["r1"], &[]));
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&alice]));
    assert_eq!(relays(&route.snapshot()), BTreeSet::from([relay("r1")]));
    assert!(transport.connects.try_recv().is_err());
    routing.shutdown().await;
    fava.shutdown().await;
}

/// Every real store in this workspace answers a subscription's initial
/// history synchronously (`Events::watch_with_options` calls the store's
/// `query` inline). `BlindStore` models the documented "does not answer at
/// once" store by making the in-hand read miss on purpose, then letting a
/// later signal at the public event level stand in for "the cache answers".
#[tokio::test]
async fn warm_start_with_a_store_that_does_not_answer_at_once_asks_once_and_joins_later() {
    let alice = Keys::generate();
    let (events, blind) = blind_event_owner();
    let (fava, mut transport) = app(events);
    accept(&fava, relay_list(&alice, 100, &["r1"], &[]));
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&alice]));
    assert!(
        relays(&route.snapshot()).is_empty(),
        "the in-hand read finds nothing while the store is blind"
    );

    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (_sub, filters) = req(&mut indexer).await;
    assert_eq!(
        filters,
        vec![
            Filter::new()
                .kind(Kind::RelayList)
                .author(alice.public_key())
        ],
        "the indexers are asked once about the unresolved pubkey"
    );

    blind.store(false, Ordering::SeqCst);
    accept(&fava, relay_list(&alice, 200, &["r1"], &[]));
    let state = wait_route(&route, |state| relays(state).contains(&relay("r1"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("r1")]));
    routing.shutdown().await;
    fava.shutdown().await;
}

// --- 3.4: re-reads, the bound, and a new router --------------------------

#[tokio::test]
async fn a_second_route_naming_a_held_pubkey_sends_no_req_and_no_extra_query() {
    let alice = Keys::generate();
    let (events, queries) = counting_event_owner();
    let (fava, mut transport) = app(events);
    accept(&fava, relay_list(&alice, 100, &["r1"], &[]));
    let routing = engine(&fava, false);

    let route_a = routing.route(read(&[&alice]));
    assert_eq!(relays(&route_a.snapshot()), BTreeSet::from([relay("r1")]));
    let after_first = queries.load(Ordering::SeqCst);

    let route_b = routing.route(read(&[&alice]));
    assert_eq!(relays(&route_b.snapshot()), BTreeSet::from([relay("r1")]));
    assert_eq!(
        queries.load(Ordering::SeqCst),
        after_first,
        "a second route naming a held pubkey reads the cache no further"
    );
    assert!(transport.connects.try_recv().is_err());
    drop(route_a);
    drop(route_b);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn past_the_bound_the_least_recently_used_pubkeys_are_looked_up_again() {
    // An evicted pubkey's list stays in the durable cache (eviction only
    // drops Outbox's own map entry), so the "looked up again" signal is a
    // fresh cache read, not necessarily a fresh indexer REQ: count queries
    // rather than wait on a connection that a warm cache hit would never open.
    const CAPACITY: usize = 10_000;
    let keys: Vec<Keys> = (0..=CAPACITY as u64).map(deterministic_keys).collect();
    let built: Vec<Event> = keys
        .iter()
        .map(|key| relay_list(key, 100, &["bulk"], &[]))
        .collect();
    let (events, queries) = counting_event_owner();
    for event in built {
        events
            .save(&[VerifiedEvent::new(event).unwrap()], &Source::Local)
            .unwrap();
    }
    let (fava, mut transport) = app(events);
    let routing = engine(&fava, false);

    let filled: Vec<&Keys> = keys[..CAPACITY].iter().collect();
    let route_all = routing.route(read(&filled));
    assert_eq!(
        relays(&route_all.snapshot()),
        BTreeSet::from([relay("bulk")])
    );
    assert!(
        transport.connects.try_recv().is_err(),
        "every pubkey was already cached, filling the map to exactly its bound"
    );

    let touched = &keys[0];
    let route_touch = routing.route(read(&[touched]));
    assert_eq!(
        relays(&route_touch.snapshot()),
        BTreeSet::from([relay("bulk")])
    );
    drop(route_touch);
    drop(route_all);

    // One more pubkey evicts the least recently used entry, never the one
    // just touched.
    let newcomer = &keys[CAPACITY];
    let route_new = routing.route(read(&[newcomer]));
    assert_eq!(
        relays(&route_new.snapshot()),
        BTreeSet::from([relay("bulk")])
    );

    let route_touched_again = routing.route(read(&[touched]));
    assert_eq!(
        relays(&route_touched_again.snapshot()),
        BTreeSet::from([relay("bulk")]),
        "the most recently used pubkey is still held, with no fresh cache read"
    );
    let before_recheck = queries.load(Ordering::SeqCst);
    drop(route_touched_again);

    let route_recheck = routing.route(read(&filled));
    assert_eq!(
        relays(&route_recheck.snapshot()),
        BTreeSet::from([relay("bulk")]),
        "the evicted pubkey is looked up again, and its cached list still answers it"
    );
    assert_eq!(
        queries.load(Ordering::SeqCst),
        before_recheck + 1,
        "exactly the evicted pubkey needed a fresh cache read; the other \
         9,999 stayed held with none"
    );
    assert!(
        transport.connects.try_recv().is_err(),
        "no indexer is asked: the evicted pubkey's list was still cached"
    );
    drop(route_recheck);
    drop(route_new);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_new_router_with_the_same_indexers_does_not_inherit_the_memory() {
    // A NoList entry has no corresponding stored event, so it is the entry a
    // fresh in-hand read could never rediscover: the clean way to tell a new
    // router's empty map apart from one that (wrongly) carried memory over.
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    let mut indexer = transport.connects.recv().await.unwrap().succeed();
    let (sub, _) = req(&mut indexer).await;
    send_eose(&indexer, sub).await;
    // Let the lookup's task record "no list" before the router is torn down.
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
    drop(route);
    routing.shutdown().await;

    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    assert!(relays(&route.snapshot()).is_empty());
    let attempt = transport.connects.recv().await.unwrap();
    assert_eq!(
        attempt.relay,
        relay("indexer"),
        "the new router's map starts empty, so it asks the indexer about bob again"
    );
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}

// --- 3.5: release guarantees ---------------------------------------------

#[tokio::test]
async fn dropping_a_cloned_fava_handle_releases_no_application_owner() {
    let bob = Keys::generate();
    let (fava, mut transport) = app(event_owner());
    accept(&fava, relay_list(&bob, 100, &["r1"], &[]));
    let handle = fava.scoped(Scope::default()).unwrap();
    drop(handle.clone());
    drop(handle);

    // The app itself still works: a route still resolves from the cache.
    let routing = engine(&fava, false);
    let route = routing.route(read(&[&bob]));
    assert_eq!(relays(&route.snapshot()), BTreeSet::from([relay("r1")]));
    assert!(transport.connects.try_recv().is_err());
    drop(route);
    routing.shutdown().await;
    fava.shutdown().await;
}
