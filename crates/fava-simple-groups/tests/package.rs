use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, ResolvedScope};
use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use fava_event_model::{Source, SystemClock};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_live::{Live, Value};
use fava_publications::{MemoryPublicationStore, Publications, PublishError};
use fava_relay::{
    BoxFuture, Decline, DocumentResult, InboundFrame, OutboundFrame, Transport, TransportError,
    TransportSession, TransportWriter,
};
use fava_simple_groups::{
    GroupId, GroupPin, GroupReference, GroupUser, METADATA, MetadataEdit, SimpleGroup,
    SimpleGroupState, apply, create_group, create_invite, delete_event, delete_group,
    edit_metadata, join_request, leave_request, put_users, remove_users, saved_by,
    scope as group_scope, state_of, update_pin_list,
};
use nostr::prelude::{
    Event, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Signature, Tag,
    UnsignedEvent,
};
use serde_json::json;
use tokio::sync::mpsc;

type App = Fava<MemoryPublicationStore>;
type Incoming = mpsc::Sender<Result<InboundFrame, TransportError>>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

/// Relays that accept every write and serve the NIP-11 `self` key the test
/// sets. Dropping their connections makes them reconnect and fetch again.
#[derive(Clone, Default)]
struct Hosts {
    keys: Arc<Mutex<BTreeMap<RelayUrl, PublicKey>>>,
    connections: Arc<Mutex<Vec<Incoming>>>,
}

impl Hosts {
    fn set(&self, relay: &RelayUrl, key: PublicKey) {
        self.keys.lock().unwrap().insert(relay.clone(), key);
    }

    fn drop_connections(&self) {
        self.connections.lock().unwrap().clear();
    }
}

struct Accepting;

struct Offline(Keys);

impl Signer for Offline {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Unavailable
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("offline"))
    }
}

impl TransportWriter for Accepting {
    fn write(&self, _: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        Box::pin(async { Ok(()) })
    }
    fn close(&self) -> BoxFuture<()> {
        Box::pin(async {})
    }
}

impl Transport for Hosts {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let (incoming, receiver) = mpsc::channel(16);
        self.connections.lock().unwrap().push(incoming);
        Box::pin(async move {
            Ok(TransportSession {
                writer: Arc::new(Accepting),
                incoming: receiver,
            })
        })
    }

    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>> {
        let key = self.keys.lock().unwrap().get(&relay).copied();
        Box::pin(async move {
            Ok(match key {
                Some(key) => DocumentResult::Present(json!({ "self": key.to_hex() })),
                None => DocumentResult::Missing,
            })
        })
    }
}

fn relay(value: &str) -> RelayUrl {
    RelayUrl::parse(value).unwrap()
}
fn group(id: &str, host: RelayUrl) -> SimpleGroup {
    SimpleGroup::new(GroupId::new(id).unwrap(), host)
}
fn signed(keys: &Keys, builder: EventBuilder) -> Event {
    builder.finalize(keys).unwrap()
}
fn fixture() -> (App, Events, Hosts, Keys) {
    let path = std::env::temp_dir().join(format!(
        "fava-simple-groups-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let events =
        Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap());
    let accounts = Accounts::new();
    let me = Keys::generate();
    accounts.add_account(me.public_key()).unwrap();
    accounts.select_account(me.public_key()).unwrap();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let hosts = Hosts::default();
    let fava = Fava::with_transport_and_authentication(
        accounts,
        events.clone(),
        publications,
        Arc::new(hosts.clone()),
        Arc::new(Decline),
    );
    (fava, events, hosts, me)
}

fn accept(events: &Events, event: Event, source: Source) {
    events
        .accept([event], source)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
}

fn save(events: &Events, me: &Keys, groups: &[SimpleGroup]) {
    let builder = groups.iter().fold(
        EventBuilder::new(Kind::Custom(10009), ""),
        |builder, group| {
            builder.tag(Tag::parse(["group", group.id.as_str(), group.relay.as_str()]).unwrap())
        },
    );
    accept(events, signed(me, builder), Source::Local);
}

fn metadata(host: &Keys, id: &str, name: &str) -> Event {
    signed(
        host,
        EventBuilder::new(METADATA, "")
            .tag(Tag::parse(["d", id]).unwrap())
            .tag(Tag::parse(["name", name]).unwrap()),
    )
}

async fn until(states: &Live<Vec<SimpleGroupState>>, check: impl Fn(&[SimpleGroupState]) -> bool) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while !check(&states.snapshot()) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the group state did not reach the expected value");
}

fn name(state: &SimpleGroupState) -> Option<&str> {
    state
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.value.name.as_deref())
}

#[tokio::test]
async fn equal_ids_at_different_relays_remain_two_groups_with_their_own_state() {
    let (fava, events, hosts, me) = fixture();
    let r1 = relay("wss://one.example");
    let r2 = relay("wss://two.example");
    let groups = [group("same", r1.clone()), group("same", r2.clone())];
    save(&events, &me, &groups);
    let (host1, host2) = (Keys::generate(), Keys::generate());
    hosts.set(&r1, host1.public_key());
    hosts.set(&r2, host2.public_key());
    accept(
        &events,
        metadata(&host1, "same", "on one"),
        Source::Relay(r1.clone()),
    );
    accept(
        &events,
        metadata(&host2, "same", "on two"),
        Source::Relay(r2.clone()),
    );

    let saved = saved_by(&fava, Live::fixed(BTreeSet::from([me.public_key()]))).unwrap();
    assert_eq!(*saved.snapshot(), BTreeSet::from(groups.clone()));
    let states = state_of(&fava, saved.snapshot().as_ref().clone()).unwrap();
    until(&states, |states| states.len() == 2).await;
    let by_host: BTreeMap<RelayUrl, Option<String>> = states
        .snapshot()
        .iter()
        .map(|state| (state.group.relay.clone(), name(state).map(str::to_owned)))
        .collect();
    assert_eq!(
        by_host,
        BTreeMap::from([
            (r1, Some("on one".to_owned())),
            (r2, Some("on two".to_owned())),
        ]),
        "each host's state comes only from that host's key"
    );
    fava.shutdown().await;
}

#[tokio::test]
async fn saved_groups_keep_following_their_live_author_input() {
    let (fava, events, _, first) = fixture();
    let second = Keys::generate();
    let first_group = group("first", relay("wss://first.example"));
    let second_group = group("second", relay("wss://second.example"));
    save(&events, &first, std::slice::from_ref(&first_group));
    save(&events, &second, std::slice::from_ref(&second_group));
    let authors = Value::new(BTreeSet::from([first.public_key()]));
    let saved = saved_by(&fava, authors.live()).unwrap();
    assert_eq!(*saved.snapshot(), BTreeSet::from([first_group]));

    authors.set(BTreeSet::from([second.public_key()])).unwrap();
    assert_eq!(*saved.snapshot(), BTreeSet::from([second_group]));
    fava.shutdown().await;
}

#[tokio::test]
async fn later_mutation_of_the_caller_group_set_does_not_retarget_state() {
    let (fava, events, hosts, _) = fixture();
    let (first_host, second_host) = (relay("wss://first.example"), relay("wss://second.example"));
    let (first_key, second_key) = (Keys::generate(), Keys::generate());
    hosts.set(&first_host, first_key.public_key());
    hosts.set(&second_host, second_key.public_key());
    accept(
        &events,
        metadata(&first_key, "first", "first"),
        Source::Relay(first_host.clone()),
    );
    accept(
        &events,
        metadata(&second_key, "second", "second"),
        Source::Relay(second_host.clone()),
    );
    let first_group = group("first", first_host);
    let second_group = group("second", second_host);
    let mut selected = BTreeSet::from([first_group.clone()]);
    let states = state_of(&fava, selected.clone()).unwrap();
    until(&states, |states| states.len() == 1).await;

    selected.insert(second_group);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(states.snapshot()[0].group, first_group);
    assert_eq!(states.snapshot().len(), 1);
    fava.shutdown().await;
}

#[tokio::test]
async fn foreign_state_never_becomes_authoritative() {
    let (fava, events, hosts, _) = fixture();
    let host = relay("wss://host.example");
    hosts.set(&host, Keys::generate().public_key());
    accept(
        &events,
        metadata(&Keys::generate(), "raw", "forged"),
        Source::Relay(host.clone()),
    );
    let states = state_of(&fava, BTreeSet::from([group("raw", host)])).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(states.snapshot().is_empty());
    fava.shutdown().await;
}

#[tokio::test]
async fn queued_local_state_is_authoritative_without_an_accepted_origin() {
    let (fava, _events, hosts, me) = fixture();
    fava.accounts()
        .add_signer(Arc::new(Offline(me.clone())))
        .unwrap();
    let host = relay("wss://host.example");
    hosts.set(&host, me.public_key());
    let group = group("queued", host);
    let states = state_of(&fava, BTreeSet::from([group.clone()])).unwrap();

    let publication = fava
        .scoped(group_scope([&group]))
        .unwrap()
        .publish(
            EventBuilder::new(METADATA, "")
                .tag(Tag::parse(["d", group.id.as_str()]).unwrap())
                .tag(Tag::parse(["name", "queued locally"]).unwrap()),
        )
        .unwrap();

    assert_eq!(
        publication.current().unwrap().event().sig,
        Signature::from_byte_array([0; 64])
    );
    until(&states, |states| {
        states.first().and_then(name) == Some("queued locally")
    })
    .await;
    assert_eq!(
        states.snapshot()[0].metadata.as_ref().unwrap().event.sig,
        Signature::from_byte_array([0; 64])
    );
    fava.shutdown().await;
}

#[tokio::test]
async fn the_hosts_key_change_switches_whose_events_count() {
    let (fava, events, hosts, _) = fixture();
    let host = relay("wss://host.example");
    let (first, second) = (Keys::generate(), Keys::generate());
    accept(
        &events,
        metadata(&first, "late", "by the first key"),
        Source::Relay(host.clone()),
    );
    accept(
        &events,
        metadata(&second, "late", "by the second key"),
        Source::Relay(host.clone()),
    );
    let states = state_of(&fava, BTreeSet::from([group("late", host.clone())])).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        states.snapshot().is_empty(),
        "no key yet, no authoritative state"
    );

    hosts.set(&host, first.public_key());
    hosts.drop_connections();
    until(&states, |states| {
        states.first().and_then(name) == Some("by the first key")
    })
    .await;

    hosts.set(&host, second.public_key());
    hosts.drop_connections();
    until(&states, |states| {
        states.first().and_then(name) == Some("by the second key")
    })
    .await;
    fava.shutdown().await;
}

#[tokio::test]
async fn reference_builders_and_publication_application_remain_authorless() {
    let host = relay("wss://host.example");
    let group = group("builders", host.clone());
    let key = Keys::generate();
    let reference = GroupReference {
        group: group.clone(),
        relay_key: key.public_key(),
        invite_code: Some("a code".into()),
    };
    assert_eq!(
        GroupReference::decode(&reference.encode().unwrap()).unwrap(),
        reference
    );
    let event = signed(&key, EventBuilder::new(Kind::TextNote, "pin"));
    let builders = vec![
        put_users(&group, [GroupUser::new(key.public_key(), ["member"])]),
        remove_users(&group, [key.public_key()]),
        edit_metadata(&group, MetadataEdit::default()),
        delete_event(&group, event.id),
        create_group(&group),
        delete_group(&group),
        create_invite(&group, "code"),
        update_pin_list(&group, [GroupPin::Event(event.id)]),
        join_request(&group, "please", Some("code")),
        leave_request(&group, "bye"),
    ];
    assert_eq!(
        builders
            .iter()
            .map(|builder| builder.kind.as_u16())
            .collect::<Vec<_>>(),
        vec![9000, 9001, 9002, 9005, 9007, 9008, 9009, 9010, 9021, 9022]
    );
    assert!(builders.iter().all(|builder| {
        builder
            .tags
            .iter()
            .any(|tag| tag.as_slice() == ["h", "builders"])
    }));
    let builder = apply(&group, EventBuilder::new(Kind::TextNote, "hello"));
    assert!(
        builder
            .tags
            .iter()
            .any(|tag| tag.as_slice() == ["h", "builders"])
    );

    let twice_applied = apply(&group, builder.clone());
    assert_eq!(
        twice_applied
            .tags
            .iter()
            .filter(|tag| tag.as_slice() == ["h", "builders"])
            .count(),
        1,
        "repeated group application must not duplicate its h tag"
    );

    let second_host = relay("wss://second-host.example");
    let second = SimpleGroup::new(GroupId::new("second").unwrap(), second_host.clone());
    let mut resolved = ResolvedScope::default();
    resolved.apply(&group_scope([&group, &second])).unwrap();
    assert_eq!(
        resolved.on_relays(),
        &BTreeSet::from([host.clone(), second_host])
    );
    assert!(!resolved.routing());

    let mut empty = ResolvedScope::default();
    empty
        .apply(&group_scope(std::iter::empty::<&SimpleGroup>()))
        .unwrap();
    assert!(empty.on_relays().is_empty());
    assert!(!empty.routing());

    let (fava, _events, _hosts, me) = fixture();
    let before = fava.publications().current().publications().count();
    assert!(matches!(
        fava.scoped(group_scope(std::iter::empty::<&SimpleGroup>()))
            .unwrap()
            .publish(
                EventBuilder::new(Kind::TextNote, "no group")
                    .finalize(&me)
                    .unwrap()
            ),
        Err(PublishError::NoDeliveryPath { .. })
    ));
    assert_eq!(fava.publications().current().publications().count(), before);

    let publication = fava
        .scoped(group_scope([&group]))
        .unwrap()
        .publish(builder.finalize(&me).unwrap())
        .unwrap();
    assert_eq!(
        publication
            .current()
            .unwrap()
            .destinations()
            .cloned()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([host])
    );
    fava.shutdown().await;
}
