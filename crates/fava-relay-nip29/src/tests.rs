use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as _;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{CacheError, EventCache, EventStore, StoreBackend};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{
    ClientMessage, Coordinate, Event, EventId, FilterSnapshot, KIND_AUTH, PublicKey, RelayMessage,
    SingleLetterTag, Tag, Timestamp, decode_relay_message, encode_client_message,
};
use fava_relay_server::{AuthConfig, ConnectionContext, RelayPolicy, WriteDecision};
use fava_signer::{Signer, SignerError, SignerFuture};
use fava_signer_local::LocalSigner;
use fava_simple_groups::{SimpleGroupAdmins, SimpleGroupMembers, SimpleGroupMetadata};
use fava_test_support::TestAccount;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::codec::{
    build_39000_tags, build_39001_tags, build_39002_tags, build_39003_tags, build_39005_tags,
    decode_39001, decode_39002, decode_39003, decode_39005, id_prefix, parse_action,
    parse_metadata_tags, parse_previous_prefixes,
};
use crate::kinds::*;
use crate::state::Nip29State;
use crate::*;

fn conn_ctx(authed: impl IntoIterator<Item = PublicKey>) -> ConnectionContext {
    ConnectionContext {
        id: 1,
        peer_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 40000),
        challenge: Some("challenge".into()),
        authenticated_pubkeys: authed.into_iter().collect(),
    }
}

async fn sign_as(account: &TestAccount, kind: u16, created_at: u64, tags: Vec<Tag>) -> Event {
    account
        .sign(
            EventBuilder::new()
                .kind(kind)
                .created_at(Timestamp::from_secs(created_at))
                .add_tags(tags)
                .finalize(account.public_key())
                .unwrap(),
        )
        .await
}

#[test]
fn group_id_and_invite_code_validation() {
    assert!(GroupId::new("").is_err());
    assert!(InviteCode::new("").is_err());

    let gid: GroupId = " id:as supplied ".parse().unwrap();
    assert_eq!(gid.as_str(), " id:as supplied ");
    assert_eq!(&*gid, " id:as supplied ");
    assert_eq!(gid.to_string(), " id:as supplied ");
    assert_eq!(gid.into_string(), " id:as supplied ");

    let code: InviteCode = "welcome-2026".parse().unwrap();
    assert_eq!(code.as_str(), "welcome-2026");
    assert_eq!(code.as_ref(), "welcome-2026");
    assert_eq!(code.into_string(), "welcome-2026");
}

#[test]
fn nip29_error_manual_std_traits() {
    let storage_err = Nip29Error::from(CacheError("disk full".into()));
    assert_eq!(storage_err.to_string(), "storage error: disk full");
    assert_eq!(
        storage_err.source().map(ToString::to_string).as_deref(),
        Some("disk full")
    );

    let cfg_err = Nip29Error::InvalidConfig("bad role".into());
    assert_eq!(cfg_err.to_string(), "invalid configuration: bad role");
    assert!(cfg_err.source().is_none());
}

#[test]
fn builder_validates_default_and_creator_roles() {
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());

    let empty_default =
        Nip29Relay::builder(Arc::clone(&store), Arc::clone(&signer) as Arc<dyn Signer>)
            .default_roles([RoleDefinition::new("", None::<&str>)])
            .build();
    assert!(matches!(empty_default, Err(Nip29Error::InvalidConfig(_))));

    let empty_creator =
        Nip29Relay::builder(Arc::clone(&store), Arc::clone(&signer) as Arc<dyn Signer>)
            .creator_roles([""])
            .build();
    assert!(matches!(empty_creator, Err(Nip29Error::InvalidConfig(_))));

    let unknown_creator =
        Nip29Relay::builder(Arc::clone(&store), Arc::clone(&signer) as Arc<dyn Signer>)
            .default_roles([RoleDefinition::new("admin", Some("Admin"))])
            .creator_roles(["owner"])
            .build();
    assert!(matches!(unknown_creator, Err(Nip29Error::InvalidConfig(_))));

    let custom_ok = Nip29Relay::builder(store, signer)
        .default_roles([
            RoleDefinition::new("owner", Some("Group owner")),
            RoleDefinition::new("helper", None::<&str>),
        ])
        .creator_roles(["owner"])
        .build();
    assert!(custom_ok.is_ok());
}

#[tokio::test]
async fn codec_parses_9000_roles_and_9010_relay_hints_and_9009_invites() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob").public_key();
    let target_id = EventId::from_byte_array([0x11; 32]);
    let coord = Coordinate::new(30023, bob).identifier("post");

    // 9000: strips empty role cells and deduplicates preserving order.
    let put = sign_as(
        &alice,
        KIND_GROUP_PUT_USER,
        100,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom(
                "p",
                [
                    bob.to_hex(),
                    "".into(),
                    "moderator".into(),
                    "".into(),
                    "admin".into(),
                    "moderator".into(),
                ],
            ),
        ],
    )
    .await;
    assert_eq!(
        parse_action(&put, "pizza").unwrap(),
        Nip29Action::PutUser {
            group_id: "pizza".into(),
            targets: vec![PutUserTarget {
                pubkey: bob,
                roles: vec!["moderator".into(), "admin".into()],
            }],
        }
    );

    // 9010: reads tag.content() (index 1) even when relay hints occupy index 2.
    let pins = sign_as(
        &alice,
        KIND_GROUP_UPDATE_PIN_LIST,
        101,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("e", [target_id.to_hex(), "wss://hint.example".into()]),
            Tag::custom("a", [coord.to_string(), "wss://hint.example".into()]),
        ],
    )
    .await;
    assert_eq!(
        parse_action(&pins, "pizza").unwrap(),
        Nip29Action::UpdatePinList {
            group_id: "pizza".into(),
            pins: vec![PinTarget::Event(target_id), PinTarget::Coordinate(coord)],
        }
    );

    // 9009: rejects malformed expiration and multiple distinct code tags, allows identical duplicates.
    let dup_same_code = sign_as(
        &alice,
        KIND_GROUP_CREATE_INVITE,
        102,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("code", ["welcome"]),
            Tag::custom("code", ["welcome"]),
            Tag::custom("expiration", ["2000"]),
        ],
    )
    .await;
    assert_eq!(
        parse_action(&dup_same_code, "pizza").unwrap(),
        Nip29Action::CreateInvite {
            group_id: "pizza".into(),
            code: "welcome".into(),
            expires_at: Some(Timestamp::from_secs(2000)),
        }
    );

    let two_codes = sign_as(
        &alice,
        KIND_GROUP_CREATE_INVITE,
        102,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("code", ["a"]),
            Tag::custom("code", ["b"]),
        ],
    )
    .await;
    assert!(
        parse_action(&two_codes, "pizza")
            .unwrap_err()
            .starts_with("invalid:")
    );

    let bad_exp = sign_as(
        &alice,
        KIND_GROUP_CREATE_INVITE,
        102,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("code", ["a"]),
            Tag::custom("expiration", ["not-a-timestamp"]),
        ],
    )
    .await;
    assert!(
        parse_action(&bad_exp, "pizza")
            .unwrap_err()
            .starts_with("invalid:")
    );
}

#[test]
fn codec_9002_metadata_edge_cases_and_39000_interop() {
    let tags = vec![
        Tag::custom("d", ["drop-d"]),
        Tag::custom("h", ["drop-h"]),
        Tag::custom("previous", ["deadbeef"]),
        Tag::custom("expiration", ["9999"]),
        Tag::custom("public", [] as [&str; 0]),
        Tag::custom("open", [] as [&str; 0]),
        Tag::custom("name", [] as [&str; 0]),
        Tag::custom("picture", [] as [&str; 0]),
        Tag::custom("banner", [] as [&str; 0]),
        Tag::custom("about", [] as [&str; 0]),
        Tag::custom("parent", [] as [&str; 0]),
        Tag::custom("child", [] as [&str; 0]),
        Tag::custom("name", ["Pizza"]),
        Tag::custom("child", ["sub-a"]),
        Tag::custom("child", ["sub-b"]),
        Tag::custom("supported_kinds", [] as [&str; 0]),
        Tag::custom("x", ["keep-me"]),
    ];
    let meta = parse_metadata_tags(&tags, true).unwrap();
    assert_eq!(meta.name.as_deref(), Some("Pizza"));
    assert_eq!(meta.picture, None);
    assert_eq!(meta.banner, None);
    assert_eq!(meta.about, None);
    assert_eq!(meta.parent, None);
    assert!(!meta.private);
    assert!(!meta.closed);
    assert_eq!(meta.children, vec!["sub-a", "sub-b"]);
    assert_eq!(meta.supported_kinds, Some(vec![]));
    assert_eq!(meta.extra_tags, vec![Tag::custom("x", ["keep-me"])]);

    // Contradictory flags and non-u16 supported_kinds rejected.
    let bad_priv = vec![
        Tag::custom("private", [] as [&str; 0]),
        Tag::custom("public", [] as [&str; 0]),
    ];
    assert!(
        parse_metadata_tags(&bad_priv, true)
            .unwrap_err()
            .starts_with("invalid:")
    );

    let bad_closed = vec![
        Tag::custom("closed", [] as [&str; 0]),
        Tag::custom("open", [] as [&str; 0]),
    ];
    assert!(
        parse_metadata_tags(&bad_closed, true)
            .unwrap_err()
            .starts_with("invalid:")
    );

    let bad_kinds = vec![Tag::custom("supported_kinds", ["9", "not_u16"])];
    assert!(
        parse_metadata_tags(&bad_kinds, true)
            .unwrap_err()
            .starts_with("invalid:")
    );

    // Interop check against fava_simple_groups decoders.
    let signer = LocalSigner::generate();
    let relay_pk = signer.public_key();
    let mut members = BTreeMap::new();
    members.insert(relay_pk, vec!["admin".into()]);
    let ev_39000 = EventBuilder::new()
        .kind(KIND_GROUP_METADATA)
        .add_tags(build_39000_tags("pizza", &meta))
        .finalize(relay_pk)
        .unwrap();
    let decoded_sg = SimpleGroupMetadata::from_event(&ev_39000).unwrap();
    assert_eq!(decoded_sg.id, "pizza");
    assert_eq!(decoded_sg.name.as_deref(), Some("Pizza"));
    assert_eq!(decoded_sg.supported_kinds, Some(vec![]));
    assert_eq!(decoded_sg.children, vec!["sub-a", "sub-b"]);

    let ev_39001 = EventBuilder::new()
        .kind(KIND_GROUP_ADMINS)
        .add_tags(build_39001_tags("pizza", &members))
        .finalize(relay_pk)
        .unwrap();
    let sg_admins = SimpleGroupAdmins::from_event(&ev_39001).unwrap();
    assert_eq!(sg_admins.admins.len(), 1);
    assert_eq!(sg_admins.admins[0].roles, vec!["admin"]);
    assert_eq!(
        decode_39001(&ev_39001),
        vec![(relay_pk, vec!["admin".into()])]
    );

    let ev_39002 = EventBuilder::new()
        .kind(KIND_GROUP_MEMBERS)
        .add_tags(build_39002_tags("pizza", &members))
        .finalize(relay_pk)
        .unwrap();
    let sg_members = SimpleGroupMembers::from_event(&ev_39002).unwrap();
    assert_eq!(sg_members.members, vec![relay_pk]);
    assert_eq!(decode_39002(&ev_39002), vec![relay_pk]);

    let roles = vec![
        RoleDefinition::new("admin", Some("Admin")),
        RoleDefinition::new("guest", None::<&str>),
    ];
    let ev_39003 = EventBuilder::new()
        .kind(KIND_GROUP_ROLES)
        .add_tags(build_39003_tags("pizza", &roles))
        .finalize(relay_pk)
        .unwrap();
    assert_eq!(decode_39003(&ev_39003), roles);

    let pins = vec![PinTarget::Event(EventId::from_byte_array([0x22; 32]))];
    let ev_39005 = EventBuilder::new()
        .kind(KIND_GROUP_PINS)
        .add_tags(build_39005_tags("pizza", &pins))
        .finalize(relay_pk)
        .unwrap();
    assert_eq!(decode_39005(&ev_39005), pins);
}

#[tokio::test]
async fn default_authorizer_enforces_roles_and_moderator_cannot_remove_admin() {
    let admin = TestAccount::new("admin").public_key();
    let moderator = TestAccount::new("mod").public_key();
    let member = TestAccount::new("member").public_key();
    let outsider = TestAccount::new("outsider").public_key();

    let mut members = BTreeMap::new();
    members.insert(admin, vec!["admin".into()]);
    members.insert(moderator, vec!["moderator".into()]);
    members.insert(member, vec![]);

    let snapshot = GroupSnapshot {
        id: "pizza".into(),
        metadata: GroupMetadata::default(),
        roles: vec![
            RoleDefinition::new("admin", None::<&str>),
            RoleDefinition::new("moderator", None::<&str>),
        ],
        members,
        pins: vec![],
        active_invites: BTreeSet::new(),
    };

    let dummy_event = sign_as(
        &TestAccount::new("mod"),
        KIND_GROUP_REMOVE_USER,
        100,
        vec![],
    )
    .await;
    let ctx = conn_ctx([]);

    let mod_remove_member = Nip29Action::RemoveUser {
        group_id: "pizza".into(),
        pubkeys: vec![member],
    };
    assert_eq!(
        DefaultAuthorizer.allow_action(&ActionContext {
            group: Some(&snapshot),
            actor: moderator,
            actor_roles: &["moderator".into()],
            actor_is_member: true,
            action: &mod_remove_member,
            event: &dummy_event,
            connection: &ctx,
        }),
        WriteDecision::Accept
    );

    let mod_remove_admin = Nip29Action::RemoveUser {
        group_id: "pizza".into(),
        pubkeys: vec![admin],
    };
    assert!(matches!(
        DefaultAuthorizer.allow_action(&ActionContext {
            group: Some(&snapshot),
            actor: moderator,
            actor_roles: &["moderator".into()],
            actor_is_member: true,
            action: &mod_remove_admin,
            event: &dummy_event,
            connection: &ctx,
        }),
        WriteDecision::Reject(r) if r.starts_with("restricted:")
    ));

    let leave = Nip29Action::LeaveRequest {
        group_id: "pizza".into(),
    };
    assert!(matches!(
        DefaultAuthorizer.allow_action(&ActionContext {
            group: Some(&snapshot),
            actor: outsider,
            actor_roles: &[],
            actor_is_member: false,
            action: &leave,
            event: &dummy_event,
            connection: &ctx,
        }),
        WriteDecision::Reject(r) if r == "restricted: not a member of group"
    ));
}

#[tokio::test]
async fn previous_tag_parsing_and_active_invite_expiry() {
    let alice = TestAccount::new("alice");
    let empty_prev = sign_as(
        &alice,
        1,
        100,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [] as [&str; 0]),
        ],
    )
    .await;
    assert!(
        parse_previous_prefixes(&empty_prev)
            .unwrap_err()
            .starts_with("invalid:")
    );

    let short_prev = sign_as(
        &alice,
        1,
        100,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", ["abcd"]),
        ],
    )
    .await;
    assert!(
        parse_previous_prefixes(&short_prev)
            .unwrap_err()
            .starts_with("invalid:")
    );

    let valid_prev = sign_as(
        &alice,
        1,
        100,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", ["deadbeef", "CAFEBABE"]),
        ],
    )
    .await;
    assert_eq!(
        parse_previous_prefixes(&valid_prev).unwrap(),
        vec![[0xde, 0xad, 0xbe, 0xef], [0xca, 0xfe, 0xba, 0xbe]]
    );

    let now = Timestamp::from_secs(1_000);
    let active = crate::state::InviteEntry {
        code: "boundary".into(),
        expires_at: Some(now),
    };
    let expired = crate::state::InviteEntry {
        code: "old".into(),
        expires_at: Some(Timestamp::from_secs(999)),
    };
    assert!(active.is_active_at(now));
    assert!(!expired.is_active_at(now));
}

#[tokio::test]
async fn failing_signer_aborts_on_stored_without_mutating_state() {
    struct FailingSigner(PublicKey);
    impl Signer for FailingSigner {
        fn public_key(&self) -> PublicKey {
            self.0
        }
        fn signature(&self, _event: &Event) -> SignerFuture<fava_primitives::Signature> {
            Box::pin(async { Err(SignerError::new("hardware token disconnected")) })
        }
    }

    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let relay_pk = LocalSigner::generate().public_key();
    let nip29 = Nip29Relay::builder(store, Arc::new(FailingSigner(relay_pk)))
        .build()
        .unwrap();

    let alice = TestAccount::new("alice");
    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        100,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    let ctx = conn_ctx([]);
    assert_eq!(nip29.on_write(&ctx, &create).await, WriteDecision::Accept);
    let err = nip29.on_stored(&ctx, &create).await.unwrap_err();
    assert!(err.starts_with("error:"), "unexpected error: {err}");
    assert!(nip29.group("pizza").is_none());
}

#[tokio::test]
async fn sqlite_startup_reconstruction_bypasses_500_row_default_limit() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("nip29.sqlite");
    let backend = SqliteStoreBackend::open(&db_path).unwrap();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
    let signer = Arc::new(LocalSigner::generate());
    let relay_pk = signer.public_key();
    let alice = TestAccount::new("alice");

    // Seed 520 groups (exceeding DEFAULT_QUERY_LIMIT = 500) directly into store.
    for i in 0..520_u64 {
        let gid = format!("g-{i:04}");
        let mut meta_ev = EventBuilder::new()
            .kind(KIND_GROUP_METADATA)
            .created_at(Timestamp::from_secs(1000 + i))
            .add_tags(build_39000_tags(&gid, &GroupMetadata::default()))
            .finalize(relay_pk)
            .unwrap();
        meta_ev.sig = Some(signer.signature(&meta_ev).await.unwrap());
        store.write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(meta_ev),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        });

        let mut members = BTreeMap::new();
        members.insert(alice.public_key(), vec!["admin".into()]);
        let mut adm_ev = EventBuilder::new()
            .kind(KIND_GROUP_ADMINS)
            .created_at(Timestamp::from_secs(1000 + i))
            .add_tags(build_39001_tags(&gid, &members))
            .finalize(relay_pk)
            .unwrap();
        adm_ev.sig = Some(signer.signature(&adm_ev).await.unwrap());
        store.write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(adm_ev),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        });
    }
    store.flush();

    let default_roles = vec![RoleDefinition::new("admin", Some("Admin"))];
    let loaded = Nip29State::load_from_store(
        store.as_ref(),
        relay_pk,
        &default_roles,
        PreviousTagPolicy::Ignore,
    )
    .unwrap();
    assert_eq!(loaded.groups.len(), 520);
    assert!(loaded.groups.contains_key("g-0000"));
    assert!(loaded.groups.contains_key("g-0519"));
}

#[derive(Debug)]
struct FaultErr(&'static str);

impl fmt::Display for FaultErr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for FaultErr {}

#[derive(Clone)]
struct RecordingFaultBackend {
    inner: MemoryStoreBackend,
    writes: Arc<StdMutex<Vec<EventChange>>>,
    fail_39000_latest: Arc<AtomicBool>,
}

impl RecordingFaultBackend {
    fn new() -> Self {
        Self {
            inner: MemoryStoreBackend::unbounded(),
            writes: Arc::new(StdMutex::new(Vec::new())),
            fail_39000_latest: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl StoreBackend for RecordingFaultBackend {
    type Error = FaultErr;

    fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
        self.writes.lock().unwrap().push(change.clone());
        self.inner.write(change).map_err(|never| match never {})
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        self.inner
            .stop(stopped, unmark)
            .map_err(|never| match never {})
    }

    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        self.inner.read(filters).map_err(|never| match never {})
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        if self.fail_39000_latest.load(Ordering::SeqCst) && coordinate.kind == KIND_GROUP_METADATA {
            return Err(FaultErr("injected 39000 latest error"));
        }
        self.inner
            .latest(coordinate)
            .map_err(|never| match never {})
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.inner
            .is_deleted(id, author)
            .map_err(|never| match never {})
    }

    fn count(&self) -> Result<u64, Self::Error> {
        self.inner.count().map_err(|never| match never {})
    }
}

type WsClient = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn send_event(ws: &mut WsClient, event: &Event) -> (bool, String) {
    let frame = encode_client_message(&ClientMessage::Event(event.clone())).unwrap();
    ws.send(Message::Text(frame.into())).await.unwrap();
    loop {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            panic!("expected OK");
        };
        if let Some(RelayMessage::Ok {
            event_id,
            accepted,
            message,
        }) = decode_relay_message(txt.as_str()).unwrap()
            && event_id == event.id
        {
            return (accepted, message);
        }
    }
}

async fn authenticate_ws(ws: &mut WsClient, account: &TestAccount, relay_url: &str) {
    let challenge = loop {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            panic!("expected AUTH challenge");
        };
        if let Some(RelayMessage::Auth { challenge }) = decode_relay_message(txt.as_str()).unwrap()
        {
            break challenge;
        }
    };
    let auth_ev = account
        .sign(
            EventBuilder::new()
                .kind(KIND_AUTH)
                .created_at(Timestamp::now())
                .add_tags([
                    Tag::custom("challenge", [challenge]),
                    Tag::custom("relay", [relay_url]),
                ])
                .finalize(account.public_key())
                .unwrap(),
        )
        .await;
    let frame = encode_client_message(&ClientMessage::Auth(auth_ev.clone())).unwrap();
    ws.send(Message::Text(frame.into())).await.unwrap();
    loop {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            panic!("expected AUTH OK");
        };
        if let Some(RelayMessage::Ok {
            event_id,
            accepted,
            message,
        }) = decode_relay_message(txt.as_str()).unwrap()
            && event_id == auth_ev.id
        {
            assert!(accepted, "auth failed: {message}");
            break;
        }
    }
}

async fn query_sub(ws: &mut WsClient, sub_id: &str, filters: Vec<FilterSnapshot>) -> Vec<Event> {
    let req = encode_client_message(&ClientMessage::Req {
        subscription_id: sub_id.to_owned(),
        filters,
    })
    .unwrap();
    ws.send(Message::Text(req.into())).await.unwrap();
    let mut out = Vec::new();
    loop {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            panic!("expected EOSE");
        };
        match decode_relay_message(txt.as_str()).unwrap() {
            Some(RelayMessage::Event {
                subscription_id,
                event,
            }) if subscription_id == sub_id => out.push(event),
            Some(RelayMessage::Eose { subscription_id }) if subscription_id == sub_id => {
                return out;
            }
            Some(RelayMessage::Closed {
                subscription_id,
                message,
            }) if subscription_id == sub_id => {
                panic!("unexpected CLOSED for {sub_id}: {message}");
            }
            _ => {}
        }
    }
}

#[tokio::test]
async fn single_write_atomicity_and_storage_error_on_emitted_39000_aborts_9002() {
    let alice = TestAccount::new("alice");
    let backend = RecordingFaultBackend::new();
    let writes = Arc::clone(&backend.writes);
    let fail_39000 = Arc::clone(&backend.fail_39000_latest);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
    let signer = Arc::new(LocalSigner::generate());
    let nip29 = Nip29Relay::builder(Arc::clone(&store), signer)
        .build()
        .unwrap();
    let handle = nip29
        .relay_server()
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();

    let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
    let (mut watcher, _) = connect_async(handle.url().as_str()).await.unwrap();
    let watch_req = encode_client_message(&ClientMessage::Req {
        subscription_id: "watch".into(),
        filters: vec![FilterSnapshot::new().kinds([KIND_GROUP_EDIT_METADATA, KIND_GROUP_METADATA])],
    })
    .unwrap();
    watcher.send(Message::Text(watch_req.into())).await.unwrap();
    loop {
        let Some(Ok(Message::Text(txt))) = watcher.next().await else {
            panic!("expected EOSE");
        };
        if matches!(
            decode_relay_message(txt.as_str()).unwrap(),
            Some(RelayMessage::Eose { .. })
        ) {
            break;
        }
    }

    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &create).await, (true, String::new()));

    let note = sign_as(&alice, 9, 1001, vec![Tag::custom("h", ["pizza"])]).await;
    assert_eq!(send_event(&mut ws, &note).await, (true, String::new()));
    store.flush();
    writes.lock().unwrap().clear();

    // 9005 without pin change commits trigger + delete_ids + mark_deleted in one EventChange.
    let del_ev = sign_as(
        &alice,
        KIND_GROUP_DELETE_EVENT,
        1002,
        vec![Tag::custom("h", ["pizza"]), Tag::event(note.id)],
    )
    .await;
    assert_eq!(send_event(&mut ws, &del_ev).await, (true, String::new()));
    store.flush();
    {
        let recorded = writes.lock().unwrap();
        assert_eq!(
            recorded.len(),
            1,
            "9005 must commit in a single store.write"
        );
        assert_eq!(
            recorded[0].event.as_ref().map(EventWithRelays::id),
            Some(del_ev.id)
        );
        assert_eq!(recorded[0].deletes, vec![note.id]);
        assert_eq!(
            recorded[0].mark_deleted,
            vec![DeletionTarget::Id {
                id: note.id,
                author: alice.public_key(),
            }]
        );
    }

    // Drain watcher's initial 39000 from 9007 before testing 9002 abort.
    loop {
        let got = tokio::time::timeout(Duration::from_millis(50), watcher.next()).await;
        if got.is_err() {
            break;
        }
    }

    // Inject StorageError on emitted 39000 during 9002: 9002 must abort before committing or broadcasting.
    writes.lock().unwrap().clear();
    fail_39000.store(true, Ordering::SeqCst);
    let edit = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1003,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("name", ["Corrupted"]),
        ],
    )
    .await;
    let (accepted, msg) = send_event(&mut ws, &edit).await;
    assert!(!accepted);
    assert!(msg.starts_with("error:"), "expected error:, got {msg}");
    fail_39000.store(false, Ordering::SeqCst);

    let leaked = tokio::time::timeout(Duration::from_millis(80), watcher.next()).await;
    assert!(leaked.is_err(), "aborted 9002/39000 must not broadcast");
    store.flush();
    assert!(
        writes.lock().unwrap().is_empty(),
        "aborted 9002 must not write"
    );
    assert!(
        store
            .query(&[FilterSnapshot::new().id(edit.id)], None)
            .unwrap()
            .is_empty()
    );
    let stored_39000 = store
        .query(
            &[FilterSnapshot::new()
                .author(nip29.relay_pubkey())
                .kind(KIND_GROUP_METADATA)
                .identifier("pizza")],
            None,
        )
        .unwrap();
    assert_eq!(stored_39000.len(), 1);
    assert_eq!(
        parse_metadata_tags(&stored_39000[0].event.tags, false)
            .unwrap()
            .name,
        None
    );

    // 9008 deletes group state + invites in a single EventChange.
    writes.lock().unwrap().clear();
    let del_group = sign_as(
        &alice,
        KIND_GROUP_DELETE_GROUP,
        1004,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &del_group).await, (true, String::new()));
    store.flush();
    {
        let recorded = writes.lock().unwrap();
        assert_eq!(
            recorded.len(),
            1,
            "9008 must commit in a single store.write"
        );
        assert_eq!(
            recorded[0].event.as_ref().map(EventWithRelays::id),
            Some(del_group.id)
        );
        assert_eq!(recorded[0].deletes.len(), 4); // 39000..=39003
    }

    drop(ws);
    drop(watcher);
    handle.shutdown().await;
}

#[tokio::test]
async fn load_from_store_hardening_orphans_39004_latest_watermark_and_9008_prefixes() {
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let relay_pk = signer.public_key();
    let alice = TestAccount::new("alice");

    let write_signed = |ev: Event| {
        store.write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(ev),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        });
    };
    let relay_sign = |kind: u16, ts: u64, tags: Vec<Tag>| {
        let signer = Arc::clone(&signer);
        async move {
            let mut ev = EventBuilder::new()
                .kind(kind)
                .created_at(Timestamp::from_secs(ts))
                .add_tags(tags)
                .finalize(relay_pk)
                .unwrap();
            ev.sig = Some(signer.signature(&ev).await.unwrap());
            ev
        }
    };

    // Orphan 39001 without 39000, and standalone 39004 without 39000.
    let mut members = BTreeMap::new();
    members.insert(alice.public_key(), vec!["admin".into()]);
    write_signed(relay_sign(KIND_GROUP_ADMINS, 100, build_39001_tags("orphan", &members)).await);
    write_signed(
        relay_sign(
            KIND_GROUP_PARTICIPANTS,
            200,
            vec![Tag::identifier("av-only")],
        )
        .await,
    );

    // Valid group with 39000/39001 at ts=100, a high-timestamp 39004 (must be ignored),
    // and an absent deleted 39005 coordinate leaving latest=500 & deleted_before=700.
    write_signed(
        relay_sign(
            KIND_GROUP_METADATA,
            100,
            build_39000_tags("valid", &GroupMetadata::default()),
        )
        .await,
    );
    write_signed(relay_sign(KIND_GROUP_ADMINS, 100, build_39001_tags("valid", &members)).await);
    let ev_39004 = relay_sign(
        KIND_GROUP_PARTICIPANTS,
        9999,
        vec![Tag::identifier("valid"), Tag::custom("h", ["valid"])],
    )
    .await;
    write_signed(ev_39004.clone());

    let ev_39005 = relay_sign(
        KIND_GROUP_PINS,
        500,
        build_39005_tags(
            "valid",
            &[PinTarget::Event(EventId::from_byte_array([0xaa; 32]))],
        ),
    )
    .await;
    write_signed(ev_39005.clone());
    store.write(&EventChange {
        deletes: vec![ev_39005.id],
        mark_deleted: vec![DeletionTarget::Coordinate {
            coordinate: Coordinate::new(KIND_GROUP_PINS, relay_pk).identifier("valid"),
            before: Timestamp::from_secs(700),
        }],
        ..Default::default()
    });

    // Also test a group where 39005 was removed without deleted_before (only latest.created_at = 650).
    write_signed(
        relay_sign(
            KIND_GROUP_METADATA,
            100,
            build_39000_tags("latest-only", &GroupMetadata::default()),
        )
        .await,
    );
    let ev_39005_latest =
        relay_sign(KIND_GROUP_PINS, 650, build_39005_tags("latest-only", &[])).await;
    write_signed(ev_39005_latest.clone());
    store.write(&EventChange {
        deletes: vec![ev_39005_latest.id],
        ..Default::default()
    });

    // A normal #h event and a stale 9008 tagging "valid".
    let chat_ev = sign_as(&alice, 9, 101, vec![Tag::custom("h", ["valid"])]).await;
    let del_9008 = sign_as(
        &alice,
        KIND_GROUP_DELETE_GROUP,
        102,
        vec![Tag::custom("h", ["valid"])],
    )
    .await;
    write_signed(chat_ev.clone());
    write_signed(del_9008.clone());
    store.flush();

    let default_roles = vec![RoleDefinition::new("admin", Some("Admin"))];
    let loaded = Nip29State::load_from_store(
        store.as_ref(),
        relay_pk,
        &default_roles,
        PreviousTagPolicy::Require,
    )
    .unwrap();

    assert!(!loaded.groups.contains_key("orphan"));
    assert!(!loaded.groups.contains_key("av-only"));

    let valid = &loaded.groups["valid"];
    assert_eq!(valid.last_emitted_at, Timestamp::from_secs(700));
    assert!(valid.known_prefixes.contains(&id_prefix(&chat_ev.id)));
    assert!(!valid.known_prefixes.contains(&id_prefix(&del_9008.id)));
    assert!(!valid.known_prefixes.contains(&id_prefix(&ev_39004.id)));

    let latest_only = &loaded.groups["latest-only"];
    assert_eq!(latest_only.last_emitted_at, Timestamp::from_secs(650));
}

#[tokio::test]
async fn deleted_hidden_private_group_recreated_as_public_does_not_leak_9008_or_prefix_after_restart()
 {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("phoenix.sqlite");
    let store: Arc<dyn EventCache> =
        Arc::new(EventStore::new(SqliteStoreBackend::open(&db_path).unwrap()));
    let signer = Arc::new(LocalSigner::generate());
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");

    let nip29 = Nip29Relay::builder(Arc::clone(&store), Arc::clone(&signer) as Arc<dyn Signer>)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let handle = nip29
        .relay_server()
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();

    let c1 = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["phoenix"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &c1).await, (true, String::new()));

    let c1_prev = c1.id.to_hex()[..8].to_owned();
    let hide = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1001,
        vec![
            Tag::custom("h", ["phoenix"]),
            Tag::custom("previous", [&c1_prev]),
            Tag::custom("hidden", [] as [&str; 0]),
            Tag::custom("private", [] as [&str; 0]),
        ],
    )
    .await;
    assert_eq!(send_event(&mut ws, &hide).await, (true, String::new()));

    let del_ev = sign_as(
        &alice,
        KIND_GROUP_DELETE_GROUP,
        1002,
        vec![
            Tag::custom("h", ["phoenix"]),
            Tag::custom("previous", [&c1_prev]),
        ],
    )
    .await;
    assert_eq!(send_event(&mut ws, &del_ev).await, (true, String::new()));

    let c2 = sign_as(
        &bob,
        KIND_GROUP_CREATE_GROUP,
        1003,
        vec![Tag::custom("h", ["phoenix"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &c2).await, (true, String::new()));

    drop(ws);
    handle.shutdown().await;

    // Restart from the same SQLite database.
    let store2: Arc<dyn EventCache> =
        Arc::new(EventStore::new(SqliteStoreBackend::open(&db_path).unwrap()));
    let nip29_2 = Nip29Relay::builder(store2, signer)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let handle2 = nip29_2
        .relay_server()
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let (mut ws2, _) = connect_async(handle2.url().as_str()).await.unwrap();

    // Querying #h or id for the old 9008 must return zero events.
    let h_letter = SingleLetterTag::from_char('h').unwrap();
    let by_h = query_sub(
        &mut ws2,
        "q-h",
        vec![
            FilterSnapshot::new()
                .kind(KIND_GROUP_DELETE_GROUP)
                .custom_tag(h_letter, "phoenix"),
        ],
    )
    .await;
    assert!(by_h.is_empty(), "old 9008 leaked via #h query");
    let by_id = query_sub(&mut ws2, "q-id", vec![FilterSnapshot::new().id(del_ev.id)]).await;
    assert!(by_id.is_empty(), "old 9008 leaked via id query");

    // Previous tag referencing the old 9008 prefix must be rejected.
    let del_prev = del_ev.id.to_hex()[..8].to_owned();
    let forged_prev = sign_as(
        &bob,
        9,
        1004,
        vec![
            Tag::custom("h", ["phoenix"]),
            Tag::custom("previous", [&del_prev]),
        ],
    )
    .await;
    let (accepted, msg) = send_event(&mut ws2, &forged_prev).await;
    assert!(!accepted);
    assert!(
        msg.starts_with("invalid:"),
        "expected invalid: for old 9008 previous prefix, got {msg}"
    );

    // Legitimate prefix from the recreated 9007 still works.
    let c2_prev = c2.id.to_hex()[..8].to_owned();
    let good_note = sign_as(
        &bob,
        9,
        1005,
        vec![
            Tag::custom("h", ["phoenix"]),
            Tag::custom("previous", [&c2_prev]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws2, &good_note).await,
        (true, String::new())
    );

    drop(ws2);
    handle2.shutdown().await;
}

#[tokio::test]
async fn multi_h_events_are_isolated_on_9005_and_9008() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let carol = TestAccount::new("carol");

    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let nip29 = Nip29Relay::builder(Arc::clone(&store), signer)
        .build()
        .unwrap();
    let handle = nip29
        .relay_server()
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let url = handle.url().to_string();

    let (mut ws_alice, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_alice, &alice, &url).await;
    let (mut ws_bob, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_bob, &bob, &url).await;
    let (mut ws_carol, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_carol, &carol, &url).await;

    // Create alpha (alice admin), beta (private, bob admin), gamma (private, carol admin).
    let c_alpha = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        2000,
        vec![Tag::custom("h", ["alpha"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &c_alpha).await,
        (true, String::new())
    );
    let c_beta = sign_as(
        &bob,
        KIND_GROUP_CREATE_GROUP,
        2000,
        vec![Tag::custom("h", ["beta"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &c_beta).await,
        (true, String::new())
    );
    let priv_beta = sign_as(
        &bob,
        KIND_GROUP_EDIT_METADATA,
        2000,
        vec![
            Tag::custom("h", ["beta"]),
            Tag::custom("private", [] as [&str; 0]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &priv_beta).await,
        (true, String::new())
    );
    let c_gamma = sign_as(
        &carol,
        KIND_GROUP_CREATE_GROUP,
        2000,
        vec![Tag::custom("h", ["gamma"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_carol, &c_gamma).await,
        (true, String::new())
    );
    let priv_gamma = sign_as(
        &carol,
        KIND_GROUP_EDIT_METADATA,
        2000,
        vec![
            Tag::custom("h", ["gamma"]),
            Tag::custom("private", [] as [&str; 0]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_carol, &priv_gamma).await,
        (true, String::new())
    );

    // Shared note across alpha and beta, pinned in both; shared note across gamma and beta.
    let shared_ab = sign_as(
        &bob,
        9,
        2001,
        vec![Tag::custom("h", ["alpha"]), Tag::custom("h", ["beta"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &shared_ab).await,
        (true, String::new())
    );
    let pin_alpha = sign_as(
        &alice,
        KIND_GROUP_UPDATE_PIN_LIST,
        2002,
        vec![Tag::custom("h", ["alpha"]), Tag::event(shared_ab.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &pin_alpha).await,
        (true, String::new())
    );
    let pin_beta = sign_as(
        &bob,
        KIND_GROUP_UPDATE_PIN_LIST,
        2002,
        vec![Tag::custom("h", ["beta"]), Tag::event(shared_ab.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &pin_beta).await,
        (true, String::new())
    );

    let shared_gb = sign_as(
        &carol,
        9,
        2003,
        vec![Tag::custom("h", ["gamma"]), Tag::custom("h", ["beta"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_carol, &shared_gb).await,
        (true, String::new())
    );
    let gamma_only = sign_as(&carol, 9, 2003, vec![Tag::custom("h", ["gamma"])]).await;
    assert_eq!(
        send_event(&mut ws_carol, &gamma_only).await,
        (true, String::new())
    );

    // Alice (admin of alpha only, not beta) cannot 9005-delete shared_ab.
    let unauth_del = sign_as(
        &alice,
        KIND_GROUP_DELETE_EVENT,
        2004,
        vec![Tag::custom("h", ["alpha"]), Tag::event(shared_ab.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &unauth_del).await,
        (false, "restricted: insufficient group permissions".into())
    );
    assert_eq!(nip29.group("alpha").unwrap().pins.len(), 1);
    assert_eq!(nip29.group("beta").unwrap().pins.len(), 1);

    // Carol 9008-deleting gamma deletes gamma_only, but preserves shared_gb for active beta.
    let del_gamma = sign_as(
        &carol,
        KIND_GROUP_DELETE_GROUP,
        2005,
        vec![Tag::custom("h", ["gamma"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_carol, &del_gamma).await,
        (true, String::new())
    );
    store.flush();
    assert!(nip29.group("gamma").is_none());
    assert!(
        store
            .query(&[FilterSnapshot::new().id(gamma_only.id)], None)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .is_deleted(&gamma_only.id, &carol.public_key())
            .unwrap()
    );
    assert!(
        !store
            .is_deleted(&shared_gb.id, &carol.public_key())
            .unwrap()
    );
    let stored_shared_gb = store
        .query(&[FilterSnapshot::new().id(shared_gb.id)], None)
        .unwrap();
    assert_eq!(stored_shared_gb.len(), 1);
    assert_eq!(stored_shared_gb[0].id(), shared_gb.id);

    // Promote alice to admin in beta; record prior 39005 created_at in both groups.
    let prev_39005_alpha = store
        .query(
            &[FilterSnapshot::new()
                .author(nip29.relay_pubkey())
                .kind(KIND_GROUP_PINS)
                .identifier("alpha")],
            None,
        )
        .unwrap()[0]
        .event
        .created_at;
    let prev_39005_beta = store
        .query(
            &[FilterSnapshot::new()
                .author(nip29.relay_pubkey())
                .kind(KIND_GROUP_PINS)
                .identifier("beta")],
            None,
        )
        .unwrap()[0]
        .event
        .created_at;

    let promote = sign_as(
        &bob,
        KIND_GROUP_PUT_USER,
        2006,
        vec![
            Tag::custom("h", ["beta"]),
            Tag::custom("p", [alice.public_key().to_hex(), "admin".into()]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &promote).await,
        (true, String::new())
    );

    let auth_del = sign_as(
        &alice,
        KIND_GROUP_DELETE_EVENT,
        2007,
        vec![Tag::custom("h", ["alpha"]), Tag::event(shared_ab.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &auth_del).await,
        (true, String::new())
    );
    store.flush();

    assert!(nip29.group("alpha").unwrap().pins.is_empty());
    assert!(nip29.group("beta").unwrap().pins.is_empty());
    assert!(
        store
            .query(&[FilterSnapshot::new().id(shared_ab.id)], None)
            .unwrap()
            .is_empty()
    );
    let new_39005_alpha = store
        .query(
            &[FilterSnapshot::new()
                .author(nip29.relay_pubkey())
                .kind(KIND_GROUP_PINS)
                .identifier("alpha")],
            None,
        )
        .unwrap();
    let new_39005_beta = store
        .query(
            &[FilterSnapshot::new()
                .author(nip29.relay_pubkey())
                .kind(KIND_GROUP_PINS)
                .identifier("beta")],
            None,
        )
        .unwrap();
    assert_eq!(decode_39005(&new_39005_alpha[0].event), Vec::new());
    assert_eq!(decode_39005(&new_39005_beta[0].event), Vec::new());
    assert!(new_39005_alpha[0].event.created_at > prev_39005_alpha);
    assert!(new_39005_beta[0].event.created_at > prev_39005_beta);

    // Once gamma is already deleted, 9008-deleting beta deletes shared_gb cleanly.
    let del_beta = sign_as(
        &bob,
        KIND_GROUP_DELETE_GROUP,
        2008,
        vec![Tag::custom("h", ["beta"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &del_beta).await,
        (true, String::new())
    );
    store.flush();
    assert!(
        store
            .is_deleted(&shared_gb.id, &carol.public_key())
            .unwrap()
    );
    assert!(
        store
            .query(&[FilterSnapshot::new().id(shared_gb.id)], None)
            .unwrap()
            .is_empty()
    );

    drop(ws_alice);
    drop(ws_bob);
    drop(ws_carol);
    handle.shutdown().await;
}

#[tokio::test]
async fn pre_auth_duplicate_shortcut_does_not_leak_ordinary_or_9009_while_state_transitions_retry()
{
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let carol = TestAccount::new("carol");

    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let nip29 = Nip29Relay::builder(store, signer).build().unwrap();
    let handle = nip29
        .relay_server()
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let url = handle.url().to_string();

    let (mut ws_alice, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_alice, &alice, &url).await;
    let (mut ws_bob, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_bob, &bob, &url).await;
    let (mut ws_carol, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_carol, &carol, &url).await;
    let (mut ws_unauth, _) = connect_async(&url).await.unwrap();

    // Create stealth group, make it hidden + private + restricted, add bob as admin.
    let ev_9007 = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        3000,
        vec![Tag::custom("h", ["stealth"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ev_9007).await,
        (true, String::new())
    );

    let hide = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        3001,
        vec![
            Tag::custom("h", ["stealth"]),
            Tag::custom("hidden", [] as [&str; 0]),
            Tag::custom("private", [] as [&str; 0]),
            Tag::custom("restricted", [] as [&str; 0]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &hide).await,
        (true, String::new())
    );

    let add_bob = sign_as(
        &alice,
        KIND_GROUP_PUT_USER,
        3002,
        vec![
            Tag::custom("h", ["stealth"]),
            Tag::custom("p", [bob.public_key().to_hex(), "admin".into()]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &add_bob).await,
        (true, String::new())
    );

    // Bob creates an ordinary #h note and a 9009 invite, then Alice kicks Bob.
    let bob_note = sign_as(&bob, 9, 3003, vec![Tag::custom("h", ["stealth"])]).await;
    assert_eq!(
        send_event(&mut ws_bob, &bob_note).await,
        (true, String::new())
    );
    let bob_inv = sign_as(
        &bob,
        KIND_GROUP_CREATE_INVITE,
        3004,
        vec![Tag::custom("h", ["stealth"]), Tag::custom("code", ["vip"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &bob_inv).await,
        (true, String::new())
    );

    let kick_bob = sign_as(
        &alice,
        KIND_GROUP_REMOVE_USER,
        3005,
        vec![
            Tag::custom("h", ["stealth"]),
            Tag::public_key(bob.public_key()),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &kick_bob).await,
        (true, String::new())
    );

    // Carol joins (9021) and leaves (9022); also create+delete a second group (9008).
    let ev_9021 = sign_as(
        &carol,
        KIND_GROUP_JOIN_REQUEST,
        3006,
        vec![Tag::custom("h", ["stealth"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_carol, &ev_9021).await,
        (true, String::new())
    );
    let ev_9022 = sign_as(
        &carol,
        KIND_GROUP_LEAVE_REQUEST,
        3007,
        vec![Tag::custom("h", ["stealth"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_carol, &ev_9022).await,
        (true, String::new())
    );

    let temp_9007 = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        3008,
        vec![Tag::custom("h", ["ephem-grp"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &temp_9007).await,
        (true, String::new())
    );
    let ev_9008 = sign_as(
        &alice,
        KIND_GROUP_DELETE_GROUP,
        3009,
        vec![Tag::custom("h", ["ephem-grp"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ev_9008).await,
        (true, String::new())
    );

    // Kicked Bob / unauthenticated peer must NOT get duplicate: for ordinary #h or 9009.
    for (label, ev) in [("ordinary", &bob_note), ("invite", &bob_inv)] {
        let (ok_kicked, msg_kicked) = send_event(&mut ws_bob, ev).await;
        assert!(
            !ok_kicked,
            "{label} leaked duplicate to kicked peer: {msg_kicked}"
        );
        assert!(
            msg_kicked.starts_with("restricted:"),
            "{label}: {msg_kicked}"
        );

        let (ok_unauth, msg_unauth) = send_event(&mut ws_unauth, ev).await;
        assert!(
            !ok_unauth,
            "{label} leaked duplicate to unauth peer: {msg_unauth}"
        );
        assert!(
            msg_unauth.starts_with("restricted:"),
            "{label}: {msg_unauth}"
        );
    }

    // State-transition retries (9007, 9008, 9021, 9022) still return duplicate:.
    for (label, ev) in [
        ("9007", &ev_9007),
        ("9008", &ev_9008),
        ("9021", &ev_9021),
        ("9022", &ev_9022),
    ] {
        let (ok, msg) = send_event(&mut ws_unauth, ev).await;
        assert!(ok, "{label} retry failed: {msg}");
        assert!(msg.starts_with("duplicate:"), "{label}: {msg}");
    }

    drop(ws_alice);
    drop(ws_bob);
    drop(ws_carol);
    drop(ws_unauth);
    handle.shutdown().await;
}
