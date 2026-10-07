//! Subscriptions as streams over the cache, and the REQs that feed it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use e2e_support::MemoryPublicationStore;
use fava_accounts::Accounts;
use fava_event_model::{Source, SystemClock};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_live::Value;
use fava_publications::Publications;
use fava_relay::channel_transport::{ChannelConnection, ChannelTransport, Control};
use fava_relay::{InboundFrame, OutboundFrame, Relay, TransportError};
use fava_relay_pools::RelayPool;
use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::{Item, LiveFilter, RelayStatus, Request, Subscription, Subscriptions};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag,
    Timestamp,
};

/// Test shorthand for the default options; the crate has one door per read.
trait DefaultOptions {
    fn subscribe_default(
        &self,
        request: impl Into<Request>,
    ) -> Result<Subscription, fava_event_store::EventStoreError>;
}

impl DefaultOptions for Subscriptions {
    fn subscribe_default(
        &self,
        request: impl Into<Request>,
    ) -> Result<Subscription, fava_event_store::EventStoreError> {
        self.subscribe(request, ResolvedScope::default())
    }
}

const BOUND: Duration = Duration::from_secs(2);
static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn at(keys: &Keys, kind: Kind, time: u64, content: &str, tags: Vec<Tag>) -> Event {
    EventBuilder::new(kind, content)
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(time))
        .finalize(keys)
        .unwrap()
}

fn events() -> Events {
    let path = std::env::temp_dir().join(format!(
        "fava-subscriptions-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap())
}

fn subscriptions(events: Events) -> Subscriptions {
    let (transport, _control) = ChannelTransport::new();
    let relay_events = events.clone();
    let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        Accounts::new(),
        events.clone(),
        pool,
        Routing::new(),
        fava_publications::default_done_when,
    )
    .unwrap();
    Subscriptions::new(events, publications)
}

fn accept(events: &Events, event: Event, source: Source) {
    events
        .accept([event], source)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
}

fn is_stored(events: &Events, id: EventId) -> bool {
    events
        .watch(vec![Filter::new().id(id)])
        .unwrap()
        .1
        .iter()
        .any(|record| record.event().id == id)
}

async fn next(subscription: &mut Subscription) -> Item {
    tokio::time::timeout(BOUND, subscription.next())
        .await
        .expect("the subscription yielded nothing")
        .expect("the subscription ended")
}

async fn quiet(subscription: &mut Subscription) {
    if let Ok(item) = tokio::time::timeout(Duration::from_millis(100), subscription.next()).await {
        panic!("unexpected {item:?}");
    }
}

fn added(item: Item) -> EventId {
    match item {
        Item::Event(event) => event.event().id,
        other => panic!("expected an event, got {other:?}"),
    }
}

fn on_relays(relays: BTreeSet<RelayUrl>) -> ResolvedScope {
    ResolvedScope::from(Scope {
        sources: Sources {
            exclusive_relays: Update::set(Some(relays)),
            ..Default::default()
        },
        ..Default::default()
    })
}

fn relay_added(item: Item, expected: &RelayUrl) -> Vec<Filter> {
    match item {
        Item::RelayAdded { relay, filters } => {
            assert_eq!(&relay, expected);
            filters
        }
        other => panic!("expected a relay addition, got {other:?}"),
    }
}

fn set<T: Ord>(values: impl IntoIterator<Item = T>) -> BTreeSet<T> {
    values.into_iter().collect()
}

#[tokio::test]
async fn scenario_cached_first_then_the_network() {
    let bob = Keys::generate();
    let mut net = network([(bob.public_key(), relay_of("r"))].into());
    let (one, two) = (
        at(&bob, Kind::TextNote, 1, "one", vec![]),
        at(&bob, Kind::TextNote, 2, "two", vec![]),
    );
    accept(&net.events, one.clone(), Source::Local);
    accept(&net.events, two.clone(), Source::Local);
    let mut notes = net
        .subscriptions
        .subscribe_default(Filter::new().kind(Kind::TextNote).author(bob.public_key()))
        .unwrap();

    let first = set([added(next(&mut notes).await), added(next(&mut notes).await)]);
    assert_eq!(first, set([one.id, two.id]));
    let filters = relay_added(next(&mut notes).await, &relay_of("r"));
    let (_, mut connection) = connect(&mut net.control).await;
    let (subscription_id, written_filters) = req(written(&mut connection).await);
    assert_eq!(filters, written_filters);
    let three = at(&bob, Kind::TextNote, 3, "three", vec![]);
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: subscription_id.clone(),
            event: three.clone(),
        }))
        .await
        .unwrap();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose { subscription_id }))
        .await
        .unwrap();
    assert_eq!(added(next(&mut notes).await), three.id);
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("r")));
}

#[tokio::test]
async fn scenario_two_relays_send_the_same_event() {
    let events = events();
    let mut notes = subscriptions(events.clone())
        .subscribe_default(Filter::new().kind(Kind::TextNote))
        .unwrap();
    let note = at(&Keys::generate(), Kind::TextNote, 1, "n", vec![]);
    for relay in ["wss://r.example", "wss://s.example"] {
        accept(
            &events,
            note.clone(),
            Source::Relay(RelayUrl::parse(relay).unwrap()),
        );
    }
    assert_eq!(added(next(&mut notes).await), note.id);
    quiet(&mut notes).await;
}

#[tokio::test]
async fn scenario_a_result_is_replaced() {
    let events = events();
    let bob = Keys::generate();
    let old = at(&bob, Kind::Metadata, 1, "{}", vec![]);
    accept(&events, old.clone(), Source::Local);
    let mut profile = subscriptions(events.clone())
        .subscribe_default(Filter::new().kind(Kind::Metadata).author(bob.public_key()))
        .unwrap();
    assert_eq!(added(next(&mut profile).await), old.id);

    let new = at(&bob, Kind::Metadata, 2, r#"{"name":"bob"}"#, vec![]);
    accept(&events, new.clone(), Source::Local);
    assert_eq!(added(next(&mut profile).await), new.id);
    assert_eq!(next(&mut profile).await, Item::Removed(old.id));
}

async fn two_versions_from_two_relays_end_with_newest(old_first: bool) {
    let events = events();
    let alice = Keys::generate();
    let old = at(&alice, Kind::Metadata, 1, "old", vec![]);
    let new = at(&alice, Kind::Metadata, 2, "new", vec![]);
    let profile = subscriptions(events.clone())
        .subscribe_default(
            Filter::new()
                .kind(Kind::Metadata)
                .author(alice.public_key()),
        )
        .unwrap();
    let live = profile.live();
    let deliveries = if old_first {
        [
            (old.clone(), Source::Relay(relay_of("old"))),
            (new.clone(), Source::Relay(relay_of("new"))),
        ]
    } else {
        [
            (new.clone(), Source::Relay(relay_of("new"))),
            (old.clone(), Source::Relay(relay_of("old"))),
        ]
    };
    for (event, source) in deliveries {
        accept(&events, event, source);
    }
    tokio::time::timeout(BOUND, async {
        loop {
            let ids: BTreeSet<_> = live.snapshot().events.keys().copied().collect();
            if ids == set([new.id]) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the subscription did not settle on the newest profile");
}

#[tokio::test]
async fn two_versions_from_two_relays_old_then_new() {
    two_versions_from_two_relays_end_with_newest(true).await;
}

#[tokio::test]
async fn two_versions_from_two_relays_new_then_old() {
    two_versions_from_two_relays_end_with_newest(false).await;
}

#[tokio::test]
async fn deleting_the_newest_version_leaves_the_subscription_empty() {
    let events = events();
    let alice = Keys::generate();
    let profile = at(&alice, Kind::Metadata, 2, "profile", vec![]);
    accept(&events, profile.clone(), Source::Local);
    let subscription = subscriptions(events.clone())
        .subscribe_default(
            Filter::new()
                .kind(Kind::Metadata)
                .author(alice.public_key()),
        )
        .unwrap();
    let live = subscription.live();
    assert_eq!(live.snapshot().events.len(), 1);
    let deletion = at(
        &alice,
        Kind::EventDeletion,
        3,
        "",
        vec![Tag::event(profile.id)],
    );
    accept(&events, deletion, Source::Local);
    tokio::time::timeout(BOUND, async {
        while !live.snapshot().events.is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the deleted newest profile remained visible");
}

#[tokio::test]
async fn an_ephemeral_event_reaches_next_but_not_flat_map() {
    let events = events();
    let subscriptions = subscriptions(events.clone());
    let filter = Filter::new().kind(Kind::Custom(20_001));
    let mapped = subscriptions
        .subscribe_default(filter.clone())
        .unwrap()
        .flat_map(|matched| [matched.event().id]);
    let mut streamed = subscriptions.subscribe_default(filter).unwrap();
    let ephemeral = at(&Keys::generate(), Kind::Custom(20_001), 1, "typing", vec![]);
    let next = tokio::spawn(async move { streamed.next().await });
    tokio::task::yield_now().await;
    accept(
        &events,
        ephemeral.clone(),
        Source::Relay(relay_of("typing")),
    );
    assert_eq!(
        added(
            tokio::time::timeout(BOUND, next)
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
        ),
        ephemeral.id
    );
    assert!(mapped.snapshot().is_empty());
}

#[tokio::test]
async fn live_authors_add_and_remove_matches() {
    let events = events();
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let from_alice = at(&alice, Kind::TextNote, 1, "alice", vec![]);
    let from_bob = at(&bob, Kind::TextNote, 2, "bob", vec![]);
    accept(&events, from_alice.clone(), Source::Local);
    accept(&events, from_bob.clone(), Source::Local);
    let follows = Value::new(set([alice.public_key()]));
    let mut notes = subscriptions(events)
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(follows.live()),
        )
        .unwrap();
    assert_eq!(added(next(&mut notes).await), from_alice.id);

    follows
        .set(set([alice.public_key(), bob.public_key()]))
        .unwrap();
    assert_eq!(added(next(&mut notes).await), from_bob.id);

    follows.set(set([bob.public_key()])).unwrap();
    assert_eq!(next(&mut notes).await, Item::Removed(from_alice.id));
    let results = notes.live().snapshot();
    assert_eq!(
        results.events.keys().copied().collect::<Vec<_>>(),
        [from_bob.id]
    );
}

#[tokio::test]
async fn an_empty_live_set_matches_nothing() {
    let events = events();
    accept(
        &events,
        at(&Keys::generate(), Kind::TextNote, 1, "n", vec![]),
        Source::Local,
    );
    let liked = Value::new(BTreeSet::<EventId>::new());
    let mut feed = subscriptions(events)
        .subscribe_default(LiveFilter::from(Filter::new()).ids(liked.live()))
        .unwrap();
    quiet(&mut feed).await;
    assert!(feed.live().snapshot().events.is_empty());
}

fn liked_id(reaction: &fava_event_model::EventRecord) -> Option<EventId> {
    if reaction.event().content == "-" {
        return None;
    }
    reaction.event().tags.event_ids().last()
}

#[tokio::test]
async fn per_event_mappings_count_contributions() {
    let events = events();
    let (carol, bob) = (Keys::generate(), Keys::generate());
    let target = at(&Keys::generate(), Kind::TextNote, 1, "x", vec![]);
    for reactor in [&carol, &bob] {
        accept(
            &events,
            at(reactor, Kind::Reaction, 2, "+", vec![Tag::event(target.id)]),
            Source::Local,
        );
    }
    let follows = Value::new(set([carol.public_key(), bob.public_key()]));
    let liked = subscriptions(events)
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::Reaction)).authors(follows.live()),
        )
        .unwrap()
        .flat_map(liked_id);
    assert_eq!(*liked.snapshot(), set([target.id]));

    follows.set(set([bob.public_key()])).unwrap();
    assert_eq!(*liked.snapshot(), set([target.id]), "Bob still likes it");
    follows.set(set([Keys::generate().public_key()])).unwrap();
    assert!(liked.snapshot().is_empty());
}

#[tokio::test]
async fn search_filter_is_stripped_and_subscription_succeeds() {
    let subs = subscriptions(events());
    let result = subs.subscribe_default(Filter::new().kind(Kind::TextNote).search("nostr"));
    assert!(result.is_ok());
}

// ---- The network ----

fn relay_of(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

/// Routes each author to the relay the test assigned it.
#[derive(Clone)]
struct ByAuthor {
    relays: Arc<BTreeMap<PublicKey, RelayUrl>>,
    opened: Arc<AtomicUsize>,
}

struct ByAuthorWork {
    relays: Arc<BTreeMap<PublicKey, RelayUrl>>,
    request: RouteRequest,
}

#[derive(Clone)]
struct ControlledRouter {
    destinations: Value<Vec<Destination>>,
}

struct ControlledRouterWork {
    destinations: Value<Vec<Destination>>,
}

impl Router for ByAuthor {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Box::new(ByAuthorWork {
            relays: Arc::clone(&self.relays),
            request: request.clone(),
        })
    }
}

impl RouterWork for ByAuthorWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let Some(read) = self.request.as_read() else {
            return RouterObservation {
                destinations: Vec::new(),
                finished: true,
            };
        };
        let mut by_relay: BTreeMap<RelayUrl, BTreeSet<PublicKey>> = BTreeMap::new();
        for filter in read.filters() {
            for author in filter.authors.iter().flatten() {
                if let Some(relay) = self.relays.get(author) {
                    by_relay.entry(relay.clone()).or_default().insert(*author);
                }
            }
        }
        let destinations = by_relay
            .into_iter()
            .map(|(relay, authors)| Destination {
                relay,
                filters: read
                    .filters()
                    .iter()
                    .map(|filter| {
                        let mut narrowed = filter.clone();
                        narrowed.authors = Some(authors.clone());
                        narrowed
                    })
                    .collect(),
                covers: authors,
            })
            .collect();
        RouterObservation {
            destinations,
            finished: true,
        }
    }
}

impl Router for ControlledRouter {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(ControlledRouterWork {
            destinations: self.destinations.clone(),
        })
    }
}

impl RouterWork for ControlledRouterWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.destinations.snapshot().as_ref().clone(),
            finished: true,
        }
    }

    fn changes(&self) -> Option<fava_live::Changes> {
        Some(self.destinations.live().changes())
    }
}

struct Net {
    events: Events,
    subscriptions: Subscriptions,
    control: Control,
    router: ByAuthor,
    _routing: Routing,
}

struct ControlledNet {
    subscriptions: Subscriptions,
    control: Control,
    _routing: Routing,
}

fn network(relays: BTreeMap<PublicKey, RelayUrl>) -> Net {
    let events = events();
    let (transport, control) = ChannelTransport::new();
    let relay_events = events.clone();
    let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
    let router = ByAuthor {
        relays: Arc::new(relays),
        opened: Arc::new(AtomicUsize::new(0)),
    };
    let routing = Routing::new();
    routing.install(Routers::new().with(router.clone()));
    let subscriptions = subscriptions(events.clone()).with_relays(Some(routing.clone()), pool);
    Net {
        events,
        subscriptions,
        control,
        router,
        _routing: routing,
    }
}

fn controlled_network(destinations: Vec<Destination>) -> (ControlledNet, ControlledRouter) {
    let events = events();
    let (transport, control) = ChannelTransport::new();
    let relay_events = events.clone();
    let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
    let controlled = ControlledRouter {
        destinations: Value::new(destinations),
    };
    let routing = Routing::new();
    routing.install(Routers::new().with(controlled.clone()));
    let subscriptions = subscriptions(events.clone()).with_relays(Some(routing.clone()), pool);
    (
        ControlledNet {
            subscriptions,
            control,
            _routing: routing,
        },
        controlled,
    )
}

async fn connect(control: &mut Control) -> (RelayUrl, ChannelConnection) {
    let request = tokio::time::timeout(BOUND, control.connects.recv())
        .await
        .expect("no connect")
        .unwrap();
    let relay = request.relay.clone();
    (relay, request.succeed())
}

async fn written(connection: &mut ChannelConnection) -> OutboundFrame {
    let write = tokio::time::timeout(BOUND, connection.writes.recv())
        .await
        .expect("nothing written")
        .expect("connection closed");
    let frame = write.frame.clone();
    write.complete();
    frame
}

fn req(frame: OutboundFrame) -> (String, Vec<Filter>) {
    match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => (subscription_id, filters),
        other => panic!("expected REQ, got {other:?}"),
    }
}

/// The next REQ written, skipping over CLOSE frames for REQs an uncovered
/// request change released. Without `REQ_HANDOFF_GRACE`, the wire may show
/// that CLOSE before the replacement REQ (design.md - Risks, second item, of
/// subscription-demand-composition).
async fn written_req(connection: &mut ChannelConnection) -> (String, Vec<Filter>) {
    loop {
        match written(connection).await {
            OutboundFrame::Req {
                subscription_id,
                filters,
            } => return (subscription_id, filters),
            OutboundFrame::Close { .. } => continue,
            other => panic!("expected REQ, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn scenario_waiting_for_relay_r() {
    let alice = Keys::generate();
    let mut net = network([(alice.public_key(), relay_of("a"))].into());
    let mut notes = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
        )
        .unwrap();
    let (relay, mut connection) = connect(&mut net.control).await;
    assert_eq!(relay, relay_of("a"));
    let (sub, filters) = req(written(&mut connection).await);
    assert_eq!(relay_added(next(&mut notes).await, &relay_of("a")), filters);
    let note = at(&alice, Kind::TextNote, 1, "hi", vec![]);
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: sub.clone(),
            event: note.clone(),
        }))
        .await
        .unwrap();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: sub,
        }))
        .await
        .unwrap();
    assert_eq!(added(next(&mut notes).await), note.id);
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("a")));
    assert!(notes.live().snapshot().relays[&relay_of("a")].eosed);
    assert!(is_stored(&net.events, note.id));
}

#[tokio::test]
async fn invalid_event_count_reaches_the_relay_reply() {
    let alice = Keys::generate();
    let relay = relay_of("invalid");
    let mut net = network([(alice.public_key(), relay.clone())].into());
    let mut notes = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
        )
        .unwrap();
    let (_, mut connection) = connect(&mut net.control).await;
    let (subscription_id, filters) = req(written(&mut connection).await);
    assert_eq!(relay_added(next(&mut notes).await, &relay), filters);
    let results = notes.live();
    let mut changes = results.changes();

    let good = at(&alice, Kind::TextNote, 1, "valid", vec![]);
    let bad_id = Event::new(
        EventId::from_byte_array([1; 32]),
        good.pubkey,
        good.created_at,
        good.kind,
        good.tags.clone(),
        good.content.clone(),
        good.sig,
    );
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: subscription_id.clone(),
            event: bad_id.clone(),
        }))
        .await
        .unwrap();
    tokio::time::timeout(BOUND, async {
        while results.snapshot().relays[&relay].invalid_events != 1 {
            changes.changed().await.unwrap();
        }
    })
    .await
    .expect("invalid event count did not reach the subscription");
    assert!(!is_stored(&net.events, bad_id.id));

    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id,
            event: good.clone(),
        }))
        .await
        .unwrap();
    assert_eq!(added(next(&mut notes).await), good.id);
    assert_eq!(results.snapshot().relays[&relay].invalid_events, 1);
}

#[tokio::test]
async fn scenario_a_relay_refuses_the_request() {
    let alice = Keys::generate();
    let mut net = network([(alice.public_key(), relay_of("a"))].into());
    let mut notes = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
        )
        .unwrap();
    let (_, mut connection) = connect(&mut net.control).await;
    let (sub, filters) = req(written(&mut connection).await);
    assert_eq!(relay_added(next(&mut notes).await, &relay_of("a")), filters);
    connection
        .incoming
        .send(Ok(InboundFrame::Closed {
            subscription_id: sub,
            message: "restricted: members only".into(),
        }))
        .await
        .unwrap();
    assert_eq!(
        next(&mut notes).await,
        Item::Closed {
            relay: relay_of("a"),
            message: "restricted: members only".into()
        }
    );
    if let Ok(Some(write)) =
        tokio::time::timeout(Duration::from_millis(200), connection.writes.recv()).await
    {
        panic!("the closed REQ was asked again: {:?}", write.frame);
    }
    assert_eq!(
        notes.live().snapshot().relays[&relay_of("a")]
            .closed
            .as_deref(),
        Some("restricted: members only")
    );
    assert_eq!(
        notes.live().snapshot().relays[&relay_of("a")].status,
        RelayStatus::Closed("restricted: members only".into())
    );
}

#[tokio::test]
async fn another_reqs_eose_keeps_a_relays_closed_message() {
    let alice = Keys::generate();
    let mut net = network([(alice.public_key(), relay_of("a"))].into());
    let notes = net
        .subscriptions
        .subscribe_default(Request::new([
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
            Filter::new()
                .kind(Kind::Metadata)
                .author(alice.public_key())
                .limit(20),
        ]))
        .unwrap();
    let (_, mut connection) = connect(&mut net.control).await;
    let mut subs = BTreeMap::new();
    for _ in 0..2 {
        let (sub, filters) = req(written(&mut connection).await);
        subs.insert(filters[0].kinds.clone(), sub);
    }
    let notes_sub = subs[&Some(set([Kind::TextNote]))].clone();
    let profile_sub = subs[&Some(set([Kind::Metadata]))].clone();
    connection
        .incoming
        .send(Ok(InboundFrame::Closed {
            subscription_id: notes_sub,
            message: "restricted: no notes".into(),
        }))
        .await
        .unwrap();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: profile_sub,
        }))
        .await
        .unwrap();
    let results = notes.live();
    wait_for(|| {
        results
            .snapshot()
            .relays
            .get(&relay_of("a"))
            .is_some_and(|reply| reply.eosed)
    })
    .await;
    assert_eq!(
        results.snapshot().relays[&relay_of("a")].closed.as_deref(),
        Some("restricted: no notes")
    );
}

#[tokio::test]
async fn scenario_the_route_drops_a_relay() {
    let (alice, dave) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("a")),
            (dave.public_key(), relay_of("d")),
        ]
        .into(),
    );
    let follows = Value::new(set([alice.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(follows.live()),
        )
        .unwrap();
    let (_, mut on_a) = connect(&mut net.control).await;
    let (_, alice_filters) = req(written(&mut on_a).await);
    assert_eq!(
        relay_added(next(&mut notes).await, &relay_of("a")),
        alice_filters
    );

    follows.set(set([dave.public_key()])).unwrap();
    let (relay, mut on_d) = connect(&mut net.control).await;
    assert_eq!(relay, relay_of("d"));
    let (_, filters) = req(written(&mut on_d).await);
    assert_eq!(filters[0].authors, Some(set([dave.public_key()])));
    assert_eq!(relay_added(next(&mut notes).await, &relay_of("d")), filters);
    assert_eq!(next(&mut notes).await, Item::RelayRemoved(relay_of("a")));
    let current = notes.live().snapshot();
    assert!(!current.relays.contains_key(&relay_of("a")));
    assert!(current.relays.contains_key(&relay_of("d")));
    // Alice's relay is no longer used: its connection closes, only after
    // Dave's REQ was opened.
    tokio::time::timeout(BOUND, &mut on_a.closed)
        .await
        .expect("an unused relay stayed connected")
        .ok();
    drop(notes);
}

#[tokio::test]
async fn scenario_a_relay_joins_the_request() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("one")),
            (bob.public_key(), relay_of("two")),
        ]
        .into(),
    );
    let authors = Value::new(set([alice.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
        )
        .unwrap();
    let results = notes.live();
    let (_, mut relay_one) = connect(&mut net.control).await;
    let (relay_one_id, filters_one) = req(written(&mut relay_one).await);
    assert_eq!(
        relay_added(next(&mut notes).await, &relay_of("one")),
        filters_one
    );
    relay_one
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: relay_one_id,
        }))
        .await
        .unwrap();
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("one")));
    wait_for(|| results.snapshot().eose).await;

    authors
        .set(set([alice.public_key(), bob.public_key()]))
        .unwrap();
    let added_filters = relay_added(next(&mut notes).await, &relay_of("two"));
    assert_eq!(added_filters[0].authors, Some(set([bob.public_key()])));
    assert!(!results.snapshot().eose);
    let (_, mut relay_two) = connect(&mut net.control).await;
    let (subscription_id, written_filters) = req(written(&mut relay_two).await);
    assert_eq!(added_filters, written_filters);
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("one")));

    let note = at(&bob, Kind::TextNote, 1, "from bob", vec![]);
    relay_two
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: subscription_id.clone(),
            event: note.clone(),
        }))
        .await
        .unwrap();
    relay_two
        .incoming
        .send(Ok(InboundFrame::Eose { subscription_id }))
        .await
        .unwrap();
    assert_eq!(added(next(&mut notes).await), note.id);
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("two")));
}

#[tokio::test]
async fn scenario_what_was_asked_where() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let net = network(
        [
            (alice.public_key(), relay_of("one")),
            (bob.public_key(), relay_of("two")),
        ]
        .into(),
    );
    let filter = Filter::new()
        .kind(Kind::Metadata)
        .authors([alice.public_key(), bob.public_key()]);
    let subscription = net.subscriptions.subscribe_default(filter).unwrap();
    let results = subscription.live();
    wait_for(|| results.snapshot().relays.len() == 2).await;
    let current = results.snapshot();
    assert_eq!(
        current.relays[&relay_of("one")].filters[0].authors,
        Some(set([alice.public_key()]))
    );
    assert_eq!(
        current.relays[&relay_of("two")].filters[0].authors,
        Some(set([bob.public_key()]))
    );
}

#[tokio::test]
async fn scenario_waiting_for_an_offline_relay() {
    let mut net = network(BTreeMap::new());
    let relay = relay_of("offline");
    let subscription = net
        .subscriptions
        .subscribe(
            Request::new([Filter::new().kind(Kind::TextNote)]),
            on_relays(set([relay.clone()])),
        )
        .unwrap();
    let results = subscription.live();
    wait_for(|| {
        results
            .snapshot()
            .relays
            .get(&relay)
            .is_some_and(|reply| reply.status == RelayStatus::Pending)
    })
    .await;

    let (_, mut connection) = connect(&mut net.control).await;
    req(written(&mut connection).await);
    wait_for(|| {
        results
            .snapshot()
            .relays
            .get(&relay)
            .is_some_and(|reply| reply.status == RelayStatus::Active && !reply.eosed)
    })
    .await;
}

async fn connect_requested_relays(
    net: &mut Net,
    count: usize,
) -> BTreeMap<RelayUrl, (String, ChannelConnection)> {
    let mut connected = BTreeMap::new();
    for _ in 0..count {
        let (relay, mut connection) = connect(&mut net.control).await;
        let (subscription_id, _) = req(written(&mut connection).await);
        connected.insert(relay, (subscription_id, connection));
    }
    connected
}

#[tokio::test]
async fn scenario_different_relays_in_different_states() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("r")),
            (bob.public_key(), relay_of("s")),
        ]
        .into(),
    );
    let subscription = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .authors([alice.public_key(), bob.public_key()]),
        )
        .unwrap();
    let results = subscription.live();
    let mut relays = connect_requested_relays(&mut net, 2).await;
    let (r_id, r) = relays.get_mut(&relay_of("r")).unwrap();
    r.incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: r_id.clone(),
        }))
        .await
        .unwrap();
    wait_for(|| {
        let current = results.snapshot();
        current.relays[&relay_of("r")].eosed
            && current.relays[&relay_of("s")].status == RelayStatus::Active
            && !current.relays[&relay_of("s")].eosed
    })
    .await;
    assert!(!results.snapshot().eose);
}

#[tokio::test]
async fn scenario_all_stored_events_received() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("r")),
            (bob.public_key(), relay_of("s")),
        ]
        .into(),
    );
    let subscription = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .authors([alice.public_key(), bob.public_key()]),
        )
        .unwrap();
    let results = subscription.live();
    let mut relays = connect_requested_relays(&mut net, 2).await;
    for (subscription_id, connection) in relays.values_mut() {
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
    }
    wait_for(|| results.snapshot().eose).await;
}

#[tokio::test]
async fn scenario_connection_drops_after_eose() {
    let mut net = network(BTreeMap::new());
    let relay = relay_of("r");
    let subscription = net
        .subscriptions
        .subscribe(
            Request::new([Filter::new().kind(Kind::TextNote)]),
            on_relays(set([relay.clone()])),
        )
        .unwrap();
    let results = subscription.live();
    let (_, mut first) = connect(&mut net.control).await;
    let (first_id, _) = req(written(&mut first).await);
    first
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: first_id,
        }))
        .await
        .unwrap();
    wait_for(|| results.snapshot().relays[&relay].eosed).await;

    first
        .incoming
        .send(Err(TransportError::new("controlled disconnect")))
        .await
        .unwrap();
    // relay-req-current-state / subscription-demand-composition: the REQ is
    // not written on the relay's current (no) connection, so it reads
    // Pending, not Active, until it is written again below.
    wait_for(|| results.snapshot().relays[&relay].status == RelayStatus::Pending).await;

    let (_, mut second) = connect(&mut net.control).await;
    let (second_id, _) = req(written(&mut second).await);
    assert_eq!(
        results.snapshot().relays[&relay].status,
        RelayStatus::Active
    );
    assert!(!results.snapshot().relays[&relay].eosed);
    second
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: second_id,
        }))
        .await
        .unwrap();
    wait_for(|| results.snapshot().relays[&relay].eosed).await;
}

#[tokio::test]
async fn a_relays_eose_resets_when_the_request_grows_on_it() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("r")),
            (bob.public_key(), relay_of("r")),
        ]
        .into(),
    );
    let follows = Value::new(set([alice.public_key()]));
    let notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(follows.live()),
        )
        .unwrap();
    let results = notes.live();
    let (_, mut connection) = connect(&mut net.control).await;
    let (sub, _) = req(written(&mut connection).await);
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: sub,
        }))
        .await
        .unwrap();
    wait_for(|| {
        results
            .snapshot()
            .relays
            .get(&relay_of("r"))
            .is_some_and(|r| r.eosed)
    })
    .await;

    follows
        .set(set([alice.public_key(), bob.public_key()]))
        .unwrap();
    let (added_sub, filters) = req(written(&mut connection).await);
    assert_eq!(filters[0].authors, Some(set([bob.public_key()])));
    wait_for(|| {
        results
            .snapshot()
            .relays
            .get(&relay_of("r"))
            .is_some_and(|r| !r.eosed)
    })
    .await;
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: added_sub,
        }))
        .await
        .unwrap();
    wait_for(|| {
        results
            .snapshot()
            .relays
            .get(&relay_of("r"))
            .is_some_and(|r| r.eosed)
    })
    .await;
}

#[tokio::test]
async fn explicit_relays_ask_no_router_and_dropping_closes_the_reqs() {
    let mut net = network(BTreeMap::new());
    let notes = net
        .subscriptions
        .subscribe(
            Request::new([Filter::new().kind(Kind::TextNote)]),
            on_relays(set([relay_of("h")])),
        )
        .unwrap();
    let (relay, mut connection) = connect(&mut net.control).await;
    assert_eq!(relay, relay_of("h"));
    req(written(&mut connection).await);
    assert_eq!(net.router.opened.load(Ordering::SeqCst), 0);

    drop(notes);
    tokio::time::timeout(BOUND, &mut connection.closed)
        .await
        .expect("the relay stayed connected after the subscription was dropped")
        .ok();
}

#[tokio::test]
async fn equal_fixed_options_share_and_different_explicit_relays_do_not() {
    let net = network(BTreeMap::new());
    let request = Request::new([Filter::new().kind(Kind::TextNote)]);
    let options = ResolvedScope::from(Scope {
        sources: Sources {
            on_relays: Some(set([relay_of("h")])),
            ..Default::default()
        },
        ..Default::default()
    });
    let _first = net
        .subscriptions
        .subscribe(request.clone(), options.clone())
        .unwrap();
    let _shared = net
        .subscriptions
        .subscribe(request.clone(), options)
        .unwrap();
    wait_for(|| net.router.opened.load(Ordering::SeqCst) == 1).await;

    let _different = net
        .subscriptions
        .subscribe(
            request,
            ResolvedScope::from(Scope {
                sources: Sources {
                    on_relays: Some(set([relay_of("i")])),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    wait_for(|| net.router.opened.load(Ordering::SeqCst) == 2).await;
}

#[tokio::test]
async fn different_required_accounts_open_separate_connections() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let relay = relay_of("account-scoped");
    let mut net = network(BTreeMap::new());
    let request = Request::new([Filter::new().kind(Kind::TextNote)]);
    let _alice = net
        .subscriptions
        .subscribe(
            request.clone(),
            ResolvedScope::from(Scope {
                account: Update::set(Some(alice.public_key())),
                sources: Sources {
                    exclusive_relays: Update::set(Some(set([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let _bob = net
        .subscriptions
        .subscribe(
            request,
            ResolvedScope::from(Scope {
                account: Update::set(Some(bob.public_key())),
                sources: Sources {
                    exclusive_relays: Update::set(Some(set([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();

    let (first_relay, mut first) = connect(&mut net.control).await;
    req(written(&mut first).await);
    let (second_relay, mut second) = connect(&mut net.control).await;
    req(written(&mut second).await);
    assert_eq!(first_relay, relay);
    assert_eq!(second_relay, relay);
}

#[tokio::test]
async fn no_required_account_and_required_account_open_separate_connections() {
    let alice = Keys::generate();
    let relay = relay_of("public-and-account-scoped");
    let mut net = network(BTreeMap::new());
    let request = Request::new([Filter::new().kind(Kind::TextNote)]);
    let _public = net
        .subscriptions
        .subscribe(
            request.clone(),
            ResolvedScope::from(Scope {
                account: Update::set(None),
                sources: Sources {
                    exclusive_relays: Update::set(Some(set([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let _alice = net
        .subscriptions
        .subscribe(
            request,
            ResolvedScope::from(Scope {
                account: Update::set(Some(alice.public_key())),
                sources: Sources {
                    exclusive_relays: Update::set(Some(set([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();

    let (first_relay, mut first) = connect(&mut net.control).await;
    req(written(&mut first).await);
    let (second_relay, mut second) = connect(&mut net.control).await;
    req(written(&mut second).await);
    assert_eq!(first_relay, relay);
    assert_eq!(second_relay, relay);
}

#[tokio::test]
async fn same_required_account_shares_one_connection_with_distinct_reqs() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let relay = relay_of("shared-account-scoped");
    let mut net = network(BTreeMap::new());
    let text_notes = Filter::new()
        .kind(Kind::TextNote)
        .author(alice.public_key());
    let metadata = Filter::new().kind(Kind::Metadata).author(bob.public_key());
    let options = ResolvedScope::from(Scope {
        account: Update::set(Some(alice.public_key())),
        sources: Sources {
            exclusive_relays: Update::set(Some(set([relay.clone()]))),
            ..Default::default()
        },
        ..Default::default()
    });
    let _notes = net
        .subscriptions
        .subscribe(Request::new([text_notes.clone()]), options.clone())
        .unwrap();
    let _profiles = net
        .subscriptions
        .subscribe(Request::new([metadata.clone()]), options)
        .unwrap();

    let (connected_relay, mut connection) = connect(&mut net.control).await;
    assert_eq!(connected_relay, relay);
    let (_, first) = req(written(&mut connection).await);
    let (_, second) = req(written(&mut connection).await);
    assert!(
        (first == vec![text_notes.clone()] && second == vec![metadata.clone()])
            || (first == vec![metadata] && second == vec![text_notes]),
        "both non-mergeable REQs must be written on the shared connection"
    );
}

#[tokio::test]
async fn router_route_changes_add_beside_retained_router_and_explicit_relays() {
    let filter = Filter::new().kind(Kind::TextNote);
    let destination = |relay| Destination {
        relay,
        filters: vec![filter.clone()],
        covers: BTreeSet::new(),
    };
    let (mut net, router) = controlled_network(vec![destination(relay_of("r"))]);
    let notes = net
        .subscriptions
        .subscribe(
            Request::new([filter.clone()]),
            ResolvedScope::from(Scope {
                sources: Sources {
                    on_relays: Some(set([relay_of("h")])),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let results = notes.live();

    let mut connections = BTreeMap::new();
    for _ in 0..2 {
        let (relay, mut connection) = connect(&mut net.control).await;
        req(written(&mut connection).await);
        connections.insert(relay, connection);
    }
    assert_eq!(
        connections.keys().cloned().collect::<BTreeSet<_>>(),
        set([relay_of("h"), relay_of("r")])
    );
    wait_for(|| {
        results
            .snapshot()
            .relays
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>()
            == set([relay_of("h"), relay_of("r")])
    })
    .await;

    router
        .destinations
        .set(vec![destination(relay_of("s"))])
        .unwrap();
    let (added_relay, mut added_connection) = connect(&mut net.control).await;
    assert_eq!(added_relay, relay_of("s"));
    req(written(&mut added_connection).await);

    wait_for(|| {
        results
            .snapshot()
            .relays
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>()
            == set([relay_of("h"), relay_of("r"), relay_of("s")])
    })
    .await;
}

#[tokio::test]
async fn an_empty_live_set_opens_no_req() {
    let mut net = network(BTreeMap::new());
    let liked = Value::new(BTreeSet::<EventId>::new());
    let _feed = net
        .subscriptions
        .subscribe(
            Request::new([LiveFilter::from(Filter::new()).ids(liked.live())]),
            ResolvedScope::from(Scope {
                sources: Sources {
                    on_relays: Some(set([relay_of("f")])),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(200), net.control.connects.recv())
            .await
            .is_err(),
        "a relay was asked for nothing"
    );
}

async fn wait_for(mut check: impl FnMut() -> bool) {
    tokio::time::timeout(BOUND, async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("condition never held");
}

/// Waits on the results' own wake, never a polling sleep, until `check` holds.
async fn wait_on_changes(
    results: &fava_live::Live<fava_subscriptions::Results>,
    mut check: impl FnMut() -> bool,
) {
    let mut changes = results.changes();
    while !check() {
        tokio::time::timeout(BOUND, changes.changed())
            .await
            .expect("no result change arrived")
            .unwrap();
    }
}

fn r_shows_eose(results: &fava_live::Live<fava_subscriptions::Results>) -> bool {
    results
        .snapshot()
        .relays
        .get(&relay_of("r"))
        .is_some_and(|reply| reply.eosed)
}

#[tokio::test]
async fn a_relays_eose_is_for_the_request_the_results_show() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("r")),
            (bob.public_key(), relay_of("r")),
        ]
        .into(),
    );
    let bob_note = at(&bob, Kind::TextNote, 1, "bob's note", vec![]);
    accept(&net.events, bob_note.clone(), Source::Local);

    let authors = Value::new(set([alice.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
        )
        .unwrap();
    let results = notes.live();

    let (_, mut connection) = connect(&mut net.control).await;
    let (alice_sub, _) = req(written(&mut connection).await);
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: alice_sub,
        }))
        .await
        .unwrap();
    wait_on_changes(&results, || r_shows_eose(&results)).await;

    authors.set(set([bob.public_key()])).unwrap();
    // Intentionally no `.await` between changing the request and this read.
    let snapshot = results.snapshot();
    assert_eq!(
        snapshot.events.keys().copied().collect::<BTreeSet<_>>(),
        set([bob_note.id]),
        "the current results must already show Bob's cached note"
    );
    assert!(
        !snapshot
            .relays
            .get(&relay_of("r"))
            .is_some_and(|reply| reply.eosed),
        "R must show no EOSE: its EOSE was for the request the results no longer reflect"
    );

    let (bob_sub, filters) = written_req(&mut connection).await;
    assert_eq!(filters[0].authors, Some(set([bob.public_key()])));
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: bob_sub,
        }))
        .await
        .unwrap();
    wait_on_changes(&results, || r_shows_eose(&results)).await;

    assert_eq!(added(next(&mut notes).await), bob_note.id);
    assert_eq!(relay_added(next(&mut notes).await, &relay_of("r")), filters);
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("r")));
}

#[tokio::test]
async fn a_reader_started_after_eose_yields_it() {
    let alice = Keys::generate();
    let mut net = network([(alice.public_key(), relay_of("r"))].into());
    let mut notes = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
        )
        .unwrap();
    let results = notes.live();

    let (_, mut connection) = connect(&mut net.control).await;
    let (sub, filters) = req(written(&mut connection).await);
    let note = at(&alice, Kind::TextNote, 1, "hi", vec![]);
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: sub.clone(),
            event: note.clone(),
        }))
        .await
        .unwrap();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: sub.clone(),
        }))
        .await
        .unwrap();
    wait_on_changes(&results, || r_shows_eose(&results)).await;

    // Reading starts only after the live results show the relay's EOSE.
    assert_eq!(added(next(&mut notes).await), note.id);
    assert_eq!(relay_added(next(&mut notes).await, &relay_of("r")), filters);
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("r")));

    let second = at(&alice, Kind::TextNote, 2, "second", vec![]);
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: sub,
            event: second.clone(),
        }))
        .await
        .unwrap();
    assert_eq!(added(next(&mut notes).await), second.id);
}

async fn send(connection: &ChannelConnection, frame: InboundFrame) {
    connection.incoming.send(Ok(frame)).await.unwrap();
}

#[tokio::test]
async fn a_kept_req_is_neither_released_nor_reported_again() {
    let (alice, bob, carol) = (Keys::generate(), Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("a")),
            (bob.public_key(), relay_of("b")),
            (carol.public_key(), relay_of("c")),
        ]
        .into(),
    );
    let authors = Value::new(set([alice.public_key(), bob.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
        )
        .unwrap();
    let (mut on_a, mut on_b) = (None, None);
    for _ in 0..2 {
        let (relay, mut connection) = connect(&mut net.control).await;
        req(written(&mut connection).await);
        if relay == relay_of("a") {
            on_a = Some(connection);
        } else {
            on_b = Some(connection);
        }
    }
    let (mut on_a, mut on_b) = (on_a.unwrap(), on_b.unwrap());
    let mut initial = BTreeSet::new();
    for _ in 0..2 {
        match next(&mut notes).await {
            Item::RelayAdded { relay, .. } => initial.insert(relay),
            other => panic!("unexpected {other:?}"),
        };
    }
    assert_eq!(initial, set([relay_of("a"), relay_of("b")]));

    authors
        .set(set([alice.public_key(), carol.public_key()]))
        .unwrap();
    let (relay, mut on_c) = connect(&mut net.control).await;
    assert_eq!(relay, relay_of("c"));
    let held_c_at = std::time::Instant::now();
    req(written(&mut on_c).await);
    assert!(
        matches!(next(&mut notes).await, Item::RelayAdded { relay, .. } if relay == relay_of("c"))
    );
    assert_eq!(next(&mut notes).await, Item::RelayRemoved(relay_of("b")));
    // No waiting period between holding c's REQ and releasing b's: the
    // released REQ's connection closes at once, not after a handoff grace.
    tokio::time::timeout(BOUND, &mut on_b.closed)
        .await
        .expect("the released relay stayed connected")
        .ok();
    assert!(
        held_c_at.elapsed() < Duration::from_millis(15),
        "released after {:?}",
        held_c_at.elapsed()
    );
    quiet(&mut notes).await;
    if let Ok(Some(write)) =
        tokio::time::timeout(Duration::from_millis(200), on_a.writes.recv()).await
    {
        panic!("the kept REQ on a was touched: {:?}", write.frame);
    }
}

#[tokio::test]
async fn diff_items_match_what_changed_on_the_relays() {
    let alice = Keys::generate();
    let mut net = network([(alice.public_key(), relay_of("a"))].into());
    let mut notes = net
        .subscriptions
        .subscribe_default(Request::new([
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
            Filter::new()
                .kind(Kind::Metadata)
                .author(alice.public_key())
                .limit(20),
        ]))
        .unwrap();
    let (_, mut connection) = connect(&mut net.control).await;
    let mut subs = Vec::new();
    for _ in 0..2 {
        subs.push(req(written(&mut connection).await).0);
    }
    match next(&mut notes).await {
        Item::RelayAdded { relay, filters } => {
            assert_eq!(relay, relay_of("a"));
            assert_eq!(filters.len(), 2, "one addition carries both filters");
        }
        other => panic!("unexpected {other:?}"),
    }
    for sub in subs {
        send(
            &connection,
            InboundFrame::Closed {
                subscription_id: sub,
                message: "restricted: no".into(),
            },
        )
        .await;
    }
    for _ in 0..2 {
        assert_eq!(
            next(&mut notes).await,
            Item::Closed {
                relay: relay_of("a"),
                message: "restricted: no".into()
            }
        );
    }
    quiet(&mut notes).await;
}

#[tokio::test]
async fn a_relay_reentering_eose_yields_it_again() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("r")),
            (bob.public_key(), relay_of("r")),
        ]
        .into(),
    );
    let authors = Value::new(set([alice.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
        )
        .unwrap();
    let (_, mut first) = connect(&mut net.control).await;
    let (first_id, _) = req(written(&mut first).await);
    relay_added(next(&mut notes).await, &relay_of("r"));
    send(
        &first,
        InboundFrame::Eose {
            subscription_id: first_id,
        },
    )
    .await;
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("r")));

    first
        .incoming
        .send(Err(TransportError::new("controlled disconnect")))
        .await
        .unwrap();
    let (_, mut second) = connect(&mut net.control).await;
    let (second_id, _) = req(written(&mut second).await);
    send(
        &second,
        InboundFrame::Eose {
            subscription_id: second_id,
        },
    )
    .await;
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("r")));
}

#[tokio::test]
async fn a_relay_whose_filters_change_yields_no_relay_item() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("r")),
            (bob.public_key(), relay_of("r")),
        ]
        .into(),
    );
    let authors = Value::new(set([alice.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
        )
        .unwrap();
    let (_, mut connection) = connect(&mut net.control).await;
    let (first_id, _) = req(written(&mut connection).await);
    relay_added(next(&mut notes).await, &relay_of("r"));
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: first_id,
        },
    )
    .await;
    assert_eq!(next(&mut notes).await, Item::Eose(relay_of("r")));

    authors
        .set(set([alice.public_key(), bob.public_key()]))
        .unwrap();
    // The route may settle in steps; answer every REQ written meanwhile.
    let results = notes.live();
    tokio::time::timeout(BOUND, async {
        loop {
            let (id, _) = written_req(&mut connection).await;
            send(
                &connection,
                InboundFrame::Eose {
                    subscription_id: id,
                },
            )
            .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            if results.snapshot().relays[&relay_of("r")].filters[0]
                .authors
                .as_ref()
                .is_some_and(|authors| authors.contains(&bob.public_key()))
                && results.snapshot().eose
            {
                break;
            }
        }
    })
    .await
    .expect("the changed request never settled");
    while let Ok(item) = tokio::time::timeout(Duration::from_millis(100), notes.next()).await {
        assert!(
            !matches!(item, Some(Item::RelayAdded { .. } | Item::RelayRemoved(_))),
            "r stayed asked: {item:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn eose_follows_every_event_the_relay_sent_before_it() {
    let alice = Keys::generate();
    let mut net = network([(alice.public_key(), relay_of("a"))].into());
    let mut notes = net
        .subscriptions
        .subscribe_default(
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
        )
        .unwrap();
    // Concurrent reads run `sync` between the relay's events and its EOSE,
    // so EOSE becomes readable while the event level is still advancing.
    let results = notes.live();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hammer = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let _ = results.snapshot();
                std::thread::yield_now();
            }
        })
    };
    let (_, mut connection) = connect(&mut net.control).await;
    let (sub, _) = req(written(&mut connection).await);
    relay_added(next(&mut notes).await, &relay_of("a"));
    let mut ids = BTreeSet::new();
    for time in 1..=300 {
        let note = at(&alice, Kind::TextNote, time, "n", vec![]);
        ids.insert(note.id);
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: note,
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    let mut seen = BTreeSet::new();
    loop {
        match next(&mut notes).await {
            Item::Event(record) => {
                seen.insert(record.event().id);
            }
            Item::Eose(relay) => {
                assert_eq!(relay, relay_of("a"));
                break;
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    stop.store(true, Ordering::Relaxed);
    hammer.join().unwrap();
    assert_eq!(seen, ids, "every event precedes Eose");
}

#[tokio::test]
async fn a_released_req_cannot_affect_results_when_its_relay_answers() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let mut net = network(
        [
            (alice.public_key(), relay_of("a")),
            (bob.public_key(), relay_of("b")),
        ]
        .into(),
    );
    // A second holder keeps relay a's connection open, so the relay can
    // still answer the released REQ.
    let _keep_a_connected = net
        .subscriptions
        .subscribe(
            Request::new([Filter::new().kind(Kind::Metadata)]),
            on_relays(set([relay_of("a")])),
        )
        .unwrap();
    let authors = Value::new(set([alice.public_key()]));
    let mut notes = net
        .subscriptions
        .subscribe_default(
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
        )
        .unwrap();
    let results = notes.live();
    let (_, mut on_a) = connect(&mut net.control).await;
    let mut old_id = None;
    for _ in 0..2 {
        let (id, filters) = req(written(&mut on_a).await);
        if filters[0].kinds == Some(set([Kind::TextNote])) {
            old_id = Some(id);
        }
    }
    let old_id = old_id.expect("the routed REQ was written");
    relay_added(next(&mut notes).await, &relay_of("a"));
    authors.set(set([bob.public_key()])).unwrap();
    let (_, mut on_b) = connect(&mut net.control).await;
    req(written(&mut on_b).await);
    relay_added(next(&mut notes).await, &relay_of("b"));
    assert_eq!(next(&mut notes).await, Item::RelayRemoved(relay_of("a")));
    on_a.incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: old_id.clone(),
        }))
        .await
        .unwrap();
    on_a.incoming
        .send(Ok(InboundFrame::Closed {
            subscription_id: old_id,
            message: "late".into(),
        }))
        .await
        .unwrap();
    quiet(&mut notes).await;
    let current = results.snapshot();
    assert_eq!(
        current.relays.keys().cloned().collect::<Vec<_>>(),
        vec![relay_of("b")]
    );
    assert_eq!(current.relays[&relay_of("b")].status, RelayStatus::Active);
    assert!(!current.relays[&relay_of("b")].eosed);
    assert!(!current.eose);
}
