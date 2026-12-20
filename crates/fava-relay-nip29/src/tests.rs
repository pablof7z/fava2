use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as _;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{CacheError, EventCache, EventStore, StoreBackend};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{
    ClientMessage, Coordinate, Event, EventId, FilterSnapshot, KIND_AUTH, KIND_EVENT_DELETION,
    PublicKey, RelayMessage, RelayUrl, SingleLetterTag, Tag, Timestamp, decode_relay_message,
    encode_client_message,
};
use fava_relay_server::{
    AuthConfig, ConnectionContext, ReadDecision, RelayInfo, RelayPolicy, RelayServer,
    StoredEffects, WriteDecision, WriteEffects,
};
use fava_signer::{Signer, SignerError, SignerFuture};
use fava_signer_local::LocalSigner;
use fava_simple_groups::{SimpleGroupAdmins, SimpleGroupMembers, SimpleGroupMetadata};
use fava_test_support::TestAccount;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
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
        store.write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(meta_ev),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }]);

        let mut members = BTreeMap::new();
        members.insert(alice.public_key(), vec!["admin".into()]);
        let mut adm_ev = EventBuilder::new()
            .kind(KIND_GROUP_ADMINS)
            .created_at(Timestamp::from_secs(1000 + i))
            .add_tags(build_39001_tags(&gid, &members))
            .finalize(relay_pk)
            .unwrap();
        adm_ev.sig = Some(signer.signature(&adm_ev).await.unwrap());
        store.write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(adm_ev),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }]);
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
    writes: Arc<StdMutex<Vec<Vec<EventChange>>>>,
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

    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
        self.writes.lock().unwrap().push(changes.to_vec());
        self.inner.write(changes).map_err(|never| match never {})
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

struct WritePause {
    submitted: oneshot::Sender<()>,
    resume: oneshot::Receiver<()>,
}

struct PauseAfterDeletion {
    inner: EventStore<MemoryStoreBackend>,
    target: EventId,
    pause: StdMutex<Option<WritePause>>,
}

impl EventCache for PauseAfterDeletion {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        self.inner.query(filters, admitted_relays)
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
        self.inner.latest(coordinate)
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
        self.inner.is_deleted(id, author)
    }

    fn count(&self) -> Result<u64, CacheError> {
        EventCache::count(&self.inner)
    }

    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.inner.set_intended_relays(id, relays);
    }

    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.inner.intended_relays(id)
    }

    fn write(&self, changes: &[EventChange]) {
        self.inner.write(changes);
        if changes
            .iter()
            .any(|change| change.deletes.contains(&self.target))
        {
            let pause = self.pause.lock().unwrap().take();
            if let Some(pause) = pause {
                let _ = pause.submitted.send(());
                let _ = pause.resume.blocking_recv();
            }
        }
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.inner.stop(stopped, unmark);
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

#[tokio::test]
async fn pinned_message_deletion_is_visible_together_in_one_historical_req() {
    const TIMEOUT: Duration = Duration::from_secs(5);
    let alice = TestAccount::new("alice");
    let note = sign_as(&alice, 9, 1001, vec![Tag::custom("h", ["pizza"])]).await;
    let (submitted, wait_for_submission) = oneshot::channel();
    let (resume, wait_for_resume) = oneshot::channel();
    let store = Arc::new(PauseAfterDeletion {
        inner: EventStore::new(MemoryStoreBackend::unbounded()),
        target: note.id,
        pause: StdMutex::new(Some(WritePause {
            submitted,
            resume: wait_for_resume,
        })),
    });
    let server = RelayServer::builder(store.clone());
    let signer = Arc::new(LocalSigner::generate());
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let pin_filter = FilterSnapshot::new()
        .author(nip29.relay_pubkey())
        .kind(KIND_GROUP_PINS)
        .identifier("pizza");
    let handle = server
        .policy(nip29)
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let (mut writer, _) = connect_async(handle.url().as_str()).await.unwrap();
    let (mut reader, _) = connect_async(handle.url().as_str()).await.unwrap();

    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    let pin = sign_as(
        &alice,
        KIND_GROUP_UPDATE_PIN_LIST,
        1002,
        vec![Tag::custom("h", ["pizza"]), Tag::event(note.id)],
    )
    .await;
    for event in [&create, &note, &pin] {
        assert_eq!(send_event(&mut writer, event).await, (true, String::new()));
    }
    store.flush();

    let filters = vec![FilterSnapshot::new().id(note.id), pin_filter];
    let before = tokio::time::timeout(TIMEOUT, query_sub(&mut reader, "before", filters.clone()))
        .await
        .unwrap();
    assert_eq!(before.len(), 2);
    assert!(before.iter().any(|event| event.id == note.id));
    let old_pins = before
        .iter()
        .find(|event| event.kind == KIND_GROUP_PINS)
        .unwrap();
    assert_eq!(decode_39005(old_pins), vec![PinTarget::Event(note.id)]);

    let delete = sign_as(
        &alice,
        KIND_GROUP_DELETE_EVENT,
        1003,
        vec![Tag::custom("h", ["pizza"]), Tag::event(note.id)],
    )
    .await;
    let (accepted, after) = tokio::time::timeout(TIMEOUT, async {
        tokio::join!(send_event(&mut writer, &delete), async {
            wait_for_submission.await.unwrap();
            // Hold the publishing session at its first deletion write while this REQ backfills.
            let records = query_sub(&mut reader, "during", filters).await;
            resume.send(()).unwrap();
            records
        })
    })
    .await
    .expect("delete and overlapping historical REQ must finish");
    assert_eq!(accepted, (true, String::new()));
    let [new_pins] = after.as_slice() else {
        panic!("expected only the replacement pin list, got {after:?}");
    };
    assert_eq!(new_pins.kind, KIND_GROUP_PINS);
    assert_ne!(new_pins.id, old_pins.id);
    assert!(decode_39005(new_pins).is_empty());

    drop(writer);
    drop(reader);
    handle.shutdown().await;
}

#[tokio::test]
async fn single_write_atomicity_and_storage_error_on_emitted_39000_aborts_9002() {
    let alice = TestAccount::new("alice");
    let backend = RecordingFaultBackend::new();
    let writes = Arc::clone(&backend.writes);
    let fail_39000 = Arc::clone(&backend.fail_39000_latest);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .policy(nip29.clone())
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
        let [change] = recorded[0].as_slice() else {
            panic!("expected one change for the unpinned note's deletion");
        };
        assert_eq!(
            change.event.as_ref().map(EventWithRelays::id),
            Some(del_ev.id)
        );
        assert_eq!(change.deletes, vec![note.id]);
        assert_eq!(
            change.mark_deleted,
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
    let before_pizza = nip29.group("pizza").unwrap();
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

    assert_eq!(nip29.group("pizza").as_ref(), Some(&before_pizza));
    assert_eq!(nip29.groups().len(), 1);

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
        let [change] = recorded[0].as_slice() else {
            panic!("expected one change for the group's deletion");
        };
        assert_eq!(
            change.event.as_ref().map(EventWithRelays::id),
            Some(del_group.id)
        );
        assert_eq!(change.deletes.len(), 4); // 39000..=39003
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
        store.write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(ev),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }]);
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
    store.write(&[EventChange {
        deletes: vec![ev_39005.id],
        mark_deleted: vec![DeletionTarget::Coordinate {
            coordinate: Coordinate::new(KIND_GROUP_PINS, relay_pk).identifier("valid"),
            before: Timestamp::from_secs(700),
        }],
        ..Default::default()
    }]);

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
    store.write(&[EventChange {
        deletes: vec![ev_39005_latest.id],
        ..Default::default()
    }]);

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

    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let handle = server
        .policy(nip29.clone())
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
    let server2 = RelayServer::builder(store2);
    let nip29_2 = Nip29Relay::builder(server2.store(), signer)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let handle2 = server2
        .policy(nip29_2)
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
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .policy(nip29.clone())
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
    let server = RelayServer::builder(store);
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .policy(nip29)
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

async fn sign_as_with_content(
    account: &TestAccount,
    kind: u16,
    created_at: u64,
    content: &str,
    tags: Vec<Tag>,
) -> Event {
    account
        .sign(
            EventBuilder::new()
                .kind(kind)
                .set_content(content)
                .created_at(Timestamp::from_secs(created_at))
                .add_tags(tags)
                .finalize(account.public_key())
                .unwrap(),
        )
        .await
}

#[tokio::test]
async fn later_policy_on_stored_err_leaves_nip29_state_and_known_prefixes_unmutated() {
    struct ToggleRejectOnStoredPolicy {
        fail: Arc<AtomicBool>,
    }

    #[async_trait::async_trait]
    impl RelayPolicy for ToggleRejectOnStoredPolicy {
        async fn on_stored(
            &self,
            _ctx: &ConnectionContext,
            _event: &Event,
        ) -> Result<StoredEffects, String> {
            if self.fail.load(Ordering::SeqCst) {
                Err("restricted: rejected by later policy".into())
            } else {
                Ok(StoredEffects::default())
            }
        }
    }

    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let fail = Arc::new(AtomicBool::new(true));

    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let handle = server
        .policy(nip29.clone())
        .policy(ToggleRejectOnStoredPolicy {
            fail: Arc::clone(&fail),
        })
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();

    let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();

    // 1. Aborted 9007 does not create group.
    let aborted_create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["aborted"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &aborted_create).await,
        (false, "restricted: rejected by later policy".into())
    );
    assert!(nip29.group("aborted").is_none());
    assert!(nip29.groups().is_empty());

    // 2. Create real group "pizza", make it closed, snapshot before failures.
    fail.store(false, Ordering::SeqCst);
    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1001,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &create).await, (true, String::new()));
    let create_prev = create.id.to_hex()[..8].to_owned();

    let close_group = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1002,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&create_prev]),
            Tag::custom("closed", [] as [&str; 0]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &close_group).await,
        (true, String::new())
    );
    let close_prev = close_group.id.to_hex()[..8].to_owned();
    let snap_before = nip29.group("pizza").unwrap();

    // 3. Aborted 9002, 9000, 9009, 9008, and ordinary #h note must leave Nip29State and known_prefixes untouched.
    fail.store(true, Ordering::SeqCst);

    let aborted_9002 = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1003,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&close_prev]),
            Tag::custom("name", ["Aborted Name"]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &aborted_9002).await,
        (false, "restricted: rejected by later policy".into())
    );
    assert_eq!(nip29.group("pizza").as_ref(), Some(&snap_before));

    let aborted_9000 = sign_as(
        &alice,
        KIND_GROUP_PUT_USER,
        1004,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&close_prev]),
            Tag::public_key(bob.public_key()),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &aborted_9000).await,
        (false, "restricted: rejected by later policy".into())
    );
    assert!(!nip29.is_member("pizza", &bob.public_key()));
    assert_eq!(nip29.group("pizza").as_ref(), Some(&snap_before));

    let aborted_9009 = sign_as(
        &alice,
        KIND_GROUP_CREATE_INVITE,
        1005,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&close_prev]),
            Tag::custom("code", ["ghost-code"]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &aborted_9009).await,
        (false, "restricted: rejected by later policy".into())
    );
    assert_eq!(nip29.group("pizza").as_ref(), Some(&snap_before));

    let aborted_9008 = sign_as(
        &alice,
        KIND_GROUP_DELETE_GROUP,
        1006,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&close_prev]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &aborted_9008).await,
        (false, "restricted: rejected by later policy".into())
    );
    assert_eq!(nip29.group("pizza").as_ref(), Some(&snap_before));

    let aborted_ordinary = sign_as(
        &alice,
        9,
        1007,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&close_prev]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &aborted_ordinary).await,
        (false, "restricted: rejected by later policy".into())
    );

    // 4. Re-enable commits: invite from aborted 9009 does not work, and prefixes of aborted events are unknown.
    fail.store(false, Ordering::SeqCst);

    let join_with_ghost = sign_as(
        &bob,
        KIND_GROUP_JOIN_REQUEST,
        1008,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&close_prev]),
            Tag::custom("code", ["ghost-code"]),
        ],
    )
    .await;
    let (accepted, msg) = send_event(&mut ws, &join_with_ghost).await;
    assert!(!accepted);
    assert!(msg.starts_with("restricted:"), "unexpected {msg}");

    for (label, aborted_ev) in [
        ("aborted-9002", &aborted_9002),
        ("aborted-ordinary", &aborted_ordinary),
    ] {
        let bad_prev = aborted_ev.id.to_hex()[..8].to_owned();
        let probe = sign_as(
            &alice,
            9,
            1009,
            vec![
                Tag::custom("h", ["pizza"]),
                Tag::custom("previous", [&bad_prev]),
            ],
        )
        .await;
        let (ok, err) = send_event(&mut ws, &probe).await;
        assert!(!ok, "{label} prefix leaked into known_prefixes: {err}");
        assert_eq!(err, "invalid: unknown previous event prefix");
    }

    drop(ws);
    handle.shutdown().await;
}

#[tokio::test]
async fn foreign_pubkey_39000_and_untagged_management_hidden_by_can_read_event() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());

    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .policy(nip29.clone())
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();

    let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();
    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &create).await, (true, String::new()));

    // Seed foreign-pubkey 39000/39001 and malformed un-#h-tagged management events into shared store.
    let foreign_39000 = sign_as(
        &bob,
        KIND_GROUP_METADATA,
        2000,
        vec![Tag::identifier("pizza"), Tag::custom("name", ["Spoofed"])],
    )
    .await;
    let foreign_39001 = sign_as(
        &bob,
        KIND_GROUP_ADMINS,
        2000,
        vec![
            Tag::identifier("pizza"),
            Tag::custom("p", [bob.public_key().to_hex(), "admin".into()]),
        ],
    )
    .await;
    let untagged_9000 = sign_as(
        &bob,
        KIND_GROUP_PUT_USER,
        2001,
        vec![Tag::public_key(bob.public_key())],
    )
    .await;
    let untagged_9009 = sign_as(
        &bob,
        KIND_GROUP_CREATE_INVITE,
        2002,
        vec![Tag::custom("code", ["leak"])],
    )
    .await;
    let ordinary_non_h = sign_as(&bob, 1, 2003, vec![]).await;

    for ev in [
        &foreign_39000,
        &foreign_39001,
        &untagged_9000,
        &untagged_9009,
        &ordinary_non_h,
    ] {
        store.write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(ev.clone()),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }]);
    }
    store.flush();

    let ctx = conn_ctx([alice.public_key()]);
    assert!(!nip29.can_read_event(&ctx, &foreign_39000));
    assert!(!nip29.can_read_event(&ctx, &foreign_39001));
    assert!(!nip29.can_read_event(&ctx, &untagged_9000));
    assert!(!nip29.can_read_event(&ctx, &untagged_9009));
    assert!(nip29.can_read_event(&ctx, &ordinary_non_h));

    let got_state = query_sub(
        &mut ws,
        "state",
        vec![
            FilterSnapshot::new()
                .kinds([KIND_GROUP_METADATA, KIND_GROUP_ADMINS])
                .identifier("pizza"),
        ],
    )
    .await;
    assert_eq!(got_state.len(), 2);
    assert!(got_state.iter().all(|ev| ev.pubkey == nip29.relay_pubkey()));
    assert!(!got_state.iter().any(|ev| ev.id == foreign_39000.id));
    assert!(!got_state.iter().any(|ev| ev.id == foreign_39001.id));

    let got_mgmt = query_sub(
        &mut ws,
        "mgmt",
        vec![FilterSnapshot::new().kinds([KIND_GROUP_PUT_USER, KIND_GROUP_CREATE_INVITE])],
    )
    .await;
    assert!(
        got_mgmt.is_empty(),
        "un-#h management events leaked: {got_mgmt:?}"
    );

    drop(ws);
    handle.shutdown().await;
}

#[tokio::test]
async fn multi_policy_stacking_composes_nip11_write_req_read_and_on_commit() {
    struct CompanionPolicy {
        committed: Arc<StdMutex<Vec<EventId>>>,
        calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl RelayPolicy for CompanionPolicy {
        async fn on_write(&self, _ctx: &ConnectionContext, event: &Event) -> WriteDecision {
            if event.content.contains("forbidden") {
                WriteDecision::Reject("blocked: forbidden content".into())
            } else {
                WriteDecision::Accept
            }
        }

        async fn on_stored(
            &self,
            _ctx: &ConnectionContext,
            _event: &Event,
        ) -> Result<StoredEffects, String> {
            let committed = Arc::clone(&self.committed);
            let calls = Arc::clone(&self.calls);
            Ok(StoredEffects::default().on_commit(move |effects| {
                calls.fetch_add(1, Ordering::SeqCst);
                committed.lock().unwrap().push(effects.trigger.id);
            }))
        }

        async fn on_req(
            &self,
            _ctx: &ConnectionContext,
            _sub_id: &str,
            filters: &[FilterSnapshot],
        ) -> ReadDecision {
            if filters
                .iter()
                .any(|f| f.kinds.as_ref().is_some_and(|ks| ks.contains(&4)))
            {
                ReadDecision::Close("restricted: kind 4 disabled".into())
            } else {
                ReadDecision::Allow
            }
        }

        fn can_read_event(&self, _ctx: &ConnectionContext, event: &Event) -> bool {
            event.kind != 1059
        }

        fn supported_nips(&self) -> &[u16] {
            &[50]
        }
    }

    let alice = TestAccount::new("alice");
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let committed = Arc::new(StdMutex::new(Vec::new()));
    let calls = Arc::new(AtomicUsize::new(0));

    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .info(RelayInfo {
            name: Some("Stacked Mixed Relay".into()),
            supported_nips: Vec::new(),
            ..Default::default()
        })
        .auth(AuthConfig::default())
        .policy(nip29.clone())
        .policy(CompanionPolicy {
            committed: Arc::clone(&committed),
            calls: Arc::clone(&calls),
        })
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();

    // NIP-11 merges supported_nips from Nip29Relay (29) + CompanionPolicy (50) + Auth (42).
    let http_url = format!("http://{}/", handle.local_addr());
    let nip11_text = reqwest::Client::new()
        .get(&http_url)
        .header("Accept", "application/nostr+json")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let nip11: serde_json::Value = serde_json::from_str(&nip11_text).unwrap();
    let nips: Vec<u16> = serde_json::from_value(nip11["supported_nips"].clone()).unwrap();
    assert_eq!(nips, vec![1, 9, 11, 29, 40, 42, 50]);

    let url = handle.url().to_string();
    let (mut ws, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws, &alice, &url).await;

    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &create).await, (true, String::new()));

    let forbidden = sign_as_with_content(
        &alice,
        9,
        1001,
        "forbidden",
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &forbidden).await,
        (false, "blocked: forbidden content".into())
    );

    let hidden_1059 = sign_as(&alice, 1059, 1002, vec![]).await;
    assert_eq!(
        send_event(&mut ws, &hidden_1059).await,
        (true, String::new())
    );

    let public_note = sign_as(&alice, 1, 1003, vec![]).await;
    assert_eq!(
        send_event(&mut ws, &public_note).await,
        (true, String::new())
    );

    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(
        *committed.lock().unwrap(),
        vec![create.id, hidden_1059.id, public_note.id]
    );

    // CompanionPolicy closes kind 4 REQ.
    let req_k4 = encode_client_message(&ClientMessage::Req {
        subscription_id: "k4".into(),
        filters: vec![FilterSnapshot::new().kind(4)],
    })
    .unwrap();
    ws.send(Message::Text(req_k4.into())).await.unwrap();
    loop {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            panic!("expected CLOSED");
        };
        if let Some(RelayMessage::Closed {
            subscription_id,
            message,
        }) = decode_relay_message(txt.as_str()).unwrap()
            && subscription_id == "k4"
        {
            assert_eq!(message, "restricted: kind 4 disabled");
            break;
        }
    }

    // CompanionPolicy hides 1059 while Nip29Relay group + public_note remain readable.
    let visible = query_sub(&mut ws, "all", vec![FilterSnapshot::new()]).await;
    assert!(!visible.iter().any(|e| e.id == hidden_1059.id));
    assert!(visible.iter().any(|e| e.id == public_note.id));
    assert!(visible.iter().any(|e| e.id == create.id));

    drop(ws);
    handle.shutdown().await;
}

#[tokio::test]
async fn mixed_relay_previous_tag_require_allows_non_group_events_and_enforces_on_h() {
    let alice = TestAccount::new("alice");
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());

    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let handle = server
        .policy(nip29)
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();

    let (mut ws, _) = connect_async(handle.url().as_str()).await.unwrap();

    // Non-#h ordinary/replaceable events pass without `previous` even under PreviousTagPolicy::Require.
    let kind_0 = sign_as(&alice, 0, 1000, vec![]).await;
    let kind_1 = sign_as(&alice, 1, 1001, vec![]).await;
    let kind_10002 = sign_as(&alice, 10002, 1002, vec![]).await;
    let kind_10009 = sign_as(&alice, 10009, 1003, vec![]).await;
    for ev in [&kind_0, &kind_1, &kind_10002, &kind_10009] {
        assert_eq!(send_event(&mut ws, ev).await, (true, String::new()));
    }

    // Un-#h management events are still rejected even in mixed mode.
    let untagged_9000 = sign_as(
        &alice,
        KIND_GROUP_PUT_USER,
        1004,
        vec![Tag::public_key(alice.public_key())],
    )
    .await;
    assert_eq!(
        send_event(&mut ws, &untagged_9000).await,
        (false, "invalid: missing h tag".into())
    );

    // #h events still enforce PreviousTagPolicy::Require.
    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1005,
        vec![Tag::custom("h", ["pizza"])],
    )
    .await;
    assert_eq!(send_event(&mut ws, &create).await, (true, String::new()));

    let missing_prev = sign_as(&alice, 9, 1006, vec![Tag::custom("h", ["pizza"])]).await;
    assert_eq!(
        send_event(&mut ws, &missing_prev).await,
        (false, "invalid: missing required previous tag".into())
    );

    let prev = create.id.to_hex()[..8].to_owned();
    let with_prev = sign_as(
        &alice,
        9,
        1007,
        vec![
            Tag::custom("h", ["pizza"]),
            Tag::custom("previous", [&prev]),
        ],
    )
    .await;
    assert_eq!(send_event(&mut ws, &with_prev).await, (true, String::new()));

    let got_non_group = query_sub(
        &mut ws,
        "non-h",
        vec![FilterSnapshot::new().kinds([0, 10009])],
    )
    .await;
    assert_eq!(got_non_group.len(), 2);

    drop(ws);
    handle.shutdown().await;
}

#[tokio::test]
async fn mixed_relay_kind_5_scoped_e_a_mixed_targets_and_hidden_non_oracle() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let carol = TestAccount::new("carol");

    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .policy(nip29.clone())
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

    // Non-group events owned by Alice.
    let ng_note = sign_as(&alice, 1, 1000, vec![]).await;
    let ng_addr = sign_as(&alice, 30023, 1001, vec![Tag::identifier("free")]).await;
    let ng_addr_no_d = sign_as(&alice, 30024, 1002, vec![]).await;
    let ng_rep = sign_as(&alice, 10003, 1003, vec![]).await;
    for ev in [&ng_note, &ng_addr, &ng_addr_no_d, &ng_rep] {
        assert_eq!(send_event(&mut ws_alice, ev).await, (true, String::new()));
    }

    // Create hidden + private group "stealth" and group-tagged events owned by Alice.
    let create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1004,
        vec![Tag::custom("h", ["stealth"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &create).await,
        (true, String::new())
    );
    let hide = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1005,
        vec![
            Tag::custom("h", ["stealth"]),
            Tag::custom("hidden", [] as [&str; 0]),
            Tag::custom("private", [] as [&str; 0]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &hide).await,
        (true, String::new())
    );

    let g_note = sign_as(&alice, 9, 1006, vec![Tag::custom("h", ["stealth"])]).await;
    let g_rep = sign_as(&alice, 10002, 1007, vec![Tag::custom("h", ["stealth"])]).await;
    let g_addr_d = sign_as(
        &alice,
        30023,
        1008,
        vec![Tag::custom("h", ["stealth"]), Tag::identifier("post")],
    )
    .await;
    let g_addr_no_d = sign_as(&alice, 30023, 1009, vec![Tag::custom("h", ["stealth"])]).await;
    for ev in [&g_note, &g_rep, &g_addr_d, &g_addr_no_d] {
        assert_eq!(send_event(&mut ws_alice, ev).await, (true, String::new()));
    }
    store.flush();

    let expected_msg = "restricted: use kind 9005 to delete group events".to_owned();

    // 1. Kind 5 with #h tag is rejected even if targeting non-group note.
    let del_with_h = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1010,
        vec![Tag::custom("h", ["stealth"]), Tag::event(ng_note.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_with_h).await,
        (false, expected_msg.clone())
    );

    // 2. Kind 5 targeting own #h event via e-tag -> rejected.
    let del_e_group = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1011,
        vec![Tag::event(g_note.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_e_group).await,
        (false, expected_msg.clone())
    );

    // 3. Kind 5 targeting own #h replaceable via a-tag with stray identifier -> rejected.
    let del_a_rep = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1012,
        vec![Tag::custom(
            "a",
            [format!("10002:{}:stray", alice.public_key())],
        )],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_a_rep).await,
        (false, expected_msg.clone())
    );

    // 4. Kind 5 targeting own #h addressable with d-tag -> rejected.
    let del_a_addr_d = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1013,
        vec![Tag::coordinate(&g_addr_d.coordinate().unwrap(), None)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_a_addr_d).await,
        (false, expected_msg.clone())
    );

    // 5. Kind 5 targeting own #h addressable WITHOUT d-tag -> rejected.
    let del_a_addr_no_d = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1014,
        vec![Tag::custom("a", [format!("30023:{}:", alice.public_key())])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_a_addr_no_d).await,
        (false, expected_msg.clone())
    );

    // 6. Mixed target list (non-group e-tag + group e-tag, and non-group e-tag + group a-tag) rejects entire kind 5.
    let del_mixed_e = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1015,
        vec![Tag::event(ng_note.id), Tag::event(g_note.id)],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_mixed_e).await,
        (false, expected_msg.clone())
    );
    let del_mixed_a = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1016,
        vec![
            Tag::event(ng_note.id),
            Tag::coordinate(&g_addr_d.coordinate().unwrap(), None),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &del_mixed_a).await,
        (false, expected_msg.clone())
    );
    assert!(!store.is_deleted(&ng_note.id, &alice.public_key()).unwrap());
    assert_eq!(
        store
            .query(&[FilterSnapshot::new().id(ng_note.id)], None)
            .unwrap()
            .len(),
        1
    );

    // 7. Third-party (Bob) targeting Alice's hidden group event/coordinate/39000 does not oracle.
    let bob_e_hidden = sign_as(&bob, KIND_EVENT_DELETION, 1017, vec![Tag::event(g_note.id)]).await;
    let bob_e_missing = sign_as(
        &bob,
        KIND_EVENT_DELETION,
        1017,
        vec![Tag::event(EventId::from_byte_array([0x99; 32]))],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &bob_e_hidden).await,
        (true, String::new())
    );
    assert_eq!(
        send_event(&mut ws_bob, &bob_e_missing).await,
        (true, String::new())
    );

    let bob_a_hidden = sign_as(
        &bob,
        KIND_EVENT_DELETION,
        1018,
        vec![Tag::coordinate(&g_addr_d.coordinate().unwrap(), None)],
    )
    .await;
    let bob_a_missing = sign_as(
        &bob,
        KIND_EVENT_DELETION,
        1018,
        vec![Tag::coordinate(
            &Coordinate::new(30023, carol.public_key()).identifier("post"),
            None,
        )],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &bob_a_hidden).await,
        (true, String::new())
    );
    assert_eq!(
        send_event(&mut ws_bob, &bob_a_missing).await,
        (true, String::new())
    );

    let bob_39000_hidden = sign_as(
        &bob,
        KIND_EVENT_DELETION,
        1019,
        vec![Tag::coordinate(
            &Coordinate::new(KIND_GROUP_METADATA, nip29.relay_pubkey()).identifier("stealth"),
            None,
        )],
    )
    .await;
    let bob_39000_missing = sign_as(
        &bob,
        KIND_EVENT_DELETION,
        1019,
        vec![Tag::coordinate(
            &Coordinate::new(KIND_GROUP_METADATA, nip29.relay_pubkey()).identifier("missing"),
            None,
        )],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_bob, &bob_39000_hidden).await,
        (false, expected_msg.clone())
    );
    assert_eq!(
        send_event(&mut ws_bob, &bob_39000_missing).await,
        (false, expected_msg)
    );

    store.flush();
    for ev in [&g_note, &g_rep, &g_addr_d, &g_addr_no_d] {
        assert_eq!(
            store
                .query(&[FilterSnapshot::new().id(ev.id)], None)
                .unwrap()
                .len(),
            1,
            "hidden group event unexpectedly deleted"
        );
    }

    // 8. Non-group kind 5 deleting Alice's own non-group e/a targets succeeds.
    let valid_del = sign_as(
        &alice,
        KIND_EVENT_DELETION,
        1020,
        vec![
            Tag::event(ng_note.id),
            Tag::coordinate(&ng_addr.coordinate().unwrap(), None),
            Tag::custom("a", [format!("30024:{}:", alice.public_key())]),
            Tag::custom("a", [format!("10003:{}:stray", alice.public_key())]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &valid_del).await,
        (true, String::new())
    );
    store.flush();
    for ev in [&ng_note, &ng_addr, &ng_addr_no_d, &ng_rep] {
        assert!(
            store
                .query(&[FilterSnapshot::new().id(ev.id)], None)
                .unwrap()
                .is_empty(),
            "non-group event should be deleted"
        );
    }
    assert!(store.is_deleted(&ng_note.id, &alice.public_key()).unwrap());
    for coord in [
        ng_addr.coordinate().unwrap(),
        ng_addr_no_d.coordinate().unwrap(),
        ng_rep.coordinate().unwrap(),
    ] {
        let state = store.latest(&coord).unwrap();
        assert_eq!(state.deleted_before, Some(Timestamp::from_secs(1020)));
    }
    assert_eq!(
        send_event(&mut ws_alice, &ng_addr_no_d).await,
        (false, "blocked: event was deleted".into())
    );

    drop(ws_alice);
    drop(ws_bob);
    handle.shutdown().await;
}

#[tokio::test]
async fn replaceable_and_addressable_h_events_protected_from_non_h_and_cross_group_overwrite() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let expected_reject = "restricted: use kind 9005 to delete group events".to_owned();

    for require_group_events in [false, true] {
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
        let signer = Arc::new(LocalSigner::generate());
        let server = RelayServer::builder(Arc::clone(&store));
        let nip29 = Nip29Relay::builder(server.store(), signer)
            .require_group_events(require_group_events)
            .build()
            .unwrap();
        let handle = server
            .policy(nip29)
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

        for gid in ["alpha", "beta"] {
            let create = sign_as(
                &alice,
                KIND_GROUP_CREATE_GROUP,
                1000,
                vec![Tag::custom("h", [gid])],
            )
            .await;
            assert_eq!(
                send_event(&mut ws_alice, &create).await,
                (true, String::new())
            );
        }

        // Alice writes replaceable (10002), addressable with d-tag (30023), addressable without
        // d-tag (30024), and multi-group addressable (30025) in group "alpha" (and "beta").
        let g_rep = sign_as(&alice, 10002, 1010, vec![Tag::custom("h", ["alpha"])]).await;
        let g_addr_d = sign_as(
            &alice,
            30023,
            1010,
            vec![Tag::custom("h", ["alpha"]), Tag::identifier("post")],
        )
        .await;
        let g_addr_no_d = sign_as(&alice, 30024, 1010, vec![Tag::custom("h", ["alpha"])]).await;
        let g_multi = sign_as(
            &alice,
            30025,
            1010,
            vec![
                Tag::custom("h", ["alpha"]),
                Tag::custom("h", ["beta"]),
                Tag::identifier("shared"),
            ],
        )
        .await;
        for ev in [&g_rep, &g_addr_d, &g_addr_no_d, &g_multi] {
            assert_eq!(send_event(&mut ws_alice, ev).await, (true, String::new()));
        }

        // 1. Cross-group overwrite (targeting "beta" instead of "alpha") is rejected in both modes.
        let cross_rep = sign_as(&alice, 10002, 1020, vec![Tag::custom("h", ["beta"])]).await;
        let cross_addr_d = sign_as(
            &alice,
            30023,
            1020,
            vec![Tag::custom("h", ["beta"]), Tag::identifier("post")],
        )
        .await;
        let cross_addr_no_d = sign_as(&alice, 30024, 1020, vec![Tag::custom("h", ["beta"])]).await;
        let drop_one_h = sign_as(
            &alice,
            30025,
            1020,
            vec![Tag::custom("h", ["alpha"]), Tag::identifier("shared")],
        )
        .await;
        for ev in [&cross_rep, &cross_addr_d, &cross_addr_no_d, &drop_one_h] {
            assert_eq!(
                send_event(&mut ws_alice, ev).await,
                (false, expected_reject.clone()),
                "cross-group overwrite must fail (require_group_events={require_group_events})"
            );
        }

        // 2. Non-#h overwrite in mixed mode (or missing #h in dedicated mode) is rejected.
        let non_h_rep = sign_as(&alice, 10002, 1025, vec![]).await;
        let non_h_addr_d = sign_as(&alice, 30023, 1025, vec![Tag::identifier("post")]).await;
        let non_h_addr_no_d = sign_as(&alice, 30024, 1025, vec![]).await;
        let expected_non_h = if require_group_events {
            "invalid: missing h tag".to_owned()
        } else {
            expected_reject.clone()
        };
        for ev in [&non_h_rep, &non_h_addr_d, &non_h_addr_no_d] {
            assert_eq!(
                send_event(&mut ws_alice, ev).await,
                (false, expected_non_h.clone()),
                "non-#h overwrite must fail (require_group_events={require_group_events})"
            );
        }

        // 3. Stale non-#h or cross-group event does not trigger false group-delete rejection,
        // and third-party (Bob) writing same kind/d-tag succeeds (own pubkey coordinate).
        if !require_group_events {
            let stale_non_h = sign_as(&alice, 30023, 1005, vec![Tag::identifier("post")]).await;
            assert_eq!(
                send_event(&mut ws_alice, &stale_non_h).await,
                (false, "invalid: event superseded by newer version".into())
            );
            let bob_non_h = sign_as(&bob, 30023, 1020, vec![Tag::identifier("post")]).await;
            assert_eq!(
                send_event(&mut ws_bob, &bob_non_h).await,
                (true, String::new())
            );
        }
        let stale_cross = sign_as(
            &alice,
            30023,
            1005,
            vec![Tag::custom("h", ["beta"]), Tag::identifier("post")],
        )
        .await;
        assert_eq!(
            send_event(&mut ws_alice, &stale_cross).await,
            (false, "invalid: event superseded by newer version".into())
        );

        // Original group events are still intact in store.
        store.flush();
        for ev in [&g_rep, &g_addr_d, &g_addr_no_d, &g_multi] {
            assert_eq!(
                store
                    .query(&[FilterSnapshot::new().id(ev.id)], None)
                    .unwrap()
                    .len(),
                1
            );
        }

        // 4. Same-group replacement (and retaining all existing h tags) succeeds.
        let same_rep = sign_as(&alice, 10002, 1030, vec![Tag::custom("h", ["alpha"])]).await;
        let same_addr_d = sign_as(
            &alice,
            30023,
            1030,
            vec![Tag::custom("h", ["alpha"]), Tag::identifier("post")],
        )
        .await;
        let same_multi = sign_as(
            &alice,
            30025,
            1030,
            vec![
                Tag::custom("h", ["alpha"]),
                Tag::custom("h", ["beta"]),
                Tag::identifier("shared"),
            ],
        )
        .await;
        for ev in [&same_rep, &same_addr_d, &same_multi] {
            assert_eq!(send_event(&mut ws_alice, ev).await, (true, String::new()));
        }

        drop(ws_alice);
        drop(ws_bob);
        handle.shutdown().await;
    }
}

#[tokio::test]
async fn reserved_management_kinds_9000_to_9022_rejected_on_write_and_hidden_on_read() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer).build().unwrap();
    let handle = server
        .policy(nip29.clone())
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let url = handle.url().to_string();

    let (mut ws_alice, _) = connect_async(&url).await.unwrap();
    authenticate_ws(&mut ws_alice, &alice, &url).await;

    for (gid, flag) in [
        ("stealth", "hidden"),
        ("priv", "private"),
        ("pub", "public"),
    ] {
        let create = sign_as(
            &alice,
            KIND_GROUP_CREATE_GROUP,
            1000,
            vec![Tag::custom("h", [gid])],
        )
        .await;
        assert_eq!(
            send_event(&mut ws_alice, &create).await,
            (true, String::new())
        );
        if flag != "public" {
            let meta = sign_as(
                &alice,
                KIND_GROUP_EDIT_METADATA,
                1001,
                vec![Tag::custom("h", [gid]), Tag::custom(flag, [] as [&str; 0])],
            )
            .await;
            assert_eq!(
                send_event(&mut ws_alice, &meta).await,
                (true, String::new())
            );
        }
    }

    for kind in [9003u16, 9004, 9006, 9011, 9020] {
        assert!(is_reserved_management_kind(kind));
        assert!(!is_group_management_kind(kind));

        let no_h = sign_as(&alice, kind, 1010, vec![]).await;
        assert_eq!(
            send_event(&mut ws_alice, &no_h).await,
            (false, "invalid: missing h tag".into())
        );

        let multi_h = sign_as(
            &alice,
            kind,
            1011,
            vec![Tag::custom("h", ["pub"]), Tag::custom("h", ["priv"])],
        )
        .await;
        assert_eq!(
            send_event(&mut ws_alice, &multi_h).await,
            (
                false,
                "invalid: management event must target a single group".into()
            )
        );

        let single_h = sign_as(&alice, kind, 1012, vec![Tag::custom("h", ["pub"])]).await;
        assert_eq!(
            send_event(&mut ws_alice, &single_h).await,
            (
                false,
                format!("invalid: unsupported NIP-29 management kind {kind}")
            )
        );
    }

    // can_read_event: un-#h-tagged reserved management kinds are hidden, and hidden/private
    // groups gate reserved management kinds to authenticated members.
    let anon = conn_ctx([]);
    let bob_ctx = conn_ctx([bob.public_key()]);
    let alice_ctx = conn_ctx([alice.public_key()]);

    let untagged_9003 = sign_as(&alice, 9003, 1020, vec![]).await;
    assert!(!nip29.can_read_event(&anon, &untagged_9003));
    assert!(!nip29.can_read_event(&alice_ctx, &untagged_9003));

    let hidden_9011 = sign_as(&alice, 9011, 1021, vec![Tag::custom("h", ["stealth"])]).await;
    assert!(!nip29.can_read_event(&anon, &hidden_9011));
    assert!(!nip29.can_read_event(&bob_ctx, &hidden_9011));
    assert!(nip29.can_read_event(&alice_ctx, &hidden_9011));

    let priv_9020 = sign_as(&alice, 9020, 1022, vec![Tag::custom("h", ["priv"])]).await;
    assert!(!nip29.can_read_event(&anon, &priv_9020));
    assert!(!nip29.can_read_event(&bob_ctx, &priv_9020));
    assert!(nip29.can_read_event(&alice_ctx, &priv_9020));

    drop(ws_alice);
    handle.shutdown().await;
}

#[tokio::test]
async fn companion_policy_deleting_trigger_or_emitted_state_keeps_nip29_state_consistent() {
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");

    struct SelectiveDeletePolicy {
        delete_triggers_of_kinds: BTreeSet<u16>,
    }

    #[async_trait::async_trait]
    impl RelayPolicy for SelectiveDeletePolicy {
        async fn on_stored(
            &self,
            _ctx: &ConnectionContext,
            event: &Event,
        ) -> Result<StoredEffects, String> {
            let delete_ids = if self.delete_triggers_of_kinds.contains(&event.kind) {
                vec![event.id]
            } else {
                Vec::new()
            };
            Ok(StoredEffects::new(WriteEffects {
                delete_ids,
                ..Default::default()
            }))
        }
    }

    // Part A: Companion deletes trigger (9007, 9009, 9002, 9000, 9010, and ordinary kind 9) ->
    // Nip29State must not insert ghost group, ghost invite, ghost metadata/member/pin/prefix.
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer)
        .previous_tag_policy(PreviousTagPolicy::Require)
        .build()
        .unwrap();
    let companion = SelectiveDeletePolicy {
        delete_triggers_of_kinds: [
            KIND_GROUP_CREATE_INVITE,
            KIND_GROUP_EDIT_METADATA,
            KIND_GROUP_PUT_USER,
            KIND_GROUP_UPDATE_PIN_LIST,
            9u16,
        ]
        .into_iter()
        .collect(),
    };
    let handle = server
        .policy(nip29.clone())
        .policy(companion)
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

    // Create real closed group "live".
    let create_live = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["live"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &create_live).await,
        (true, String::new())
    );
    let prefix_create = create_live.id.to_hex()[..8].to_owned();

    // 1. Companion deletes 9009 CreateInvite trigger -> no ghost invite in Nip29State.
    let ghost_invite = sign_as(
        &alice,
        KIND_GROUP_CREATE_INVITE,
        1001,
        vec![
            Tag::custom("h", ["live"]),
            Tag::custom("code", ["ghost-code"]),
            Tag::custom("previous", [&prefix_create]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ghost_invite).await,
        (true, String::new())
    );
    assert!(
        nip29.group("live").unwrap().active_invites.is_empty(),
        "deleted 9009 must not insert a ghost invite"
    );

    // 2. Companion deletes 9002 EditMetadata trigger -> metadata stays default (not closed/hidden).
    let ghost_meta = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1002,
        vec![
            Tag::custom("h", ["live"]),
            Tag::custom("closed", [] as [&str; 0]),
            Tag::custom("name", ["Ghost"]),
            Tag::custom("previous", [&prefix_create]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ghost_meta).await,
        (true, String::new())
    );
    assert_eq!(nip29.group("live").unwrap().metadata.name, None);
    assert!(!nip29.group("live").unwrap().metadata.closed);

    // 3. Companion deletes 9000 PutUser trigger -> bob is NOT added to Nip29State.
    let ghost_put = sign_as(
        &alice,
        KIND_GROUP_PUT_USER,
        1003,
        vec![
            Tag::custom("h", ["live"]),
            Tag::custom("p", [bob.public_key().to_hex(), "moderator".into()]),
            Tag::custom("previous", [&prefix_create]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ghost_put).await,
        (true, String::new())
    );
    assert!(!nip29.is_member("live", &bob.public_key()));

    // 4. Companion deletes 9010 UpdatePinList trigger -> pins remain empty.
    let ghost_pin = sign_as(
        &alice,
        KIND_GROUP_UPDATE_PIN_LIST,
        1004,
        vec![
            Tag::custom("h", ["live"]),
            Tag::event(create_live.id),
            Tag::custom("previous", [&prefix_create]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ghost_pin).await,
        (true, String::new())
    );
    assert!(nip29.group("live").unwrap().pins.is_empty());

    // 5. Companion deletes ordinary kind 9 trigger -> its prefix is NOT inserted into known_prefixes.
    let ghost_note = sign_as(
        &alice,
        9,
        1005,
        vec![
            Tag::custom("h", ["live"]),
            Tag::custom("previous", [&prefix_create]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &ghost_note).await,
        (true, String::new())
    );
    let ghost_note_prefix = ghost_note.id.to_hex()[..8].to_owned();
    let follow_up_note = sign_as(
        &alice,
        9,
        1006,
        vec![
            Tag::custom("h", ["live"]),
            Tag::custom("previous", [&ghost_note_prefix]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_alice, &follow_up_note).await,
        (false, "invalid: unknown previous event prefix".into())
    );

    drop(ws_alice);
    drop(ws_bob);
    handle.shutdown().await;

    // Part B: Companion deletes 9007 CreateGroup trigger -> Nip29State must not insert ghost group.
    let store_b: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer_b = Arc::new(LocalSigner::generate());
    let server_b = RelayServer::builder(Arc::clone(&store_b));
    let nip29_b = Nip29Relay::builder(server_b.store(), signer_b)
        .build()
        .unwrap();
    let companion_b = SelectiveDeletePolicy {
        delete_triggers_of_kinds: [KIND_GROUP_CREATE_GROUP].into_iter().collect(),
    };
    let handle_b = server_b
        .policy(nip29_b.clone())
        .policy(companion_b)
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let url_b = handle_b.url().to_string();

    let (mut ws_b, _) = connect_async(&url_b).await.unwrap();
    authenticate_ws(&mut ws_b, &alice, &url_b).await;

    let ghost_create = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        2000,
        vec![Tag::custom("h", ["ghost-group"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_b, &ghost_create).await,
        (true, String::new())
    );
    assert!(
        nip29_b.group("ghost-group").is_none(),
        "deleted 9007 trigger must not insert a ghost group into Nip29State"
    );

    drop(ws_b);
    handle_b.shutdown().await;

    // Part C: Companion cancels emitted state event (39000) via intra-batch kind 5 ->
    // Nip29State metadata must stay consistent with committed.emitted (unchanged).
    let store_c: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let relay_acct = TestAccount::new("relay-emitted-del");
    let relay_signer = relay_acct.signer();
    let server_c = RelayServer::builder(Arc::clone(&store_c));
    let nip29_c = Nip29Relay::builder(server_c.store(), relay_signer.clone())
        .build()
        .unwrap();

    struct Cancel39000Policy {
        relay_signer: Arc<LocalSigner>,
    }
    #[async_trait::async_trait]
    impl RelayPolicy for Cancel39000Policy {
        async fn on_stored(
            &self,
            _ctx: &ConnectionContext,
            event: &Event,
        ) -> Result<StoredEffects, String> {
            if event.kind != KIND_GROUP_EDIT_METADATA {
                return Ok(StoredEffects::default());
            }
            let relay_pk = self.relay_signer.public_key();
            let coord = Coordinate::new(KIND_GROUP_METADATA, relay_pk).identifier("alpha");
            let mut del = EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .created_at(Timestamp::from_secs(Timestamp::now().as_secs() + 60))
                .add_tags([Tag::coordinate(&coord, None)])
                .finalize(relay_pk)
                .unwrap();
            del.sig = Some(self.relay_signer.signature(&del).await.unwrap());
            Ok(StoredEffects::new(WriteEffects {
                emit: vec![del],
                ..Default::default()
            }))
        }
    }

    let handle_c = server_c
        .policy(nip29_c.clone())
        .policy(Cancel39000Policy { relay_signer })
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .unwrap();
    let url_c = handle_c.url().to_string();

    let (mut ws_c, _) = connect_async(&url_c).await.unwrap();
    authenticate_ws(&mut ws_c, &alice, &url_c).await;

    let create_alpha = sign_as(
        &alice,
        KIND_GROUP_CREATE_GROUP,
        1000,
        vec![Tag::custom("h", ["alpha"])],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_c, &create_alpha).await,
        (true, String::new())
    );

    let edit_alpha = sign_as(
        &alice,
        KIND_GROUP_EDIT_METADATA,
        1005,
        vec![
            Tag::custom("h", ["alpha"]),
            Tag::custom("name", ["Should Not Apply"]),
        ],
    )
    .await;
    assert_eq!(
        send_event(&mut ws_c, &edit_alpha).await,
        (true, String::new())
    );
    assert_eq!(
        nip29_c.group("alpha").unwrap().metadata.name,
        None,
        "Nip29State metadata must not update when 39000 was absent from committed.emitted"
    );

    drop(ws_c);
    handle_c.shutdown().await;
}
