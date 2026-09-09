use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock, RelayUrl};
use fava_queries::Query;
use fava_relays::{
    BoxFuture, DocumentResult, EventAcceptance, EventAcceptor, Relays, Transport, TransportError,
    TransportSession,
};
use fava_simple_groups::{
    GroupId, GroupPin, GroupReference, GroupUser, METADATA, MetadataEdit, SimpleGroup, apply,
    create_group, create_invite, delete_event, delete_group, edit_metadata, join_request,
    leave_request, put_users, remove_users, saved_by, state_of, update_pin_list,
};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};
use serde_json::json;

#[derive(Clone)]
struct RelayAuthors {
    keys: Arc<RwLock<BTreeMap<RelayUrl, nostr::prelude::PublicKey>>>,
    subscriptions: Subscriptions<MemoryEventStore, ManualClock>,
}

impl RelayAuthors {
    fn set(&self, relay: RelayUrl, key: nostr::prelude::PublicKey) {
        self.keys.write().unwrap().insert(relay.clone(), key);
        self.subscriptions.refresh_relay_document(&relay);
    }
}

struct RelayDocuments {
    keys: Arc<RwLock<BTreeMap<RelayUrl, nostr::prelude::PublicKey>>>,
}

impl Transport for RelayDocuments {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(std::future::pending())
    }

    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>> {
        let key = self.keys.read().unwrap().get(&relay).copied();
        Box::pin(async move {
            Ok(match key {
                Some(key) => DocumentResult::Present(json!({ "self": key.to_hex() })),
                None => DocumentResult::Missing,
            })
        })
    }
}

struct AcceptEvents;

impl EventAcceptor for AcceptEvents {
    fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
        Box::pin(async { EventAcceptance::Accepted })
    }
}

fn relay(value: &str) -> RelayUrl {
    RelayUrl::parse(value).unwrap()
}
fn group(id: &str, host: RelayUrl) -> SimpleGroup {
    SimpleGroup::new(GroupId::new(id).unwrap(), host)
}
fn signed(keys: &Keys, builder: EventBuilder) -> nostr::prelude::Event {
    builder.finalize(keys).unwrap()
}
fn fixture() -> (
    Events<MemoryEventStore, ManualClock>,
    Accounts,
    Subscriptions<MemoryEventStore, ManualClock>,
    RelayAuthors,
    Keys,
) {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(1)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let me = Keys::generate();
    accounts.add_account(me.public_key()).unwrap();
    accounts.select_account(me.public_key()).unwrap();
    let keys = Arc::new(RwLock::new(BTreeMap::new()));
    let relays = Relays::new(
        Arc::new(RelayDocuments {
            keys: Arc::clone(&keys),
        }),
        Arc::new(AcceptEvents),
    );
    let subscriptions =
        Subscriptions::with_accounts_and_relays(events.clone(), accounts.clone(), relays);
    let authorities = RelayAuthors {
        keys,
        subscriptions: subscriptions.clone(),
    };
    (events, accounts, subscriptions, authorities, me)
}

fn saved_groups(
    events: &Events<MemoryEventStore, ManualClock>,
    me: &Keys,
    groups: &[SimpleGroup],
) -> Query<SimpleGroup> {
    let builder = groups.iter().fold(
        EventBuilder::new(Kind::Custom(10009), ""),
        |builder, group| {
            builder.tag(Tag::parse(["group", group.id.as_str(), group.relay.as_str()]).unwrap())
        },
    );
    events.accept(signed(me, builder), None).unwrap();
    saved_by(Query::fixed(me.public_key()))
}

#[tokio::test]
async fn equal_ids_at_different_relays_remain_two_groups() {
    let (events, _, subscriptions, authorities, me) = fixture();
    let r1 = relay("wss://one.example");
    let r2 = relay("wss://two.example");
    let groups = [group("same", r1.clone()), group("same", r2.clone())];
    let values = saved_groups(&events, &me, &groups);
    let host1 = Keys::generate();
    let host2 = Keys::generate();
    authorities.set(r1.clone(), host1.public_key());
    authorities.set(r2.clone(), host2.public_key());
    for (group, host) in groups.iter().zip([host1, host2]) {
        events
            .accept(
                signed(
                    &host,
                    EventBuilder::new(METADATA, "")
                        .tag(Tag::parse(["d", group.id.as_str()]).unwrap()),
                ),
                Some(group.relay.clone()),
            )
            .unwrap();
    }
    let state = subscriptions.subscribe(state_of(values)).unwrap();
    let mut live = state.live();
    tokio::time::timeout(Duration::from_secs(1), async {
        while live.snapshot().accepted().values().len() != 2 {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(state.snapshot().accepted().values().len(), 2);
    assert_ne!(
        state.snapshot().accepted().values()[0].value().group.relay,
        state.snapshot().accepted().values()[1].value().group.relay
    );
}

#[tokio::test]
async fn foreign_state_never_becomes_authoritative() {
    let (events, _, subscriptions, authorities, me) = fixture();
    let host = relay("wss://host.example");
    let group = group("raw", host.clone());
    let values = saved_groups(&events, &me, &[group]);
    authorities.set(host.clone(), Keys::generate().public_key());
    let foreign = Keys::generate();
    let foreign = signed(
        &foreign,
        EventBuilder::new(METADATA, "").tag(Tag::parse(["d", "raw"]).unwrap()),
    );
    events.accept(foreign, Some(host)).unwrap();
    let state = subscriptions.subscribe(state_of(values)).unwrap();
    assert!(state.snapshot().accepted().values().is_empty());
}

#[tokio::test]
async fn late_or_changed_nip11_key_reevaluates_accepted_events() {
    let (events, _, subscriptions, authorities, me) = fixture();
    let host = relay("wss://host.example");
    let group = group("late", host.clone());
    let values = saved_groups(&events, &me, &[group]);
    let first = Keys::generate();
    let second = Keys::generate();
    events
        .accept(
            signed(
                &first,
                EventBuilder::new(METADATA, "").tag(Tag::parse(["d", "late"]).unwrap()),
            ),
            Some(host.clone()),
        )
        .unwrap();
    let state = subscriptions.subscribe(state_of(values)).unwrap();
    assert!(state.snapshot().accepted().values().is_empty());
    let mut live = state.live();
    authorities.set(host.clone(), first.public_key());
    assert!(
        tokio::time::timeout(Duration::from_secs(1), live.changed())
            .await
            .unwrap()
            .is_ok()
    );
    assert_eq!(state.snapshot().accepted().values().len(), 1);
    authorities.set(host, second.public_key());
    assert!(
        tokio::time::timeout(Duration::from_secs(1), live.changed())
            .await
            .unwrap()
            .is_ok()
    );
    assert!(state.snapshot().accepted().values().is_empty());
}

#[test]
fn reference_builders_and_publication_application_remain_authorless() {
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
    let input = fava_publications::PublicationInput::builder(
        EventBuilder::new(Kind::TextNote, "hello"),
        fava_publications::WriteRelays::to([]),
    );
    let applied = apply(&group, input).unwrap();
    assert!(
        matches!(applied.write_relays(), fava_publications::WriteRelays::To(relays) if relays.contains(&host))
    );
    let fava_publications::EventInput::Builder(builder) = applied.event() else {
        panic!("application must remain authorless")
    };
    assert!(
        builder
            .tags
            .iter()
            .any(|tag| tag.as_slice() == ["h", "builders"])
    );

    let twice_applied = apply(&group, applied).unwrap();
    let fava_publications::EventInput::Builder(builder) = twice_applied.event() else {
        panic!("repeated application must remain authorless")
    };
    assert_eq!(
        builder
            .tags
            .iter()
            .filter(|tag| tag.as_slice() == ["h", "builders"])
            .count(),
        1,
        "repeated group application must not duplicate its h tag"
    );
}
