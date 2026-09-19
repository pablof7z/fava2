//! Outbox picks relays from relay lists, asks indexers only about pubkeys it
//! cannot find locally, and keeps up with relay lists however they arrive.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava::{Fava, Scope, Sources, Update};
use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use fava_event_model::{Source, SystemClock};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events as event_streams;
use fava_publications::{MemoryPublicationStore, Publications};
use fava_relay::channel_transport::{ChannelConnection, ChannelTransport, Control};
use fava_relay::{Decline, InboundFrame, OutboundFrame};
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::{Route, RouteRequest, RouteState, RoutedRead, Routers, Routing};
use nostr::prelude::{
    Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Signature, Tag,
    Tags, Timestamp, UnsignedEvent,
};

type App = Fava<MemoryPublicationStore>;
static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn event_owner() -> event_streams::Events {
    let path = std::env::temp_dir().join(format!(
        "fava-router-outbox-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    event_streams::Events::new(
        SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap(),
    )
}
fn accept(events: &event_streams::Events, event: Event) {
    events
        .accept([event], Source::Local)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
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

fn app_with_accounts(events: event_streams::Events) -> (App, Control, Accounts) {
    let accounts = Accounts::new();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let (transport, control) = ChannelTransport::new();
    let fava = Fava::with_transport_and_authentication(
        accounts.clone(),
        events,
        publications,
        transport,
        Arc::new(Decline),
    );
    (fava, control, accounts)
}
fn app(events: event_streams::Events) -> (App, Control) {
    let (fava, control, _) = app_with_accounts(events);
    (fava, control)
}
/// Routes through Outbox (and Fallback, when asked) without opening any REQ
/// for the picked relays, so every connection seen comes from Outbox itself.
fn engine(fava: &App, fallback: bool) -> Routing {
    let mut routers = Routers::new().with(Outbox::new(fava, [relay("indexer")]));
    if fallback {
        routers = routers.with(Fallback::new([relay("fallback")]));
    }
    let routing = Routing::new();
    routing.install(routers).unwrap();
    routing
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
        &RoutedRead::default(),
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
    let events = event_owner();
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
        accept(&events, relay_list(keys, 100, &write, &[]));
    }
    // Lists already cached when Outbox starts are used in the very first answer.
    let (fava, mut transport) = app(events);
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
    let events = event_owner();
    accept(&events, relay_list(&alice, 100, &["old"], &[]));
    let (fava, mut transport) = app(events.clone());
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
    accept(&events, relay_list(&alice, 200, &["new"], &[]));
    wait_route(&route, |state| relays(state).contains(&relay("new"))).await;
    assert!(
        transport.connects.try_recv().is_err(),
        "a cached pubkey causes no indexer request and the cache subscription opens no connection"
    );
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_queued_relay_list_updates_routing_through_the_fava_event_level() {
    let alice = Keys::generate();
    let events = event_owner();
    let (fava, mut transport, accounts) = app_with_accounts(events.clone());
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
    assert!(
        events
            .query(&[Filter::new().id(list.id)], None)
            .unwrap()
            .is_empty()
    );

    let state = wait_route(&route, |state| relays(state).contains(&relay("queued"))).await;
    assert_eq!(relays(&state), BTreeSet::from([relay("queued")]));
    assert!(
        events
            .query(&[Filter::new().id(list.id)], None)
            .unwrap()
            .is_empty()
    );

    drop(attempt);
    routing.shutdown().await;
    fava.shutdown().await;
}

#[tokio::test]
async fn a_list_without_write_relays_leaves_the_author_to_fallback() {
    let bob = Keys::generate();
    let events = event_owner();
    accept(&events, relay_list(&bob, 100, &[], &["inbox"]));
    let (fava, mut transport) = app(events);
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
    let events = event_owner();
    accept(&events, relay_list(&bob, 100, &["bob-out"], &["bob-inbox"]));
    let (fava, mut transport) = app(events);
    let routing = engine(&fava, true);
    let tags = Tags::from_list(vec![
        Tag::parse(["p", bob.public_key().to_hex().as_str()]).unwrap(),
    ]);
    let route = routing.route(RouteRequest::publication(
        alice.public_key(),
        Kind::TextNote,
        tags,
        "hi Bob",
    ));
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
