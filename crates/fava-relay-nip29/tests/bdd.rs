use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, Fava, PreparedAuthPolicy, Subscription,
};
use fava_event_builder::EventBuilder;
use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{
    ClientMessage, Event, EventId, FilterSnapshot, KIND_AUTH, KIND_EVENT_DELETION, PublicKey,
    RelayMessage, RelayUrl, SingleLetterTag, Tag, Timestamp, decode_relay_message,
    encode_client_message,
};
use fava_publications_store_memory::MemoryPublicationStore;
use fava_relay_nip29::{
    ActionAuthorizer, ActionContext, KIND_GROUP_ADMINS, KIND_GROUP_CREATE_GROUP,
    KIND_GROUP_CREATE_INVITE, KIND_GROUP_DELETE_EVENT, KIND_GROUP_DELETE_GROUP,
    KIND_GROUP_EDIT_METADATA, KIND_GROUP_JOIN_REQUEST, KIND_GROUP_LEAVE_REQUEST,
    KIND_GROUP_MEMBERS, KIND_GROUP_METADATA, KIND_GROUP_PINS, KIND_GROUP_PUT_USER,
    KIND_GROUP_REMOVE_USER, KIND_GROUP_ROLES, KIND_GROUP_UPDATE_PIN_LIST, Nip29Action, Nip29Relay,
    PreviousTagPolicy, RoleDefinition,
};
use fava_relay_pools::FavaRelayPools;
use fava_relay_server::{
    AuthConfig, RelayHandle, RelayInfo, RelayServer, RelayServerBuilder, WriteDecision,
};
use fava_signer::Signer;
use fava_signer_local::LocalSigner;
use fava_simple_groups::{SimpleGroup, SimpleGroupPublish};
use fava_test_support::TestAccount;
use fava_transport_websocket::WebSocketTransport;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const TIMEOUT: Duration = Duration::from_secs(5);

type WsClient = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Peer {
    ws: WsClient,
    challenge: Option<String>,
    pending_ok: Vec<(EventId, bool, String)>,
    pending_events: Vec<(String, Event)>,
    pending_closed: Vec<(String, String)>,
    sub_events: BTreeMap<String, Vec<Event>>,
}

impl Peer {
    fn new(ws: WsClient) -> Self {
        Self {
            ws,
            challenge: None,
            pending_ok: Vec::new(),
            pending_events: Vec::new(),
            pending_closed: Vec::new(),
            sub_events: BTreeMap::new(),
        }
    }

    async fn send_client(&mut self, msg: &ClientMessage) {
        let text = encode_client_message(msg).expect("encode client message");
        self.ws
            .send(Message::Text(text.into()))
            .await
            .expect("send ws text");
    }

    async fn recv_relay(&mut self, timeout: Duration) -> Option<RelayMessage> {
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            let next = tokio::select! {
                _ = &mut deadline => return None,
                frame = self.ws.next() => frame,
            };
            match next {
                Some(Ok(Message::Text(text))) => {
                    if let Some(msg) =
                        decode_relay_message(text.as_str()).expect("valid relay message")
                    {
                        return Some(msg);
                    }
                }
                Some(Ok(Message::Ping(payload))) => {
                    let _ = self.ws.send(Message::Pong(payload)).await;
                }
                Some(Ok(Message::Pong(_))) => {}
                Some(Ok(Message::Close(_))) | None => return None,
                Some(Ok(_)) => {}
                Some(Err(_)) => return None,
            }
        }
    }

    async fn wait_ok(&mut self, expected_id: EventId) -> (bool, String) {
        if let Some(pos) = self
            .pending_ok
            .iter()
            .position(|(id, _, _)| *id == expected_id)
        {
            let (_, ok, msg) = self.pending_ok.remove(pos);
            return (ok, msg);
        }
        loop {
            let msg = self
                .recv_relay(TIMEOUT)
                .await
                .expect("timed out waiting for OK");
            match msg {
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } if event_id == expected_id => return (accepted, message),
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => {
                    self.sub_events
                        .entry(subscription_id.clone())
                        .or_default()
                        .push(event.clone());
                    self.pending_events.push((subscription_id, event));
                }
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } | RelayMessage::Notice { .. } => {}
            }
        }
    }

    async fn wait_auth_challenge(&mut self) -> String {
        if let Some(c) = self.challenge.clone() {
            return c;
        }
        loop {
            let msg = self
                .recv_relay(TIMEOUT)
                .await
                .expect("timed out waiting for AUTH challenge");
            match msg {
                RelayMessage::Auth { challenge } => {
                    self.challenge = Some(challenge.clone());
                    return challenge;
                }
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => {
                    self.sub_events
                        .entry(subscription_id.clone())
                        .or_default()
                        .push(event.clone());
                    self.pending_events.push((subscription_id, event));
                }
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Eose { .. } | RelayMessage::Notice { .. } => {}
            }
        }
    }

    async fn collect_until_eose(&mut self, expected_sub: &str) -> Vec<Event> {
        let mut received = Vec::new();
        let mut remaining = Vec::new();
        for (sub, ev) in self.pending_events.drain(..) {
            if sub == expected_sub {
                received.push(ev);
            } else {
                remaining.push((sub, ev));
            }
        }
        self.pending_events = remaining;

        loop {
            let msg = self
                .recv_relay(TIMEOUT)
                .await
                .expect("timed out waiting for EOSE");
            match msg {
                RelayMessage::Event {
                    subscription_id,
                    event,
                } if subscription_id == expected_sub => {
                    self.sub_events
                        .entry(subscription_id)
                        .or_default()
                        .push(event.clone());
                    received.push(event);
                }
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => {
                    self.sub_events
                        .entry(subscription_id.clone())
                        .or_default()
                        .push(event.clone());
                    self.pending_events.push((subscription_id, event));
                }
                RelayMessage::Eose { subscription_id } if subscription_id == expected_sub => {
                    return received;
                }
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } | RelayMessage::Notice { .. } => {}
            }
        }
    }

    async fn wait_closed(&mut self, expected_sub: &str) -> String {
        if let Some(pos) = self
            .pending_closed
            .iter()
            .position(|(sub, _)| sub == expected_sub)
        {
            return self.pending_closed.remove(pos).1;
        }
        loop {
            let msg = self
                .recv_relay(TIMEOUT)
                .await
                .expect("timed out waiting for CLOSED");
            match msg {
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } if subscription_id == expected_sub => return message,
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => {
                    self.sub_events
                        .entry(subscription_id.clone())
                        .or_default()
                        .push(event.clone());
                    self.pending_events.push((subscription_id, event));
                }
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } | RelayMessage::Notice { .. } => {}
            }
        }
    }

    async fn wait_event(&mut self, expected_sub: &str) -> Event {
        if let Some(pos) = self
            .pending_events
            .iter()
            .position(|(sub, _)| sub == expected_sub)
        {
            return self.pending_events.remove(pos).1;
        }
        loop {
            let msg = self
                .recv_relay(TIMEOUT)
                .await
                .expect("timed out waiting for EVENT");
            match msg {
                RelayMessage::Event {
                    subscription_id,
                    event,
                } if subscription_id == expected_sub => {
                    self.sub_events
                        .entry(subscription_id)
                        .or_default()
                        .push(event.clone());
                    return event;
                }
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => {
                    self.sub_events
                        .entry(subscription_id.clone())
                        .or_default()
                        .push(event.clone());
                    self.pending_events.push((subscription_id, event));
                }
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } | RelayMessage::Notice { .. } => {}
            }
        }
    }

    async fn drain_briefly(&mut self, expected_sub: &str) {
        let deadline = tokio::time::sleep(Duration::from_millis(120));
        tokio::pin!(deadline);
        loop {
            let next = tokio::select! {
                _ = &mut deadline => break,
                frame = self.ws.next() => frame,
            };
            match next {
                Some(Ok(Message::Text(text))) => {
                    if let Some(RelayMessage::Event {
                        subscription_id,
                        event,
                    }) = decode_relay_message(text.as_str()).expect("valid relay message")
                    {
                        self.sub_events
                            .entry(subscription_id.clone())
                            .or_default()
                            .push(event.clone());
                        if subscription_id != expected_sub {
                            self.pending_events.push((subscription_id, event));
                        }
                    }
                }
                Some(Ok(Message::Ping(payload))) => {
                    let _ = self.ws.send(Message::Pong(payload)).await;
                }
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {}
            }
        }
    }
}

struct SessionAuthPolicy {
    signers: BTreeMap<PublicKey, Arc<dyn Signer>>,
    fallback: Option<Arc<dyn Signer>>,
}

impl AuthenticationPolicy for SessionAuthPolicy {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let signer = challenge
            .account
            .and_then(|pk| self.signers.get(&pk).cloned())
            .or_else(|| self.fallback.clone());
        Box::pin(async move {
            Some(match signer {
                Some(signer) => AuthenticationDecision::Authenticate { signer },
                None => AuthenticationDecision::Decline,
            })
        })
    }
}

#[derive(Default, World)]
struct W {
    handle: Option<RelayHandle>,
    nip29: Option<Nip29Relay>,
    store: Option<Arc<dyn EventCache>>,
    relay_signer: Option<Arc<LocalSigner>>,
    sqlite_dir: Option<tempfile::TempDir>,
    peers: BTreeMap<String, Peer>,
    events: BTreeMap<String, Event>,
    last_event: Option<Event>,
    last_ok: BTreeMap<String, (bool, String)>,
    http_nip11: Option<serde_json::Value>,
    sub_results: BTreeMap<(String, String), Vec<Event>>,
    race_results: Vec<(bool, String)>,
    fava_clients: BTreeMap<String, Fava>,
    fava_answers: BTreeMap<String, String>,
    bootstrap_answers: Vec<String>,
    content_sub: Option<Subscription>,
    content_rx: Option<mpsc::UnboundedReceiver<Event>>,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W").finish_non_exhaustive()
    }
}

impl W {
    fn url(&self) -> String {
        self.handle
            .as_ref()
            .expect("relay not started")
            .url()
            .to_string()
    }

    fn http_url(&self) -> String {
        let addr = self
            .handle
            .as_ref()
            .expect("relay not started")
            .local_addr();
        format!("http://{addr}/")
    }

    async fn ensure_peer(&mut self, name: &str) -> &mut Peer {
        if !self.peers.contains_key(name) {
            let url = self.url();
            let (ws, _) = connect_async(&url).await.expect("connect ws");
            self.peers.insert(name.to_owned(), Peer::new(ws));
        }
        self.peers.get_mut(name).unwrap()
    }

    fn peer_mut(&mut self, name: &str) -> &mut Peer {
        self.peers
            .get_mut(name)
            .unwrap_or_else(|| panic!("peer {name} not connected"))
    }

    async fn authenticate_peer(&mut self, name: &str) {
        let url = self.url();
        let challenge = self.ensure_peer(name).await.wait_auth_challenge().await;
        let account = TestAccount::new(name);
        let auth_ev = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_AUTH)
                    .created_at(Timestamp::now())
                    .tag(Tag::custom("challenge", [challenge]))
                    .tag(Tag::custom("relay", [url]))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        let id = auth_ev.id;
        let peer = self.peer_mut(name);
        peer.send_client(&ClientMessage::Auth(auth_ev)).await;
        let (ok, msg) = peer.wait_ok(id).await;
        assert!(ok, "NIP-42 AUTH failed for {name}: {msg}");
    }

    async fn publish_event(
        &mut self,
        peer_name: &str,
        label: Option<&str>,
        event: Event,
    ) -> EventId {
        let id = event.id;
        if let Some(lbl) = label {
            self.events.insert(lbl.to_owned(), event.clone());
        }
        self.last_event = Some(event.clone());
        let peer = self.ensure_peer(peer_name).await;
        peer.send_client(&ClientMessage::Event(event)).await;
        id
    }

    async fn publish_and_record(
        &mut self,
        peer_name: &str,
        label: Option<&str>,
        event: Event,
    ) -> EventId {
        let id = self.publish_event(peer_name, label, event).await;
        let (ok, msg) = self.peer_mut(peer_name).wait_ok(id).await;
        if let Some(lbl) = label {
            self.last_ok.insert(lbl.to_owned(), (ok, msg.clone()));
        }
        self.last_ok.insert("_last".into(), (ok, msg));
        id
    }
}

async fn sign_event(
    author: &str,
    kind: u16,
    created_at: u64,
    content: &str,
    tags: Vec<Tag>,
) -> Event {
    let account = TestAccount::new(author);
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

fn parse_csv(csv: &str) -> Vec<&str> {
    if csv.trim().is_empty() {
        Vec::new()
    } else {
        csv.split(',').map(str::trim).collect()
    }
}

async fn start_relay(
    w: &mut W,
    server: RelayServerBuilder,
    nip29: Nip29Relay,
    info: Option<RelayInfo>,
    with_auth: bool,
) {
    let mut builder = server.policy(nip29.clone());
    if let Some(info) = info {
        builder = builder.info(info);
    }
    if with_auth {
        builder = builder.auth(AuthConfig::default());
    }
    let handle = builder.build().bind("127.0.0.1:0").await.unwrap();
    w.nip29 = Some(nip29);
    w.handle = Some(handle);
}

fn reset_world_connection_state(w: &mut W) {
    w.peers.clear();
    w.events.clear();
    w.last_event = None;
    w.last_ok.clear();
    w.sub_results.clear();
    w.race_results.clear();
}

// ---------------------------------------------------------------------------
// Setup steps
// ---------------------------------------------------------------------------

#[given(expr = "a running NIP-29 relay with NIP-11 info named {string} and NIP-42 auth")]
async fn given_relay_with_info_and_auth(w: &mut W, name: String) {
    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    let info = RelayInfo {
        name: Some(name),
        supported_nips: Vec::new(),
        ..Default::default()
    };
    start_relay(w, server, nip29, Some(info), true).await;
}

#[given("a running NIP-29 relay without auth")]
async fn given_relay_without_auth(w: &mut W) {
    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given("a running dedicated NIP-29 relay requiring group events without auth")]
async fn given_dedicated_relay_without_auth(w: &mut W) {
    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .require_group_events(true)
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given("a running NIP-29 relay with NIP-42 auth")]
async fn given_relay_with_auth(w: &mut W) {
    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, true).await;
}

#[given("a running NIP-29 relay backed by SQLite without auth")]
async fn given_sqlite_relay(w: &mut W) {
    reset_world_connection_state(w);
    let dir = tempfile::tempdir().unwrap();
    let backend = SqliteStoreBackend::open(dir.path().join("relay.sqlite")).unwrap();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .build()
        .unwrap();
    w.sqlite_dir = Some(dir);
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given(expr = "a running NIP-29 relay with PreviousTagPolicy {string}")]
async fn given_relay_with_previous_policy(w: &mut W, policy_name: String) {
    reset_world_connection_state(w);
    let policy = match policy_name.as_str() {
        "Ignore" => PreviousTagPolicy::Ignore,
        "VerifyKnown" => PreviousTagPolicy::VerifyKnown,
        "Require" => PreviousTagPolicy::Require,
        other => panic!("unknown PreviousTagPolicy {other}"),
    };
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .previous_tag_policy(policy)
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given(
    expr = "a running NIP-29 relay with custom roles {string} and creator roles {string} allowing {string}"
)]
async fn given_relay_with_custom_roles(
    w: &mut W,
    roles_csv: String,
    creator_csv: String,
    admin_role: String,
) {
    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let roles = parse_csv(&roles_csv)
        .into_iter()
        .map(|r| RoleDefinition::new(r, Some(format!("Role {r}"))));
    let creator_roles: Vec<String> = parse_csv(&creator_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .default_roles(roles)
        .creator_roles(creator_roles)
        .authorizer(move |ctx: &ActionContext<'_>| match ctx.action {
            Nip29Action::CreateGroup { .. } => WriteDecision::Accept,
            _ if ctx.has_role(&admin_role) => WriteDecision::Accept,
            _ => WriteDecision::Reject("restricted: insufficient group permissions".into()),
        })
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given(
    expr = "a running NIP-29 relay requiring content {string} for group creation via custom ActionAuthorizer struct"
)]
async fn given_relay_with_struct_authorizer(w: &mut W, expected_content: String) {
    struct ContentTokenAuthorizer {
        expected: String,
    }
    impl ActionAuthorizer for ContentTokenAuthorizer {
        fn allow_action(&self, ctx: &ActionContext<'_>) -> WriteDecision {
            if matches!(ctx.action, Nip29Action::CreateGroup { .. })
                && ctx.event.content != self.expected
            {
                WriteDecision::Reject("restricted: custom struct authorizer rejected".into())
            } else {
                WriteDecision::Accept
            }
        }
    }

    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .authorizer(ContentTokenAuthorizer {
            expected: expected_content,
        })
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given(
    expr = "a running NIP-29 relay requiring content {string} for group creation via ActionAuthorizer closure"
)]
async fn given_relay_with_closure_authorizer(w: &mut W, expected_content: String) {
    reset_world_connection_state(w);
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .authorizer(move |ctx: &ActionContext<'_>| {
            if matches!(ctx.action, Nip29Action::CreateGroup { .. })
                && ctx.event.content != expected_content
            {
                WriteDecision::Reject("restricted: missing approval token".into())
            } else {
                WriteDecision::Accept
            }
        })
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given(expr = "a running NIP-29 relay using allow_action allowing only {string}")]
async fn given_relay_with_allow_action(w: &mut W, allowed_peer: String) {
    reset_world_connection_state(w);
    let allowed_pk = TestAccount::new(&allowed_peer).public_key();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .allow_action(move |ctx| ctx.actor == allowed_pk)
        .build()
        .unwrap();
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, None, false).await;
}

#[given(
    expr = "a running NIP-29 relay allowing CreateGroup only from {string} with NIP-11 info and auth"
)]
async fn given_tts29_relay(w: &mut W, daemon_name: String) {
    reset_world_connection_state(w);
    let daemon_pk = TestAccount::new(&daemon_name).public_key();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
    let signer = Arc::new(LocalSigner::generate());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), Arc::clone(&signer) as Arc<dyn Signer>)
        .authorizer(move |ctx: &ActionContext<'_>| match ctx.action {
            Nip29Action::CreateGroup { .. } => {
                if ctx.actor == daemon_pk {
                    WriteDecision::Accept
                } else {
                    WriteDecision::Reject("restricted: only daemon may create groups".into())
                }
            }
            _ => fava_relay_nip29::DefaultAuthorizer.allow_action(ctx),
        })
        .build()
        .unwrap();
    let info = RelayInfo {
        name: Some("TTS29 Group Relay".into()),
        supported_nips: Vec::new(),
        ..Default::default()
    };
    w.store = Some(store);
    w.relay_signer = Some(signer);
    start_relay(w, server, nip29, Some(info), true).await;
}

// ---------------------------------------------------------------------------
// Lifecycle & Management Action steps
// ---------------------------------------------------------------------------

#[when("an HTTP client requests NIP-11 metadata")]
async fn when_http_nip11(w: &mut W) {
    let client = reqwest::Client::new();
    let resp = client
        .get(w.http_url())
        .header("Accept", "application/nostr+json")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body = resp.bytes().await.unwrap();
    w.http_nip11 = Some(serde_json::from_slice(&body).unwrap());
}

#[then(expr = "the NIP-11 supported NIPs include {string}")]
fn then_nip11_supported_nips(w: &mut W, expected_csv: String) {
    let doc = w.http_nip11.as_ref().unwrap();
    let actual: Vec<u16> = serde_json::from_value(doc["supported_nips"].clone()).unwrap();
    let expected: Vec<u16> = parse_csv(&expected_csv)
        .into_iter()
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(actual, expected);
}

#[when(
    expr = "peer {string} connects, authenticates, and creates group {string} via 9007 at time {int}"
)]
async fn peer_auth_and_create(w: &mut W, peer: String, gid: String, ts: u64) {
    w.authenticate_peer(&peer).await;
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} connects and creates group {string} via 9007 at time {int}")]
#[when(expr = "peer {string} creates group {string} via 9007 at time {int}")]
async fn peer_create_group(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} connects and creates group {string} via 9007 labeled {string} at time {int}"
)]
#[when(expr = "peer {string} creates group {string} via 9007 labeled {string} at time {int}")]
async fn peer_create_group_labeled(w: &mut W, peer: String, gid: String, label: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} connects and creates group {string} via 9007 with content {string} at time {int}"
)]
#[when(expr = "peer {string} creates group {string} via 9007 with content {string} at time {int}")]
async fn peer_create_group_with_content(
    w: &mut W,
    peer: String,
    gid: String,
    content: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_GROUP,
        ts,
        &content,
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9000 putting {string} with roles {string} in {string} at time {int}"
)]
async fn peer_put_user(
    w: &mut W,
    peer: String,
    target: String,
    roles_csv: String,
    gid: String,
    ts: u64,
) {
    let target_pk = TestAccount::new(&target).public_key().to_hex();
    let mut p_cells = vec![target_pk];
    if !roles_csv.is_empty() {
        for cell in roles_csv.split(',') {
            p_cells.push(cell.to_owned());
        }
    }
    let ev = sign_event(
        &peer,
        KIND_GROUP_PUT_USER,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::custom("p", p_cells)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9000 putting {string} with roles {string} in {string} labeled {string} at time {int}"
)]
async fn peer_put_user_labeled(
    w: &mut W,
    peer: String,
    target: String,
    roles_csv: String,
    gid: String,
    label: String,
    ts: u64,
) {
    let target_pk = TestAccount::new(&target).public_key().to_hex();
    let mut p_cells = vec![target_pk];
    for cell in roles_csv.split(',') {
        p_cells.push(cell.to_owned());
    }
    let ev = sign_event(
        &peer,
        KIND_GROUP_PUT_USER,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::custom("p", p_cells)],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} submits 9002 replacing metadata on {string} with name {string} and child {string} at time {int}"
)]
async fn peer_edit_metadata_name_child(
    w: &mut W,
    peer: String,
    gid: String,
    name: String,
    child: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("name", [name]),
            Tag::custom("child", [child]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9002 making {string} closed at time {int}")]
async fn peer_make_closed(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("closed", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9002 making {string} private at time {int}")]
async fn peer_make_private(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("private", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9002 making {string} hidden and private at time {int}")]
async fn peer_make_hidden_private(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("hidden", [] as [&str; 0]),
            Tag::custom("private", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9002 making {string} hidden without private at time {int}")]
async fn peer_make_hidden_without_private(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("hidden", [] as [&str; 0]),
            Tag::custom("public", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9002 making {string} hidden, private, and restricted with supported_kinds {string} at time {int}"
)]
async fn peer_make_hidden_private_restricted_kinds(
    w: &mut W,
    peer: String,
    gid: String,
    kinds_csv: String,
    ts: u64,
) {
    let kinds: Vec<String> = parse_csv(&kinds_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("hidden", [] as [&str; 0]),
            Tag::custom("private", [] as [&str; 0]),
            Tag::custom("restricted", [] as [&str; 0]),
            Tag::custom("supported_kinds", kinds),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9002 making {string} restricted and closed with supported_kinds {string} at time {int}"
)]
async fn peer_make_restricted_closed_kinds(
    w: &mut W,
    peer: String,
    gid: String,
    kinds_csv: String,
    ts: u64,
) {
    let kinds: Vec<String> = parse_csv(&kinds_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("restricted", [] as [&str; 0]),
            Tag::custom("closed", [] as [&str; 0]),
            Tag::custom("supported_kinds", kinds),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9002 with contradictory private and public flags on {string} at time {int}"
)]
async fn peer_9002_contradictory_flags(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("private", [] as [&str; 0]),
            Tag::custom("public", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9002 with non-u16 supported_kinds {string} on {string} at time {int}"
)]
async fn peer_9002_bad_kinds(w: &mut W, peer: String, bad_kind: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("supported_kinds", [bad_kind]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9002 with empty supported_kinds on {string} at time {int}")]
async fn peer_9002_empty_kinds(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("supported_kinds", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9002 with valueless scalar tags and extra tag on {string} at time {int}"
)]
async fn peer_9002_valueless_and_extra(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("picture", [] as [&str; 0]),
            Tag::custom("about", [] as [&str; 0]),
            Tag::custom("child", [] as [&str; 0]),
            Tag::custom("x", ["extra-val"]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} connects and publishes kind {int} note {string} in {string} at time {int}"
)]
#[when(expr = "peer {string} publishes kind {int} note {string} in {string} at time {int}")]
async fn peer_publishes_kind_note(
    w: &mut W,
    peer: String,
    kind: u16,
    label: String,
    gid_csv: String,
    ts: u64,
) {
    let tags = parse_csv(&gid_csv)
        .into_iter()
        .map(|g| Tag::custom("h", [g]))
        .collect();
    let ev = sign_event(&peer, kind, ts, &label, tags).await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes kind {int} note {string} in {string} with empty previous tag at time {int}"
)]
async fn peer_publishes_empty_prev(
    w: &mut W,
    peer: String,
    kind: u16,
    label: String,
    gid: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        kind,
        ts,
        &label,
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("previous", [] as [&str; 0]),
        ],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes kind {int} note {string} in {string} with previous {string} at time {int}"
)]
async fn peer_publishes_literal_prev(
    w: &mut W,
    peer: String,
    kind: u16,
    label: String,
    gid: String,
    prev: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        kind,
        ts,
        &label,
        vec![Tag::custom("h", [gid]), Tag::custom("previous", [prev])],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes kind {int} note {string} in {string} with previous from {string} at time {int}"
)]
async fn peer_publishes_prev_from_labels(
    w: &mut W,
    peer: String,
    kind: u16,
    label: String,
    gid_csv: String,
    prev_labels: String,
    ts: u64,
) {
    let mut tags: Vec<Tag> = parse_csv(&gid_csv)
        .into_iter()
        .map(|g| Tag::custom("h", [g]))
        .collect();
    let prefixes: Vec<String> = parse_csv(&prev_labels)
        .into_iter()
        .map(|lbl| {
            let ev = &w.events[lbl];
            ev.id.to_hex()[..8].to_owned()
        })
        .collect();
    tags.push(Tag::custom("previous", prefixes));
    let ev = sign_event(&peer, kind, ts, &label, tags).await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} submits 9010 pinning {string} with a relay hint in {string} at time {int}"
)]
async fn peer_pin_with_hint(w: &mut W, peer: String, target_label: String, gid: String, ts: u64) {
    let target_id = w.events[&target_label].id;
    let ev = sign_event(
        &peer,
        KIND_GROUP_UPDATE_PIN_LIST,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("e", [target_id.to_hex(), "wss://hint.example".into()]),
        ],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9010 pinning {string} in {string} at time {int}")]
async fn peer_pin(w: &mut W, peer: String, target_label: String, gid: String, ts: u64) {
    let target_id = w.events[&target_label].id;
    let ev = sign_event(
        &peer,
        KIND_GROUP_UPDATE_PIN_LIST,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::event(target_id)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} connects, authenticates, and submits 9021 join request for {string} at time {int}"
)]
async fn peer_auth_and_join_no_code(w: &mut W, peer: String, gid: String, ts: u64) {
    w.authenticate_peer(&peer).await;
    peer_join_no_code(w, peer, gid, ts).await;
}

#[when(expr = "peer {string} connects and submits 9021 join request for {string} at time {int}")]
#[when(expr = "peer {string} submits 9021 join request for {string} at time {int}")]
async fn peer_join_no_code(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_JOIN_REQUEST,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9021 join request with code {string} for {string} at time {int}"
)]
async fn peer_join_with_code(w: &mut W, peer: String, code: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_JOIN_REQUEST,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::custom("code", [code])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} submits 9022 leave request for {string} at time {int}")]
async fn peer_leave(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_LEAVE_REQUEST,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9022 leave request for {string} labeled {string} at time {int}"
)]
async fn peer_leave_labeled(w: &mut W, peer: String, gid: String, label: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_LEAVE_REQUEST,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(expr = "peer {string} submits 9001 removing {string} from {string} at time {int}")]
async fn peer_remove_user(w: &mut W, peer: String, target: String, gid: String, ts: u64) {
    let target_pk = TestAccount::new(&target).public_key();
    let ev = sign_event(
        &peer,
        KIND_GROUP_REMOVE_USER,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::public_key(target_pk)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} republishes event {string}")]
async fn peer_republish(w: &mut W, peer: String, label: String) {
    let ev = w.events[&label].clone();
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes a client-authored kind 39000 event for {string} at time {int}"
)]
async fn peer_publishes_39000(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_METADATA,
        ts,
        "",
        vec![Tag::identifier(gid)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} publishes kind {int} event {string} without an h tag at time {int}")]
async fn peer_publishes_kind_without_h(w: &mut W, peer: String, kind: u16, label: String, ts: u64) {
    let ev = sign_event(&peer, kind, ts, &label, vec![]).await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes addressable kind {int} event {string} with d tag {string} in {string} at time {int}"
)]
async fn peer_publishes_addressable_in_group(
    w: &mut W,
    peer: String,
    kind: u16,
    label: String,
    d_tag: String,
    gid: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        kind,
        ts,
        &label,
        vec![Tag::custom("h", [gid]), Tag::identifier(d_tag)],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(expr = "peer {string} publishes a NIP-09 kind 5 event targeting {string} at time {int}")]
async fn peer_publishes_kind_5(w: &mut W, peer: String, target_label: String, ts: u64) {
    let target_id = w.events[&target_label].id;
    let ev = sign_event(
        &peer,
        KIND_EVENT_DELETION,
        ts,
        "",
        vec![Tag::event(target_id)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} publishes NIP-09 kind 5 {string} targeting {string} at time {int}")]
async fn peer_publishes_labeled_kind_5(
    w: &mut W,
    peer: String,
    label: String,
    target_label: String,
    ts: u64,
) {
    let target_id = w.events[&target_label].id;
    let ev = sign_event(
        &peer,
        KIND_EVENT_DELETION,
        ts,
        "",
        vec![Tag::event(target_id)],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes NIP-09 kind 5 {string} targeting coordinate of {string} at time {int}"
)]
async fn peer_publishes_labeled_kind_5_coord(
    w: &mut W,
    peer: String,
    label: String,
    target_label: String,
    ts: u64,
) {
    let coord = w.events[&target_label]
        .coordinate()
        .expect("target has coordinate");
    let ev = sign_event(
        &peer,
        KIND_EVENT_DELETION,
        ts,
        "",
        vec![Tag::coordinate(&coord, None)],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes NIP-09 kind 5 {string} targeting nonexistent event at time {int}"
)]
async fn peer_publishes_labeled_kind_5_missing(w: &mut W, peer: String, label: String, ts: u64) {
    let missing_id = EventId::from_byte_array([0xde; 32]);
    let ev = sign_event(
        &peer,
        KIND_EVENT_DELETION,
        ts,
        "",
        vec![Tag::event(missing_id)],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} publishes NIP-09 kind 5 {string} targeting 39000 coordinate for {string} at time {int}"
)]
async fn peer_publishes_labeled_kind_5_39000_coord(
    w: &mut W,
    peer: String,
    label: String,
    gid: String,
    ts: u64,
) {
    let relay_pk = w.nip29.as_ref().unwrap().relay_pubkey();
    let coord = fava_primitives::Coordinate::new(KIND_GROUP_METADATA, relay_pk).identifier(gid);
    let ev = sign_event(
        &peer,
        KIND_EVENT_DELETION,
        ts,
        "",
        vec![Tag::coordinate(&coord, None)],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(expr = "peer {string} submits kind 9000 without an h tag putting {string} at time {int}")]
async fn peer_submits_9000_without_h(w: &mut W, peer: String, target: String, ts: u64) {
    let target_pk = TestAccount::new(&target).public_key();
    let ev = sign_event(
        &peer,
        KIND_GROUP_PUT_USER,
        ts,
        "",
        vec![Tag::public_key(target_pk)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} publishes a kind 1 note without an h tag at time {int}")]
async fn peer_publishes_without_h(w: &mut W, peer: String, ts: u64) {
    let ev = sign_event(&peer, 1, ts, "orphan", vec![]).await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} publishes a multi-group 9002 event targeting {string} at time {int}")]
async fn peer_publishes_multi_h_9002(w: &mut W, peer: String, gid_csv: String, ts: u64) {
    let tags = parse_csv(&gid_csv)
        .into_iter()
        .map(|g| Tag::custom("h", [g]))
        .collect();
    let ev = sign_event(&peer, KIND_GROUP_EDIT_METADATA, ts, "", tags).await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9009 invite {string} with code {string} in {string} at time {int}"
)]
async fn peer_create_invite(
    w: &mut W,
    peer: String,
    label: String,
    code: String,
    gid: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_INVITE,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::custom("code", [code])],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} submits 9009 invite {string} with two distinct codes {string} in {string} at time {int}"
)]
async fn peer_create_invite_two_codes(
    w: &mut W,
    peer: String,
    label: String,
    codes_csv: String,
    gid: String,
    ts: u64,
) {
    let mut tags = vec![Tag::custom("h", [gid])];
    for c in parse_csv(&codes_csv) {
        tags.push(Tag::custom("code", [c]));
    }
    let ev = sign_event(&peer, KIND_GROUP_CREATE_INVITE, ts, "", tags).await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} submits 9009 invite {string} with code {string} and invalid expiration {string} in {string} at time {int}"
)]
async fn peer_create_invite_bad_exp(
    w: &mut W,
    peer: String,
    label: String,
    code: String,
    bad_exp: String,
    gid: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_INVITE,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("code", [code]),
            Tag::custom("expiration", [bad_exp]),
        ],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} submits 9009 invite {string} with code {string} and expiration {int} in {string} at time {int}"
)]
async fn peer_create_invite_with_exp(
    w: &mut W,
    peer: String,
    label: String,
    code: String,
    exp: u64,
    gid: String,
    ts: u64,
) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_CREATE_INVITE,
        ts,
        "",
        vec![
            Tag::custom("h", [gid]),
            Tag::custom("code", [code]),
            Tag::expiration(Timestamp::from_secs(exp)),
        ],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when(
    expr = "peer {string} connects and submits 9005 in {string} targeting {string} at time {int}"
)]
#[when(expr = "peer {string} submits 9005 in {string} targeting {string} at time {int}")]
async fn peer_9005_target(w: &mut W, peer: String, gid: String, target_label: String, ts: u64) {
    let target_id = w.events[&target_label].id;
    let ev = sign_event(
        &peer,
        KIND_GROUP_DELETE_EVENT,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::event(target_id)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(
    expr = "peer {string} submits 9005 in {string} targeting the 39000 metadata event of {string} at time {int}"
)]
async fn peer_9005_target_39000(w: &mut W, peer: String, gid: String, meta_gid: String, ts: u64) {
    let store = w.store.as_ref().unwrap();
    let relay_pk = w.nip29.as_ref().unwrap().relay_pubkey();
    let rows = store
        .query(
            &[FilterSnapshot::new()
                .author(relay_pk)
                .kind(KIND_GROUP_METADATA)
                .identifier(meta_gid)],
            None,
        )
        .unwrap();
    let state_id = rows.first().expect("39000 exists").id();
    let ev = sign_event(
        &peer,
        KIND_GROUP_DELETE_EVENT,
        ts,
        "",
        vec![Tag::custom("h", [gid]), Tag::event(state_id)],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} deletes group {string} via 9008 at time {int}")]
async fn peer_delete_group(w: &mut W, peer: String, gid: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_DELETE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, None, ev).await;
}

#[when(expr = "peer {string} deletes group {string} via 9008 labeled {string} at time {int}")]
async fn peer_delete_group_labeled(w: &mut W, peer: String, gid: String, label: String, ts: u64) {
    let ev = sign_event(
        &peer,
        KIND_GROUP_DELETE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [gid])],
    )
    .await;
    w.publish_and_record(&peer, Some(&label), ev).await;
}

#[when("the SQLite NIP-29 relay is restarted")]
async fn restart_sqlite_relay(w: &mut W) {
    w.peers.clear();
    if let Some(handle) = w.handle.take() {
        handle.shutdown().await;
    }
    w.nip29 = None;
    w.store = None;

    let dir = w.sqlite_dir.as_ref().unwrap();
    let backend = SqliteStoreBackend::open(dir.path().join("relay.sqlite")).unwrap();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
    let signer = Arc::clone(w.relay_signer.as_ref().unwrap());
    let server = RelayServer::builder(Arc::clone(&store));
    let nip29 = Nip29Relay::builder(server.store(), signer as Arc<dyn Signer>)
        .build()
        .unwrap();
    w.store = Some(store);
    start_relay(w, server, nip29, None, false).await;
}

// ---------------------------------------------------------------------------
// Subscriptions & Access-Flag steps
// ---------------------------------------------------------------------------

#[given(expr = "peer {string} connects and subscribes {string} to relay state kinds")]
async fn peer_sub_state_kinds(w: &mut W, peer: String, sub_id: String) {
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kinds([
            KIND_GROUP_METADATA,
            KIND_GROUP_ADMINS,
            KIND_GROUP_MEMBERS,
            KIND_GROUP_ROLES,
            KIND_GROUP_PINS,
        ])],
    })
    .await;
    p.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} connects without authenticating and subscribes {string} to all kinds")]
#[given(
    expr = "peer {string} connects without authenticating and subscribes {string} to all kinds"
)]
async fn peer_unauth_sub_all(w: &mut W, peer: String, sub_id: String) {
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new()],
    })
    .await;
    p.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} connects without authenticating")]
async fn peer_connect_unauth(w: &mut W, peer: String) {
    w.ensure_peer(&peer).await;
}

#[when(expr = "peer {string} connects and authenticates")]
#[when(expr = "peer {string} authenticates via NIP-42")]
async fn peer_auth(w: &mut W, peer: String) {
    w.authenticate_peer(&peer).await;
}

#[when(expr = "peer {string} sends REQ {string} for #h {string}")]
async fn peer_req_h(w: &mut W, peer: String, sub_id: String, gid: String) {
    let h = SingleLetterTag::from_char('h').unwrap();
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id,
        filters: vec![FilterSnapshot::new().custom_tag(h, gid)],
    })
    .await;
}

#[when(expr = "peer {string} connects, authenticates, and subscribes {string} for #h {string}")]
async fn peer_auth_req_h(w: &mut W, peer: String, sub_id: String, gid: String) {
    w.authenticate_peer(&peer).await;
    let h = SingleLetterTag::from_char('h').unwrap();
    let p = w.peer_mut(&peer);
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id,
        filters: vec![FilterSnapshot::new().custom_tag(h, gid)],
    })
    .await;
}

#[when(expr = "peer {string} queries 39000 metadata for {string} in sub {string}")]
async fn peer_query_39000(w: &mut W, peer: String, gid: String, sub_id: String) {
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![
            FilterSnapshot::new()
                .kind(KIND_GROUP_METADATA)
                .identifier(gid),
        ],
    })
    .await;
    let rows = p.collect_until_eose(&sub_id).await;
    w.sub_results.insert((peer, sub_id), rows);
}

#[when(expr = "peer {string} subscribes {string} to all kinds")]
async fn peer_sub_all(w: &mut W, peer: String, sub_id: String) {
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new()],
    })
    .await;
    let rows = p.collect_until_eose(&sub_id).await;
    w.sub_results.insert((peer, sub_id), rows);
}

#[when(expr = "peer {string} queries #h {string} in sub {string}")]
async fn peer_query_h(w: &mut W, peer: String, gid: String, sub_id: String) {
    let h = SingleLetterTag::from_char('h').unwrap();
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().custom_tag(h, gid)],
    })
    .await;
    let rows = p.collect_until_eose(&sub_id).await;
    w.sub_results.insert((peer, sub_id), rows);
}

#[when(expr = "peer {string} queries kind {int} in sub {string}")]
async fn peer_query_kind(w: &mut W, peer: String, kind: u16, sub_id: String) {
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
    let rows = p.collect_until_eose(&sub_id).await;
    w.sub_results.insert((peer, sub_id), rows);
}

#[when(expr = "peer {string} queries kind 9009 for {string} in sub {string}")]
async fn peer_query_9009(w: &mut W, peer: String, gid: String, sub_id: String) {
    let h = SingleLetterTag::from_char('h').unwrap();
    let p = w.ensure_peer(&peer).await;
    p.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![
            FilterSnapshot::new()
                .kind(KIND_GROUP_CREATE_INVITE)
                .custom_tag(h, gid),
        ],
    })
    .await;
    let rows = p.collect_until_eose(&sub_id).await;
    w.sub_results.insert((peer, sub_id), rows);
}

// ---------------------------------------------------------------------------
// Concurrency steps
// ---------------------------------------------------------------------------

#[when(
    expr = "peers {string} and {string} concurrently submit 9007 for group {string} at time {int}"
)]
async fn concurrent_9007(w: &mut W, p1: String, p2: String, gid: String, ts: u64) {
    let url = w.url();
    let e1 = sign_event(
        &p1,
        KIND_GROUP_CREATE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [&gid])],
    )
    .await;
    let e2 = sign_event(
        &p2,
        KIND_GROUP_CREATE_GROUP,
        ts,
        "",
        vec![Tag::custom("h", [&gid])],
    )
    .await;
    let (r1, r2) = tokio::join!(
        send_single_event_ws(&url, e1),
        send_single_event_ws(&url, e2)
    );
    w.race_results = vec![r1, r2];
}

#[when(
    expr = "{string} submits 9001 removing {string} concurrently with {string} submitting 9002 editing {string} name to {string} at time {int}"
)]
async fn concurrent_9001_vs_9002(
    w: &mut W,
    admin: String,
    target: String,
    editor: String,
    gid: String,
    new_name: String,
    ts: u64,
) {
    let url = w.url();
    let target_pk = TestAccount::new(&target).public_key();
    let remove_ev = sign_event(
        &admin,
        KIND_GROUP_REMOVE_USER,
        ts,
        "",
        vec![Tag::custom("h", [&gid]), Tag::public_key(target_pk)],
    )
    .await;
    let edit_ev = sign_event(
        &editor,
        KIND_GROUP_EDIT_METADATA,
        ts,
        "",
        vec![Tag::custom("h", [&gid]), Tag::custom("name", [new_name])],
    )
    .await;
    let (r1, r2) = tokio::join!(
        send_single_event_ws(&url, remove_ev),
        send_single_event_ws(&url, edit_ev)
    );
    w.race_results = vec![r1, r2];
}

async fn send_single_event_ws(url: &str, ev: Event) -> (bool, String) {
    let (mut ws, _) = connect_async(url).await.unwrap();
    let id = ev.id;
    let text = encode_client_message(&ClientMessage::Event(ev)).unwrap();
    ws.send(Message::Text(text.into())).await.unwrap();
    loop {
        let Some(Ok(Message::Text(txt))) = ws.next().await else {
            panic!("closed before OK");
        };
        if let Some(RelayMessage::Ok {
            event_id,
            accepted,
            message,
        }) = decode_relay_message(txt.as_str()).unwrap()
            && event_id == id
        {
            return (accepted, message);
        }
    }
}

// ---------------------------------------------------------------------------
// Fava + SimpleGroup interop steps
// ---------------------------------------------------------------------------

fn build_fava_client(accounts: &[&str], fallback: Option<&str>) -> Fava {
    let mut signers: BTreeMap<PublicKey, Arc<dyn Signer>> = BTreeMap::new();
    for name in accounts {
        let acc = TestAccount::new(name);
        signers.insert(acc.public_key(), acc.signer());
    }
    let fallback_signer: Option<Arc<dyn Signer>> =
        fallback.map(|name| TestAccount::new(name).signer() as Arc<dyn Signer>);
    let auth_policy = PreparedAuthPolicy::from_arc(Arc::new(SessionAuthPolicy {
        signers,
        fallback: fallback_signer,
    }));
    let store = MemoryPublicationStore::new();
    let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::new(
        NonZeroUsize::new(1000).unwrap(),
    )));
    let pool = FavaRelayPools::builder(Arc::new(WebSocketTransport::new()));
    Fava::builder(store, cache, pool)
        .auth_policies([auth_policy])
        .build()
        .unwrap()
}

async fn wait_publish_status(
    fava: &Fava,
    start: impl FnOnce() -> Option<String>,
    relay: &RelayUrl,
    builder: fava::PublishBuilder,
) -> String {
    let _ = start;
    let id = builder.start().unwrap();
    let mut live = fava.publication(id).expect("publication exists");
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let snap = live.snapshot();
            if let Some(delivery) = snap
                .record
                .deliveries()
                .into_iter()
                .find(|d| &d.relay == relay && d.answer.is_some())
            {
                return delivery.status();
            }
            live.changed().await.expect("publication live");
        }
    })
    .await
    .expect("timed out waiting for Fava publish answer")
}

#[when(expr = "outsider {string} runs SimpleGroup create_group for {string} via Fava")]
async fn fava_outsider_create_group(w: &mut W, name: String, gid: String) {
    let url = w.url();
    let fava = build_fava_client(&[&name], Some(&name));
    fava.log_in(TestAccount::new(&name).signer());
    let group = SimpleGroup::new(&gid, [url.as_str()]).unwrap();
    let relay = group.relays()[0].clone();
    let status = wait_publish_status(
        &fava,
        || None,
        &relay,
        group.publish(&fava, group.create_group()),
    )
    .await;
    w.fava_answers.insert(name.clone(), status);
    w.fava_clients.insert(name, fava);
}

#[when(
    expr = "daemon {string} runs the tts29 bootstrap for {string} promoting owner {string} and member {string}"
)]
async fn fava_tts29_bootstrap(
    w: &mut W,
    daemon: String,
    gid: String,
    owner: String,
    member: String,
) {
    let url = w.url();
    let fava = build_fava_client(&[&daemon], Some(&daemon));
    fava.log_in(TestAccount::new(&daemon).signer());
    let group = SimpleGroup::new(&gid, [url.as_str()]).unwrap();
    let relay = group.relays()[0].clone();

    let owner_pk = TestAccount::new(&owner).public_key();
    let member_pk = TestAccount::new(&member).public_key();

    let a1 = wait_publish_status(
        &fava,
        || None,
        &relay,
        group.publish(&fava, group.create_group()),
    )
    .await;
    let a2 = wait_publish_status(
        &fava,
        || None,
        &relay,
        group.publish(&fava, group.put_user(owner_pk, ["admin"])),
    )
    .await;
    let a3 = wait_publish_status(
        &fava,
        || None,
        &relay,
        group.publish(
            &fava,
            group.put_user(member_pk, std::iter::empty::<String>()),
        ),
    )
    .await;

    w.bootstrap_answers = vec![a1, a2, a3];
    w.fava_clients.insert(daemon, fava);
}

#[when(expr = "{string} edits {string} metadata via SimpleGroup to be private and restricted")]
async fn fava_owner_edit_metadata(w: &mut W, owner: String, gid: String) {
    let url = w.url();
    let fava = build_fava_client(&[&owner], Some(&owner));
    fava.log_in(TestAccount::new(&owner).signer());
    let group = SimpleGroup::new(&gid, [url.as_str()]).unwrap();
    let relay = group.relays()[0].clone();

    let edit = group
        .edit_metadata(None)
        .name(Some("TTS29 Private Room".into()))
        .private(true)
        .restricted(true);
    let status = wait_publish_status(&fava, || None, &relay, group.publish(&fava, edit)).await;
    w.fava_answers.insert(format!("{owner}-edit"), status);
    w.fava_clients.insert(owner, fava);
}

#[when(
    expr = "{string} authenticates via Fava, subscribes to {string} kind 9 content, and publishes {string}"
)]
async fn fava_member_sub_and_publish(w: &mut W, member: String, gid: String, text: String) {
    let url = w.url();
    let fava = build_fava_client(&[&member], Some(&member));
    fava.log_in(TestAccount::new(&member).signer());
    let group = SimpleGroup::new(&gid, [url.as_str()]).unwrap();
    let relay = group.relays()[0].clone();

    let (tx, rx) = mpsc::unbounded_channel();
    let sub = group
        .content_subscribe(&fava, |f| f.kinds(9))
        .on_change(move |change| {
            for ev in change.added_or_updated {
                let _ = tx.send((*ev).clone());
            }
        })
        .start();

    let status = wait_publish_status(
        &fava,
        || None,
        &relay,
        group.publish(&fava, EventBuilder::new().kind(9).set_content(text)),
    )
    .await;
    assert!(
        status.starts_with("accepted"),
        "member publish failed: {status}"
    );
    w.content_sub = Some(sub);
    w.content_rx = Some(rx);
    w.fava_clients.insert(member, fava);
}

// ---------------------------------------------------------------------------
// Assertion steps
// ---------------------------------------------------------------------------

#[then(expr = "peer {string} receives OK true with empty message for the last event")]
fn then_ok_true_last(w: &mut W, _peer: String) {
    let (ok, msg) = &w.last_ok["_last"];
    assert!(ok, "expected OK true, got false: {msg}");
    assert_eq!(msg, "");
}

#[then(expr = "peer {string} receives OK true with empty message for {string}")]
fn then_ok_true_label(w: &mut W, _peer: String, label: String) {
    let (ok, msg) = &w.last_ok[&label];
    assert!(ok, "expected OK true for {label}, got false: {msg}");
    assert_eq!(msg, "");
}

#[then(expr = "peer {string} receives OK true with prefix {string} for {string}")]
fn then_ok_true_prefix(w: &mut W, _peer: String, prefix: String, label: String) {
    let (ok, msg) = &w.last_ok[&label];
    assert!(ok, "expected OK true for {label}, got false: {msg}");
    assert!(
        msg.starts_with(&prefix),
        "expected prefix {prefix}, got {msg}"
    );
}

#[then(expr = "peer {string} receives OK false with prefix {string} for the last event")]
fn then_ok_false_prefix_last(w: &mut W, _peer: String, prefix: String) {
    let (ok, msg) = &w.last_ok["_last"];
    assert!(!ok, "expected OK false, got true: {msg}");
    assert!(
        msg.starts_with(&prefix),
        "expected prefix {prefix}, got {msg}"
    );
}

#[then(expr = "peer {string} receives OK false with prefix {string} for {string}")]
fn then_ok_false_prefix_label(w: &mut W, _peer: String, prefix: String, label: String) {
    let (ok, msg) = &w.last_ok[&label];
    assert!(!ok, "expected OK false for {label}, got true: {msg}");
    assert!(
        msg.starts_with(&prefix),
        "expected prefix {prefix}, got {msg}"
    );
}

#[then(expr = "peer {string} receives OK false with exact message {string} for the last event")]
fn then_ok_false_exact_last(w: &mut W, _peer: String, expected: String) {
    let (ok, msg) = &w.last_ok["_last"];
    assert!(!ok, "expected OK false, got true: {msg}");
    assert_eq!(msg, &expected);
}

#[then(expr = "peer {string} receives OK false with exact message {string} for {string}")]
fn then_ok_false_exact_label(w: &mut W, _peer: String, expected: String, label: String) {
    let (ok, msg) = &w.last_ok[&label];
    assert!(!ok, "expected OK false for {label}, got true: {msg}");
    assert_eq!(msg, &expected);
}

#[then(
    expr = "the relay inspection shows group {string} with member {string} holding roles {string}"
)]
#[then(expr = "the relay inspection shows member {string} in {string} holding roles {string}")]
fn then_inspection_member_roles(w: &mut W, first: String, second: String, roles_csv: String) {
    let nip29 = w.nip29.as_ref().unwrap();
    // Support both argument orders used in feature sentences cleanly:
    let (gid, member) = if nip29.group(&first).is_some() {
        (&first, &second)
    } else {
        (&second, &first)
    };
    let pk = TestAccount::new(member).public_key();
    let expected: Vec<String> = parse_csv(&roles_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(nip29.member_roles(gid, &pk), Some(expected));
}

#[then(expr = "a cloned Nip29Relay handle also sees group {string} with member {string}")]
fn then_clone_sees_group(w: &mut W, gid: String, member: String) {
    let cloned = w.nip29.as_ref().unwrap().clone();
    let pk = TestAccount::new(&member).public_key();
    assert!(cloned.is_member(&gid, &pk));
    assert!(cloned.groups().iter().any(|g| g.id == gid));
}

#[then(expr = "peer {string} receives state events {string} for {string}")]
async fn then_peer_receives_state_events(w: &mut W, peer: String, kinds_csv: String, gid: String) {
    let expected: BTreeSet<u16> = parse_csv(&kinds_csv)
        .into_iter()
        .map(|k| k.parse().unwrap())
        .collect();
    let relay_pk = w.nip29.as_ref().unwrap().relay_pubkey();
    let p = w.peer_mut(&peer);
    let mut seen = BTreeSet::new();
    while seen.len() < expected.len() {
        let ev = p.wait_event("state-sub").await;
        assert_eq!(ev.pubkey, relay_pk);
        if ev
            .tags
            .iter()
            .any(|t| t.kind() == "d" && t.content() == Some(&gid))
        {
            seen.insert(ev.kind);
        }
    }
    assert_eq!(seen, expected);
}

#[then(
    expr = "the latest relay state for {string} kind {int} has created_at strictly greater than {int}"
)]
fn then_latest_state_created_gt(w: &mut W, gid: String, kind: u16, floor: u64) {
    let store = w.store.as_ref().unwrap();
    let relay_pk = w.nip29.as_ref().unwrap().relay_pubkey();
    let rows = store
        .query(
            &[FilterSnapshot::new()
                .author(relay_pk)
                .kind(kind)
                .identifier(gid)],
            None,
        )
        .unwrap();
    let ev = &rows.first().expect("state event stored").event;
    assert!(
        ev.created_at.as_secs() > floor,
        "expected created_at > {floor}, got {}",
        ev.created_at.as_secs()
    );
}

#[then(expr = "the relay inspection shows group {string} named {string} with children {string}")]
fn then_inspection_name_children(w: &mut W, gid: String, name: String, children_csv: String) {
    let snap = w.nip29.as_ref().unwrap().group(&gid).expect("group exists");
    assert_eq!(snap.metadata.name.as_deref(), Some(name.as_str()));
    let expected: Vec<String> = parse_csv(&children_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(snap.metadata.children, expected);
}

#[then(expr = "the relay inspection shows group {string} has {int} pins")]
fn then_inspection_pins_count(w: &mut W, gid: String, count: usize) {
    let snap = w.nip29.as_ref().unwrap().group(&gid).expect("group exists");
    assert_eq!(snap.pins.len(), count);
}

#[then(expr = "the relay inspection shows group {string} has member {string}")]
fn then_inspection_has_member(w: &mut W, gid: String, member: String) {
    let pk = TestAccount::new(&member).public_key();
    assert!(w.nip29.as_ref().unwrap().is_member(&gid, &pk));
}

#[then(expr = "the relay inspection shows group {string} does not have member {string}")]
fn then_inspection_not_member(w: &mut W, gid: String, member: String) {
    let pk = TestAccount::new(&member).public_key();
    assert!(!w.nip29.as_ref().unwrap().is_member(&gid, &pk));
}

#[then(expr = "the relay inspection shows group {string} has active invite {string}")]
fn then_inspection_has_invite(w: &mut W, gid: String, code: String) {
    let snap = w.nip29.as_ref().unwrap().group(&gid).expect("group exists");
    assert!(snap.active_invites.contains(&code));
}

#[then(expr = "the relay inspection shows group {string} does not have active invite {string}")]
fn then_inspection_no_invite(w: &mut W, gid: String, code: String) {
    let snap = w.nip29.as_ref().unwrap().group(&gid).expect("group exists");
    assert!(!snap.active_invites.contains(&code));
}

#[then(expr = "the relay inspection shows group {string} does not exist")]
fn then_inspection_group_absent(w: &mut W, gid: String) {
    assert!(w.nip29.as_ref().unwrap().group(&gid).is_none());
}

#[then(expr = "peer {string} receives CLOSED for {string} with prefix {string}")]
async fn then_peer_closed_prefix(w: &mut W, peer: String, sub_id: String, prefix: String) {
    let msg = w.peer_mut(&peer).wait_closed(&sub_id).await;
    assert!(
        msg.starts_with(&prefix),
        "expected CLOSED prefix {prefix}, got {msg}"
    );
}

#[then(expr = "peer {string} receives {int} event on sub {string}")]
#[then(expr = "peer {string} receives {int} events and EOSE on sub {string}")]
fn then_peer_sub_count(w: &mut W, peer: String, count: usize, sub_id: String) {
    let rows = &w.sub_results[&(peer, sub_id)];
    assert_eq!(rows.len(), count);
}

#[then(expr = "peer {string} receives {int} kind {int} events on sub {string}")]
fn then_peer_sub_kind_count(w: &mut W, peer: String, count: usize, kind: u16, sub_id: String) {
    let rows = &w.sub_results[&(peer, sub_id)];
    let matching = rows.iter().filter(|e| e.kind == kind).count();
    assert_eq!(matching, count);
}

#[then(expr = "peer {string} receives event {string} on sub {string}")]
fn then_peer_sub_contains_event(w: &mut W, peer: String, label: String, sub_id: String) {
    let expected_id = w.events[&label].id;
    let rows = &w.sub_results[&(peer, sub_id)];
    assert!(rows.iter().any(|e| e.id == expected_id));
}

#[then(expr = "peer {string} receives live event {string} on sub {string}")]
async fn then_peer_live_event(w: &mut W, peer: String, label: String, sub_id: String) {
    let expected_id = w.events[&label].id;
    let ev = w.peer_mut(&peer).wait_event(&sub_id).await;
    assert_eq!(ev.id, expected_id);
}

#[then(
    expr = "peer {string} receives no hidden state or management events for {string} on sub {string}"
)]
async fn then_no_hidden_events(w: &mut W, peer: String, gid: String, sub_id: String) {
    let p = w.peer_mut(&peer);
    p.drain_briefly(&sub_id).await;
    let events = p.sub_events.get(&sub_id).cloned().unwrap_or_default();
    let leaked = events.iter().any(|ev| {
        ev.tags
            .iter()
            .any(|t| (t.kind() == "d" || t.kind() == "h") && t.content() == Some(&gid))
            && (fava_relay_nip29::is_group_state_kind(ev.kind)
                || fava_relay_nip29::is_group_management_kind(ev.kind))
    });
    assert!(!leaked, "hidden group {gid} leaked state/management event");
}

#[then(expr = "{string} and {string} failed with identical restricted message")]
fn then_identical_restricted(w: &mut W, lbl_a: String, lbl_b: String) {
    let (ok_a, msg_a) = &w.last_ok[&lbl_a];
    let (ok_b, msg_b) = &w.last_ok[&lbl_b];
    assert!(!ok_a && !ok_b);
    assert!(msg_a.starts_with("restricted:"), "unexpected {msg_a}");
    assert_eq!(msg_a, msg_b);
}

#[then(expr = "{string} and {string} received identical OK responses")]
fn then_identical_ok(w: &mut W, lbl_a: String, lbl_b: String) {
    assert_eq!(w.last_ok[&lbl_a], w.last_ok[&lbl_b]);
}

#[then(expr = "peer {string} did not receive live event {string} on sub {string}")]
async fn then_did_not_receive_live(w: &mut W, peer: String, label: String, sub_id: String) {
    let target_id = w.events[&label].id;
    let p = w.peer_mut(&peer);
    p.drain_briefly(&sub_id).await;
    let events = p.sub_events.get(&sub_id).cloned().unwrap_or_default();
    assert!(
        !events.iter().any(|ev| ev.id == target_id),
        "live broadcast leaked deleted group event {label}"
    );
}

#[then(expr = "exactly {int} concurrent action succeeded and {int} failed with prefix {string}")]
fn then_concurrent_outcome(w: &mut W, wins: usize, losses: usize, prefix: String) {
    let ok_count = w.race_results.iter().filter(|(ok, _)| *ok).count();
    let fail_msgs: Vec<&str> = w
        .race_results
        .iter()
        .filter(|(ok, _)| !*ok)
        .map(|(_, msg)| msg.as_str())
        .collect();
    assert_eq!(ok_count, wins);
    assert_eq!(fail_msgs.len(), losses);
    for msg in fail_msgs {
        assert!(msg.starts_with(&prefix), "expected {prefix}, got {msg}");
    }
}

#[then(expr = "the relay inspection shows group {string} has exactly {int} member")]
fn then_group_member_count(w: &mut W, gid: String, count: usize) {
    let snap = w.nip29.as_ref().unwrap().group(&gid).expect("group exists");
    assert_eq!(snap.members.len(), count);
}

#[then(expr = "the 9001 removal succeeded and group {string} state matches the serialized outcome")]
fn then_9001_vs_9002_serialized(w: &mut W, gid: String) {
    let (remove_ok, remove_msg) = &w.race_results[0];
    assert!(remove_ok, "9001 removal failed: {remove_msg}");
    let (edit_ok, edit_msg) = &w.race_results[1];
    let snap = w.nip29.as_ref().unwrap().group(&gid).expect("group exists");
    assert!(!snap.is_member(&TestAccount::new("bob").public_key()));
    if *edit_ok {
        assert_eq!(snap.metadata.name.as_deref(), Some("By Bob"));
    } else {
        assert!(edit_msg.starts_with("restricted:"), "unexpected {edit_msg}");
        assert_eq!(snap.metadata.name, None);
    }
}

#[then("Mallory's CreateGroup publication is refused by the relay")]
fn then_mallory_refused(w: &mut W) {
    let status = w.fava_answers.get("mallory").expect("mallory status");
    assert!(
        status.starts_with("refused: restricted:"),
        "expected refused restricted, got {status}"
    );
}

#[then("the daemon bootstrap publications all succeed")]
fn then_bootstrap_succeeds(w: &mut W) {
    assert_eq!(w.bootstrap_answers.len(), 3);
    for status in &w.bootstrap_answers {
        assert!(
            status.starts_with("accepted"),
            "bootstrap answer failed: {status}"
        );
    }
}

#[then(
    expr = "Fava reads {string} metadata, admins, and members signed by the relay pubkey with strictly increasing timestamps"
)]
async fn then_fava_reads_tts29_state(w: &mut W, gid: String) {
    let url = w.url();
    let fava = &w.fava_clients["daemon"];
    let relay_pk = w.nip29.as_ref().unwrap().relay_pubkey();
    let group = SimpleGroup::new(&gid, [url.as_str()]).unwrap();

    let mut meta_live = group
        .metadata(fava)
        .into_iter()
        .next()
        .unwrap()
        .1
        .start()
        .live();
    let mut admins_live = group
        .admins(fava)
        .into_iter()
        .next()
        .unwrap()
        .1
        .start()
        .live();
    let mut members_live = group
        .members(fava)
        .into_iter()
        .next()
        .unwrap()
        .1
        .start()
        .live();

    tokio::time::timeout(TIMEOUT, async {
        while meta_live.snapshot().is_none() {
            meta_live.changed().await.unwrap();
        }
        while admins_live
            .snapshot()
            .as_ref()
            .as_ref()
            .is_none_or(|a| a.admins.len() < 2)
        {
            admins_live.changed().await.unwrap();
        }
        while members_live
            .snapshot()
            .as_ref()
            .as_ref()
            .is_none_or(|m| m.members.len() < 3)
        {
            members_live.changed().await.unwrap();
        }
    })
    .await
    .unwrap();

    let meta = meta_live.snapshot().as_ref().as_ref().unwrap().clone();
    let admins = admins_live.snapshot().as_ref().as_ref().unwrap().clone();
    let members = members_live.snapshot().as_ref().as_ref().unwrap().clone();
    assert_eq!(meta.relay_pubkey, relay_pk);
    assert_eq!(admins.relay_pubkey, relay_pk);
    assert_eq!(members.relay_pubkey, relay_pk);
    assert_eq!(admins.admins.len(), 2);
    assert_eq!(members.members.len(), 3);

    let store = w.store.as_ref().unwrap();
    let ev_39000 = store
        .query(&[FilterSnapshot::new().id(meta.event_id)], None)
        .unwrap();
    let ev_39001 = store
        .query(&[FilterSnapshot::new().id(admins.event_id)], None)
        .unwrap();
    let ev_39002 = store
        .query(&[FilterSnapshot::new().id(members.event_id)], None)
        .unwrap();
    assert!(ev_39001[0].event.created_at > ev_39000[0].event.created_at);
    assert!(ev_39002[0].event.created_at > ev_39001[0].event.created_at);
}

#[then(expr = "{string} metadata edit publication succeeds")]
fn then_owner_edit_succeeds(w: &mut W, owner: String) {
    let status = w
        .fava_answers
        .get(&format!("{owner}-edit"))
        .expect("edit status");
    assert!(status.starts_with("accepted"), "edit failed: {status}");
}

#[then(expr = "{string} receives the live kind 9 message {string}")]
async fn then_member_receives_kind_9(w: &mut W, _member: String, expected_text: String) {
    let rx = w.content_rx.as_mut().unwrap();
    let ev = tokio::time::timeout(TIMEOUT, async {
        loop {
            let ev = rx.recv().await.expect("subscription channel open");
            if ev.content == expected_text {
                return ev;
            }
        }
    })
    .await
    .expect("timed out waiting for kind 9 event");
    assert_eq!(ev.kind, 9);
}

#[then(expr = "outsider {string} publishing kind 9 to {string} via Fava is refused")]
async fn then_outsider_kind_9_refused(w: &mut W, name: String, gid: String) {
    let url = w.url();
    let fava = &w.fava_clients[&name];
    let group = SimpleGroup::new(&gid, [url.as_str()]).unwrap();
    let relay = group.relays()[0].clone();
    let status = wait_publish_status(
        fava,
        || None,
        &relay,
        group.publish(fava, EventBuilder::new().kind(9).set_content("intrude")),
    )
    .await;
    assert!(
        status.starts_with("refused: restricted:"),
        "expected refusal, got {status}"
    );
}

#[then("HTTP NIP-11 metadata on the relay lists NIP-29 in supported_nips")]
async fn then_http_nip11_lists_29(w: &mut W) {
    let body = reqwest::Client::new()
        .get(w.http_url())
        .header("Accept", "application/nostr+json")
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let nips: Vec<u16> = serde_json::from_value(doc["supported_nips"].clone()).unwrap();
    assert!(nips.contains(&29), "NIP-11 missing 29: {nips:?}");
}

#[tokio::main]
async fn main() {
    let features =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(features).await;
}
