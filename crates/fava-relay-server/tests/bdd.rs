use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, mpsc as std_mpsc};
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{
    ClientMessage, Coordinate, Event, EventId, FilterSnapshot, KIND_AUTH, KIND_EVENT_DELETION,
    KIND_TEXT_NOTE, PublicKey, RelayMessage, Signature, Tag, Timestamp, decode_relay_message,
    encode_client_message, is_ephemeral,
};
use fava_relay_server::{
    AuthConfig, ConnectionContext, ReadDecision, RelayHandle, RelayInfo, RelayPolicy, RelayServer,
    StoredEffects, WriteDecision, WriteEffects,
};
use fava_test_support::TestAccount;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const TIMEOUT: Duration = Duration::from_secs(5);
const STRESS_TIMEOUT: Duration = Duration::from_secs(30);

type WsClient = WebSocketStream<MaybeTlsStream<TcpStream>>;

// ---------------------------------------------------------------------------
// Custom StoreBackends for BDD edge-case scenarios
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct SimulatedError;

impl fmt::Display for SimulatedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("simulated storage backend failure")
    }
}

impl std::error::Error for SimulatedError {}

#[derive(Clone)]
struct FailingBackend;

impl StoreBackend for FailingBackend {
    type Error = SimulatedError;

    fn write(&self, _changes: &[EventChange]) -> Result<(), Self::Error> {
        Err(SimulatedError)
    }

    fn stop(&self, _stopped: &Event, _unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        Err(SimulatedError)
    }

    fn read(&self, _filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        Err(SimulatedError)
    }

    fn latest(&self, _coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        Err(SimulatedError)
    }

    fn is_deleted(&self, _id: &EventId, _author: &PublicKey) -> Result<bool, Self::Error> {
        Err(SimulatedError)
    }

    fn count(&self) -> Result<u64, Self::Error> {
        Err(SimulatedError)
    }
}

#[derive(Clone)]
struct GatedReadBackend {
    inner: MemoryStoreBackend,
    armed: Arc<AtomicBool>,
    entered: std_mpsc::Sender<()>,
    release: Arc<StdMutex<std_mpsc::Receiver<()>>>,
}

impl StoreBackend for GatedReadBackend {
    type Error = std::convert::Infallible;

    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
        self.inner.write(changes)
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        self.inner.stop(stopped, unmark)
    }

    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        let rows = self.inner.read(filters)?;
        let is_non_id_query = filters.iter().all(|filter| filter.ids.is_none());
        if is_non_id_query && self.armed.swap(false, Ordering::AcqRel) {
            let _ = self.entered.send(());
            let _ = self.release.lock().unwrap().recv();
        }
        Ok(rows)
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        self.inner.latest(coordinate)
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.inner.is_deleted(id, author)
    }

    fn count(&self) -> Result<u64, Self::Error> {
        self.inner.count()
    }
}

#[derive(Clone)]
struct DelayedWriteBackend {
    inner: MemoryStoreBackend,
    delay: Duration,
}

impl StoreBackend for DelayedWriteBackend {
    type Error = std::convert::Infallible;

    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
        std::thread::sleep(self.delay);
        self.inner.write(changes)
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        self.inner.stop(stopped, unmark)
    }

    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        self.inner.read(filters)
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        self.inner.latest(coordinate)
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.inner.is_deleted(id, author)
    }

    fn count(&self) -> Result<u64, Self::Error> {
        self.inner.count()
    }
}

// ---------------------------------------------------------------------------
// Custom Policies for BDD scenarios
// ---------------------------------------------------------------------------

struct AllowedAuthorsPolicy {
    allowed: BTreeSet<PublicKey>,
}

#[async_trait::async_trait]
impl RelayPolicy for AllowedAuthorsPolicy {
    async fn on_write(&self, _ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        if self.allowed.contains(&event.pubkey) {
            WriteDecision::Accept
        } else {
            WriteDecision::Reject("restricted: author not allowed".into())
        }
    }
}

struct RejectKindReqPolicy {
    blocked_kind: u16,
    reason: String,
}

#[async_trait::async_trait]
impl RelayPolicy for RejectKindReqPolicy {
    async fn on_req(
        &self,
        _ctx: &ConnectionContext,
        _subscription_id: &str,
        filters: &[FilterSnapshot],
    ) -> ReadDecision {
        let requests_blocked = filters.iter().any(|filter| {
            filter
                .kinds
                .as_ref()
                .is_some_and(|kinds| kinds.contains(&self.blocked_kind))
        });
        if requests_blocked {
            ReadDecision::Close(self.reason.clone())
        } else {
            ReadDecision::Allow
        }
    }
}

struct HideKindForUnauthPolicy {
    hidden_kind: u16,
}

#[async_trait::async_trait]
impl RelayPolicy for HideKindForUnauthPolicy {
    fn can_read_event(&self, ctx: &ConnectionContext, event: &Event) -> bool {
        event.kind != self.hidden_kind || !ctx.authenticated_pubkeys.is_empty()
    }
}

struct RequireAuthWritePolicy;

#[async_trait::async_trait]
impl RelayPolicy for RequireAuthWritePolicy {
    async fn on_write(&self, ctx: &ConnectionContext, _event: &Event) -> WriteDecision {
        if ctx.authenticated_pubkeys.is_empty() {
            WriteDecision::Reject("auth-required: authenticate first".into())
        } else {
            WriteDecision::Accept
        }
    }
}

struct MultiPubkeyAuthPolicy {
    allowed_writer: PublicKey,
}

#[async_trait::async_trait]
impl RelayPolicy for MultiPubkeyAuthPolicy {
    async fn on_write(&self, ctx: &ConnectionContext, _event: &Event) -> WriteDecision {
        if ctx.authenticated_pubkeys.is_empty() {
            WriteDecision::Reject("auth-required: authenticate to publish".into())
        } else if !ctx.authenticated_pubkeys.contains(&self.allowed_writer) {
            WriteDecision::Reject("restricted: only allowed writer may publish".into())
        } else {
            WriteDecision::Accept
        }
    }

    async fn on_req(
        &self,
        ctx: &ConnectionContext,
        _subscription_id: &str,
        _filters: &[FilterSnapshot],
    ) -> ReadDecision {
        if ctx.authenticated_pubkeys.is_empty() {
            ReadDecision::Close("auth-required: authenticate to subscribe".into())
        } else {
            ReadDecision::Allow
        }
    }

    fn can_read_event(&self, ctx: &ConnectionContext, event: &Event) -> bool {
        event.kind != 1059 || ctx.authenticated_pubkeys.contains(&event.pubkey)
    }
}

struct WriteEffectsTestPolicy {
    relay_signer: TestAccount,
    on_stored_calls: Arc<AtomicUsize>,
    emitted_events: Arc<StdMutex<BTreeMap<String, Event>>>,
}

#[async_trait::async_trait]
impl RelayPolicy for WriteEffectsTestPolicy {
    async fn on_write(&self, _ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        // Reject events authored by the relay policy's own signer if submitted directly over the
        // wire, proving that WriteEffects::emit bypasses on_write.
        if event.pubkey == self.relay_signer.public_key() {
            WriteDecision::Reject("restricted: relay-only signer".into())
        } else {
            WriteDecision::Accept
        }
    }

    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        event: &Event,
    ) -> Result<StoredEffects, String> {
        self.on_stored_calls.fetch_add(1, Ordering::SeqCst);
        if event.content == "abort-on-stored" {
            return Err("restricted: on_stored rejected".into());
        }
        if event.content != "emit-and-delete" {
            return Ok(StoredEffects::default());
        }

        let mut delete_ids = Vec::new();
        let mut mark_deleted = Vec::new();
        for tag in event.tags.iter() {
            match tag.kind() {
                "hard-delete" => {
                    if let Some(id) = tag.content().and_then(|hex| EventId::from_hex(hex).ok()) {
                        delete_ids.push(id);
                    }
                }
                "tombstone" => {
                    let slice = tag.as_slice();
                    if let (Some(id_hex), Some(pk_hex)) = (slice.get(1), slice.get(2))
                        && let (Ok(id), Ok(author)) =
                            (EventId::from_hex(id_hex), PublicKey::from_hex(pk_hex))
                    {
                        mark_deleted.push(DeletionTarget::Id { id, author });
                    }
                }
                _ => {}
            }
        }

        let emitted_note = make_signed_event(
            "relay-effects",
            KIND_TEXT_NOTE,
            "emitted-note",
            event.created_at.as_secs() + 1,
            vec![],
        )
        .await;
        let emitted_ephem = make_signed_event(
            "relay-effects",
            20_001,
            "emitted-ephem",
            Timestamp::now().as_secs(),
            vec![],
        )
        .await;

        {
            let mut recorded = self.emitted_events.lock().unwrap();
            recorded.insert("emitted-note".into(), emitted_note.clone());
            recorded.insert("emitted-ephem".into(), emitted_ephem.clone());
        }

        Ok(StoredEffects::new(WriteEffects {
            emit: vec![emitted_note, emitted_ephem],
            delete_ids,
            mark_deleted,
        }))
    }
}

struct SerializedQuotaPolicy {
    in_flight_stored: Arc<AtomicUsize>,
    overlap_detected: Arc<AtomicBool>,
    quota_used: Arc<AtomicUsize>,
    max_quota: usize,
}

#[async_trait::async_trait]
impl RelayPolicy for SerializedQuotaPolicy {
    async fn on_write(&self, _ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        if is_ephemeral(event.kind) {
            return WriteDecision::Accept;
        }
        if self.in_flight_stored.fetch_add(1, Ordering::SeqCst) != 0 {
            self.overlap_detected.store(true, Ordering::SeqCst);
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        let decision = if self.quota_used.load(Ordering::SeqCst) >= self.max_quota {
            WriteDecision::Reject("restricted: quota reached".into())
        } else {
            WriteDecision::Accept
        };
        self.in_flight_stored.fetch_sub(1, Ordering::SeqCst);
        decision
    }

    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        _event: &Event,
    ) -> Result<StoredEffects, String> {
        if self.in_flight_stored.fetch_add(1, Ordering::SeqCst) != 0 {
            self.overlap_detected.store(true, Ordering::SeqCst);
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        self.quota_used.fetch_add(1, Ordering::SeqCst);
        self.in_flight_stored.fetch_sub(1, Ordering::SeqCst);
        Ok(StoredEffects::default())
    }
}

struct GatedOnStoredPolicy {
    entered: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

#[async_trait::async_trait]
impl RelayPolicy for GatedOnStoredPolicy {
    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        _event: &Event,
    ) -> Result<StoredEffects, String> {
        self.entered.notify_one();
        self.release.notified().await;
        Ok(StoredEffects::default())
    }
}

struct SupportedNipsPolicy {
    nips: Vec<u16>,
}

impl RelayPolicy for SupportedNipsPolicy {
    fn supported_nips(&self) -> &[u16] {
        &self.nips
    }
}

// ---------------------------------------------------------------------------
// World & Helpers
// ---------------------------------------------------------------------------

struct Peer {
    ws: WsClient,
    challenge: Option<String>,
    pending_ok: Vec<(EventId, bool, String)>,
    pending_events: Vec<(String, Event)>,
    pending_closed: Vec<(String, String)>,
    pending_notices: Vec<String>,
    last_history: Vec<EventId>,
}

impl Peer {
    fn new(ws: WsClient) -> Self {
        Self {
            ws,
            challenge: None,
            pending_ok: Vec::new(),
            pending_events: Vec::new(),
            pending_closed: Vec::new(),
            pending_notices: Vec::new(),
            last_history: Vec::new(),
        }
    }

    async fn send_client(&mut self, message: &ClientMessage) {
        let text = encode_client_message(message).expect("encode client message");
        self.ws
            .send(Message::Text(text.into()))
            .await
            .expect("send ws text");
    }

    async fn send_raw(&mut self, raw: &str) {
        self.ws
            .send(Message::Text(raw.to_owned().into()))
            .await
            .expect("send raw ws text");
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
                } => self.pending_events.push((subscription_id, event)),
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Notice { message } => self.pending_notices.push(message),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } => {}
            }
        }
    }

    async fn collect_until_eose(&mut self, expected_sub: &str) -> Vec<EventId> {
        let mut received = Vec::new();
        let mut remaining = Vec::new();
        for (sub_id, event) in self.pending_events.drain(..) {
            if sub_id == expected_sub {
                received.push(event.id);
            } else {
                remaining.push((sub_id, event));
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
                } if subscription_id == expected_sub => received.push(event.id),
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => self.pending_events.push((subscription_id, event)),
                RelayMessage::Eose { subscription_id } if subscription_id == expected_sub => {
                    self.last_history = received.clone();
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
                RelayMessage::Notice { message } => self.pending_notices.push(message),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } => {}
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
                } if subscription_id == expected_sub => return event,
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => self.pending_events.push((subscription_id, event)),
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Notice { message } => self.pending_notices.push(message),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } => {}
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
                } => self.pending_events.push((subscription_id, event)),
                RelayMessage::Notice { message } => self.pending_notices.push(message),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } => {}
            }
        }
    }

    async fn wait_notice(&mut self) -> String {
        if !self.pending_notices.is_empty() {
            return self.pending_notices.remove(0);
        }
        loop {
            let msg = self
                .recv_relay(TIMEOUT)
                .await
                .expect("timed out waiting for NOTICE");
            match msg {
                RelayMessage::Notice { message } => return message,
                RelayMessage::Ok {
                    event_id,
                    accepted,
                    message,
                } => self.pending_ok.push((event_id, accepted, message)),
                RelayMessage::Event {
                    subscription_id,
                    event,
                } => self.pending_events.push((subscription_id, event)),
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Auth { challenge } => self.challenge = Some(challenge),
                RelayMessage::Eose { .. } => {}
            }
        }
    }

    async fn wait_auth_challenge(&mut self) -> String {
        if let Some(challenge) = self.challenge.clone() {
            return challenge;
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
                } => self.pending_events.push((subscription_id, event)),
                RelayMessage::Closed {
                    subscription_id,
                    message,
                } => self.pending_closed.push((subscription_id, message)),
                RelayMessage::Notice { message } => self.pending_notices.push(message),
                RelayMessage::Eose { .. } => {}
            }
        }
    }
}

struct HttpSnapshot {
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Default, World)]
struct W {
    handle: Option<RelayHandle>,
    store: Option<Arc<dyn EventCache>>,
    physical_backend: Option<MemoryStoreBackend>,
    peers: BTreeMap<String, Peer>,
    events: BTreeMap<String, Event>,
    read_entered: Option<std_mpsc::Receiver<()>>,
    read_release: Option<std_mpsc::Sender<()>>,
    http_response: Option<HttpSnapshot>,
    stalled_ws: Option<WsClient>,
    healthy_reader: Option<JoinHandle<usize>>,
    peer_queue_capacity: Option<usize>,
    stream_received: usize,
    query_seq: usize,
    on_stored_calls: Option<Arc<AtomicUsize>>,
    recorded_events: Option<Arc<StdMutex<BTreeMap<String, Event>>>>,
    overlap_detected: Option<Arc<AtomicBool>>,
    race_results: Vec<(bool, String)>,
    gate_entered: Option<Arc<tokio::sync::Notify>>,
    gate_release: Option<Arc<tokio::sync::Notify>>,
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

    fn event(&self, label: &str) -> Event {
        if let Some(event) = self.events.get(label) {
            return event.clone();
        }
        if let Some(recorded) = &self.recorded_events
            && let Some(event) = recorded.lock().unwrap().get(label).cloned()
        {
            return event;
        }
        panic!("unknown event label {label}");
    }

    fn next_sub_id(&mut self) -> String {
        self.query_seq += 1;
        format!("q-{}", self.query_seq)
    }
}

async fn make_signed_event(
    author: &str,
    kind: u16,
    content: &str,
    created_at: u64,
    tags: Vec<Tag>,
) -> Event {
    let account = TestAccount::new(author);
    account
        .sign(
            EventBuilder::new()
                .kind(kind)
                .set_content(content)
                .add_tags(tags)
                .created_at(Timestamp::from_secs(created_at))
                .finalize(account.public_key())
                .unwrap(),
        )
        .await
}

// ---------------------------------------------------------------------------
// GIVEN steps: Relay Setup
// ---------------------------------------------------------------------------

#[given("a running default relay")]
async fn given_default_relay(w: &mut W) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind default relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(
    expr = "a running relay seeded with an expired note {string} at time {int} and live notes {string} at time {int} and {string} at time {int}"
)]
async fn given_seeded_expired_relay(
    w: &mut W,
    exp_label: String,
    exp_at: u64,
    live1_label: String,
    live1_at: u64,
    live2_label: String,
    live2_at: u64,
) {
    let backend = MemoryStoreBackend::unbounded();
    let exp_event = make_signed_event(
        "alice",
        KIND_TEXT_NOTE,
        &exp_label,
        exp_at,
        vec![Tag::expiration(Timestamp::from_secs(1))],
    )
    .await;
    let live1 = make_signed_event("alice", KIND_TEXT_NOTE, &live1_label, live1_at, vec![]).await;
    let live2 = make_signed_event("alice", KIND_TEXT_NOTE, &live2_label, live2_at, vec![]).await;

    for ev in [&exp_event, &live1, &live2] {
        backend
            .write(&[EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(ev.clone()),
                    relays: BTreeSet::new(),
                }),
                ..Default::default()
            }])
            .unwrap();
    }
    w.events.insert(exp_label, exp_event);
    w.events.insert(live1_label, live1);
    w.events.insert(live2_label, live2);

    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(
    expr = "a running relay with a gated read store holding kind 1 note {string} at time {int}"
)]
async fn given_gated_read_relay(w: &mut W, label: String, at: u64) {
    let inner = MemoryStoreBackend::unbounded();
    let stored = make_signed_event("alice", KIND_TEXT_NOTE, &label, at, vec![]).await;
    inner
        .write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(stored.clone()),
                relays: BTreeSet::new(),
            }),
            ..Default::default()
        }])
        .unwrap();
    w.events.insert(label, stored);

    let (entered_tx, entered_rx) = std_mpsc::channel();
    let (release_tx, release_rx) = std_mpsc::channel();
    let backend = GatedReadBackend {
        inner: inner.clone(),
        armed: Arc::new(AtomicBool::new(true)),
        entered: entered_tx,
        release: Arc::new(StdMutex::new(release_rx)),
    };
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
    let handle = RelayServer::builder(Arc::clone(&store))
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind gated relay");
    w.physical_backend = Some(inner);
    w.store = Some(store);
    w.handle = Some(handle);
    w.read_entered = Some(entered_rx);
    w.read_release = Some(release_tx);
}

#[given("a running relay backed by a failing store")]
async fn given_failing_relay(w: &mut W) {
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(FailingBackend));
    let handle = RelayServer::builder(Arc::clone(&store))
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind failing relay");
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given("a running relay with a delayed-write store")]
async fn given_delayed_write_relay(w: &mut W) {
    let inner = MemoryStoreBackend::unbounded();
    let delayed = DelayedWriteBackend {
        inner: inner.clone(),
        delay: Duration::from_millis(120),
    };
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(delayed));
    let handle = RelayServer::builder(Arc::clone(&store))
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind delayed-write relay");
    w.physical_backend = Some(inner);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(expr = "a running relay allowing writes only from {string}")]
async fn given_allowed_author_relay(w: &mut W, author: String) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let mut allowed = BTreeSet::new();
    allowed.insert(TestAccount::new(&author).public_key());
    let handle = RelayServer::builder(Arc::clone(&store))
        .policy(AllowedAuthorsPolicy { allowed })
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind policy relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(expr = "a running relay that rejects kind {int} subscriptions with {string}")]
async fn given_reject_req_relay(w: &mut W, kind: u16, reason: String) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .policy(RejectKindReqPolicy {
            blocked_kind: kind,
            reason,
        })
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind req-reject relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(expr = "a running relay hiding kind {int} events from unauthenticated peers")]
async fn given_hide_kind_relay(w: &mut W, hidden_kind: u16) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .policy(HideKindForUnauthPolicy { hidden_kind })
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind hide-kind relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given("a running relay with NIP-42 auth enabled")]
async fn given_auth_relay(w: &mut W) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind auth relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given("a running relay with NIP-42 auth enabled and writes requiring auth")]
async fn given_auth_required_write_relay(w: &mut W) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .auth(AuthConfig::default())
        .policy(RequireAuthWritePolicy)
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind auth-write relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(
    expr = "a running relay with NIP-42 auth where writes require auth for {string} and kind 1059 reads require auth as author"
)]
async fn given_multi_pubkey_auth_relay(w: &mut W, allowed_writer: String) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .auth(AuthConfig::default())
        .policy(MultiPubkeyAuthPolicy {
            allowed_writer: TestAccount::new(&allowed_writer).public_key(),
        })
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind multi-pubkey auth relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(expr = "a running relay with NIP-11 info named {string} and NIP-42 auth enabled")]
async fn given_nip11_auth_relay(w: &mut W, name: String) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let info = RelayInfo {
        name: Some(name),
        description: Some("Composable test relay".into()),
        ..Default::default()
    };
    let handle = RelayServer::builder(Arc::clone(&store))
        .info(info)
        .auth(AuthConfig::default())
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind nip11 relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

#[given(expr = "a running relay with peer queue capacity {int}")]
async fn given_small_queue_relay(w: &mut W, capacity: usize) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let handle = RelayServer::builder(Arc::clone(&store))
        .peer_queue_capacity(capacity)
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind small-queue relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
    w.peer_queue_capacity = Some(capacity);
}

#[given("a running relay with a write-effects policy")]
async fn given_write_effects_relay(w: &mut W) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let on_stored_calls = Arc::new(AtomicUsize::new(0));
    let emitted_events = Arc::new(StdMutex::new(BTreeMap::new()));
    let policy = WriteEffectsTestPolicy {
        relay_signer: TestAccount::new("relay-effects"),
        on_stored_calls: Arc::clone(&on_stored_calls),
        emitted_events: Arc::clone(&emitted_events),
    };
    let handle = RelayServer::builder(Arc::clone(&store))
        .policy(policy)
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind write-effects relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
    w.on_stored_calls = Some(on_stored_calls);
    w.recorded_events = Some(emitted_events);
}

#[given(expr = "a running relay with a serialized quota policy allowing {int} stored write")]
async fn given_serialized_quota_relay(w: &mut W, max_quota: usize) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let overlap_detected = Arc::new(AtomicBool::new(false));
    let policy = SerializedQuotaPolicy {
        in_flight_stored: Arc::new(AtomicUsize::new(0)),
        overlap_detected: Arc::clone(&overlap_detected),
        quota_used: Arc::new(AtomicUsize::new(0)),
        max_quota,
    };
    let handle = RelayServer::builder(Arc::clone(&store))
        .policy(policy)
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind serialized-quota relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
    w.overlap_detected = Some(overlap_detected);
}

#[given("a running relay with a gated on_stored policy")]
async fn given_gated_on_stored_relay(w: &mut W) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let policy = GatedOnStoredPolicy {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    };
    let handle = RelayServer::builder(Arc::clone(&store))
        .policy(policy)
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind gated on_stored relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
    w.gate_entered = Some(entered);
    w.gate_release = Some(release);
}

#[given(
    expr = "a running relay with empty NIP-11 supported_nips named {string} and policy NIPs {string}"
)]
async fn given_empty_nip11_with_policy_nips(w: &mut W, name: String, nips_csv: String) {
    let backend = MemoryStoreBackend::unbounded();
    let store: Arc<dyn EventCache> = Arc::new(EventStore::new(backend.clone()));
    let nips: Vec<u16> = nips_csv
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    let info = RelayInfo {
        name: Some(name),
        supported_nips: Vec::new(),
        ..Default::default()
    };
    let handle = RelayServer::builder(Arc::clone(&store))
        .info(info)
        .policy(SupportedNipsPolicy { nips })
        .build()
        .bind("127.0.0.1:0")
        .await
        .expect("bind nip11 policy-nips relay");
    w.physical_backend = Some(backend);
    w.store = Some(store);
    w.handle = Some(handle);
}

// ---------------------------------------------------------------------------
// Connection & Subscription Steps
// ---------------------------------------------------------------------------

#[given(expr = "peer {string} connects")]
#[when(expr = "peer {string} connects")]
async fn peer_connects(w: &mut W, name: String) {
    w.ensure_peer(&name).await;
}

#[given(expr = "peer {string} connects and subscribes {string} to kind {int}")]
#[when(expr = "peer {string} connects and subscribes {string} to kind {int}")]
async fn peer_connects_and_subscribes_kind(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[given(expr = "peer {string} connects and subscribes {string} to all kinds")]
#[when(expr = "peer {string} connects and subscribes {string} to all kinds")]
async fn peer_connects_and_subscribes_all(w: &mut W, name: String, sub_id: String) {
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new()],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} subscribes {string} to all kinds")]
async fn peer_subscribes_all(w: &mut W, name: String, sub_id: String) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new()],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} subscribes {string} to kind {int}")]
async fn peer_subscribes_kind(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} subscribes {string} to kind {int} with limit 0")]
async fn peer_subscribes_limit_zero(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind).limit(0)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(
    expr = "peer {string} opens mixed subscription {string} with kind {int} limit 0 and kind {int} limit {int}"
)]
async fn peer_opens_mixed_sub(
    w: &mut W,
    name: String,
    sub_id: String,
    kind_a: u16,
    kind_b: u16,
    limit_b: usize,
) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![
            FilterSnapshot::new().kind(kind_a).limit(0),
            FilterSnapshot::new().kind(kind_b).limit(limit_b),
        ],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} replaces subscription {string} with kind {int} only")]
async fn peer_replaces_sub(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} closes subscription {string}")]
async fn peer_closes_sub(w: &mut W, name: String, sub_id: String) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Close {
        subscription_id: sub_id,
    })
    .await;
    // Allow CLOSE frame to be processed by the server loop before subsequent publishes.
    tokio::time::sleep(Duration::from_millis(25)).await;
}

#[when(expr = "peer {string} connects and sends REQ {string} for kind {int}")]
async fn peer_connects_and_sends_req(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id,
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
}

#[when(expr = "peer {string} sends REQ {string} for kind {int}")]
async fn peer_sends_req(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id,
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
}

#[when(expr = "peer {string} connects and queries by id for {string}")]
async fn peer_connects_and_queries_id(w: &mut W, name: String, label: String) {
    let id = w.event(&label).id;
    let sub_id = w.next_sub_id();
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().id(id)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} queries by id for {string}")]
async fn peer_queries_id(w: &mut W, name: String, label: String) {
    let id = w.event(&label).id;
    let sub_id = w.next_sub_id();
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().id(id)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} connects and queries kind {int} with limit {int}")]
async fn peer_connects_and_queries_kind_limit(w: &mut W, name: String, kind: u16, limit: usize) {
    let sub_id = w.next_sub_id();
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind).limit(limit)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

#[when(expr = "peer {string} queries kind {int} with limit {int}")]
async fn peer_queries_kind_limit(w: &mut W, name: String, kind: u16, limit: usize) {
    let sub_id = w.next_sub_id();
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind).limit(limit)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
}

// ---------------------------------------------------------------------------
// Event Publishing Steps
// ---------------------------------------------------------------------------

#[when(
    expr = "peer {string} connects and publishes a signed kind {int} note {string} at time {int}"
)]
#[when(
    expr = "peer {string} connects and publishes a signed kind {int} profile {string} at time {int}"
)]
#[when(
    expr = "peer {string} connects and publishes a signed kind {int} event {string} at time {int}"
)]
async fn peer_connects_and_publishes(w: &mut W, name: String, kind: u16, label: String, at: u64) {
    let event = make_signed_event(&name, kind, &label, at, vec![]).await;
    w.events.insert(label, event.clone());
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(expr = "peer {string} publishes a signed kind {int} note {string} at time {int}")]
#[when(expr = "peer {string} publishes a signed kind {int} profile {string} at time {int}")]
#[when(expr = "peer {string} publishes a signed kind {int} reaction {string} at time {int}")]
#[when(expr = "peer {string} publishes a signed kind {int} event {string} at time {int}")]
async fn peer_publishes(w: &mut W, name: String, kind: u16, label: String, at: u64) {
    let event = make_signed_event(&name, kind, &label, at, vec![]).await;
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} publishes a signed kind {int} note {string} by {string} at time {int}"
)]
#[when(
    expr = "peer {string} publishes a signed kind {int} event {string} by {string} at time {int}"
)]
async fn peer_publishes_by_author(
    w: &mut W,
    peer_name: String,
    kind: u16,
    label: String,
    author: String,
    at: u64,
) {
    let event = make_signed_event(&author, kind, &label, at, vec![]).await;
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&peer_name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} publishes a signed kind {int} article {string} with d-tag {string} at time {int}"
)]
async fn peer_publishes_addressable(
    w: &mut W,
    name: String,
    kind: u16,
    label: String,
    d_tag: String,
    at: u64,
) {
    let event = make_signed_event(&name, kind, &label, at, vec![Tag::identifier(d_tag)]).await;
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(expr = "peer {string} republishes event {string}")]
async fn peer_republishes(w: &mut W, name: String, label: String) {
    let event = w.event(&label).clone();
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} connects and submits an unsigned kind {int} note {string} at time {int}"
)]
async fn peer_submits_unsigned(w: &mut W, name: String, kind: u16, label: String, at: u64) {
    let mut event = make_signed_event(&name, kind, &label, at, vec![]).await;
    event.sig = None;
    w.events.insert(label, event.clone());
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(expr = "peer {string} submits a bad-signature kind {int} note {string} at time {int}")]
async fn peer_submits_bad_sig(w: &mut W, name: String, kind: u16, label: String, at: u64) {
    let mut event = make_signed_event(&name, kind, &label, at, vec![]).await;
    event.sig = Some(Signature::from_byte_array([0x42; 64]));
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(expr = "peer {string} submits a tampered-id kind {int} note {string} at time {int}")]
async fn peer_submits_tampered_id(w: &mut W, name: String, kind: u16, label: String, at: u64) {
    let mut event = make_signed_event(&name, kind, &label, at, vec![]).await;
    event.content = "tampered".to_owned();
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} connects and publishes a kind 5 deletion {string} targeting event {string} at time {int}"
)]
async fn peer_connects_publishes_e_deletion(
    w: &mut W,
    name: String,
    label: String,
    target_label: String,
    at: u64,
) {
    let target_id = w.event(&target_label).id;
    let event = make_signed_event(
        &name,
        KIND_EVENT_DELETION,
        &label,
        at,
        vec![Tag::event(target_id)],
    )
    .await;
    w.events.insert(label, event.clone());
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} publishes a kind 5 deletion {string} targeting event {string} at time {int}"
)]
async fn peer_publishes_e_deletion(
    w: &mut W,
    name: String,
    label: String,
    target_label: String,
    at: u64,
) {
    let target_id = w.event(&target_label).id;
    let event = make_signed_event(
        &name,
        KIND_EVENT_DELETION,
        &label,
        at,
        vec![Tag::event(target_id)],
    )
    .await;
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} publishes a kind 5 deletion {string} targeting {word} kind {int} coordinate at time {int}"
)]
async fn peer_publishes_a_deletion(
    w: &mut W,
    name: String,
    label: String,
    target_author: String,
    kind: u16,
    at: u64,
) {
    let coord = Coordinate::new(kind, TestAccount::new(&target_author).public_key());
    let event = make_signed_event(
        &name,
        KIND_EVENT_DELETION,
        &label,
        at,
        vec![Tag::coordinate(&coord, None)],
    )
    .await;
    w.events.insert(label, event.clone());
    let peer = w.peer_mut(&name);
    peer.send_client(&ClientMessage::Event(event)).await;
}

#[when(
    expr = "peer {string} connects and publishes an already-expired kind 1 note {string} at time {int}"
)]
async fn peer_publishes_expired(w: &mut W, name: String, label: String, at: u64) {
    let event = make_signed_event(
        &name,
        KIND_TEXT_NOTE,
        &label,
        at,
        vec![Tag::expiration(Timestamp::from_secs(1))],
    )
    .await;
    w.events.insert(label, event.clone());
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Event(event)).await;
}

// ---------------------------------------------------------------------------
// Gated Backfill & Malformed Frames & Shutdown Steps
// ---------------------------------------------------------------------------

#[when(
    expr = "peer {string} connects and starts subscribing {string} to kind {int} while reads are gated"
)]
async fn peer_starts_gated_sub(w: &mut W, name: String, sub_id: String, kind: u16) {
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id,
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
    let entered = w.read_entered.take().expect("read_entered channel");
    tokio::task::spawn_blocking(move || entered.recv_timeout(TIMEOUT))
        .await
        .unwrap()
        .expect("timed out waiting for backfill read to enter gate");
}

#[when("the read gate is released")]
async fn release_read_gate(w: &mut W) {
    // Wait for alice's publish to finish before releasing the read gate.
    let release = w.read_release.take().expect("read_release channel");
    // Give alice's OK a moment to settle on the server before releasing.
    if let Some(alice) = w.peers.get_mut("alice")
        && let Some(ev) = w.events.get("live-during-backfill")
    {
        let (ok, _) = alice.wait_ok(ev.id).await;
        assert!(ok, "live-during-backfill should be accepted");
    }
    release.send(()).expect("release read gate");
}

#[then(
    expr = "peer {string} receives {string} before EOSE and {string} after EOSE on {string} without duplicates"
)]
async fn then_gap_free_delivery(
    w: &mut W,
    name: String,
    before_label: String,
    after_label: String,
    sub_id: String,
) {
    let before_id = w.event(&before_label).id;
    let after_id = w.event(&after_label).id;
    let peer = w.peer_mut(&name);
    let history = peer.collect_until_eose(&sub_id).await;
    assert_eq!(history, vec![before_id]);
    let live = peer.wait_event(&sub_id).await;
    assert_eq!(live.id, after_id);
    assert!(
        peer.recv_relay(Duration::from_millis(80)).await.is_none(),
        "expected no duplicate delivery after gap-free handoff"
    );
}

#[when(expr = "peer {string} sends raw frame {string}")]
async fn peer_sends_raw(w: &mut W, name: String, raw: String) {
    w.peer_mut(&name).send_raw(&raw).await;
}

#[when(
    expr = "peer {string} publishes write-effects trigger {string} hard-deleting {string} and tombstoning {string} at time {int}"
)]
async fn peer_publishes_write_effects_trigger(
    w: &mut W,
    name: String,
    label: String,
    hard_delete_label: String,
    tombstone_label: String,
    at: u64,
) {
    let hard_delete = w.event(&hard_delete_label);
    let tombstone = w.event(&tombstone_label);
    let event = make_signed_event(
        &name,
        KIND_TEXT_NOTE,
        "emit-and-delete",
        at,
        vec![
            Tag::custom("hard-delete", [hard_delete.id.to_hex()]),
            Tag::custom(
                "tombstone",
                [tombstone.id.to_hex(), tombstone.pubkey.to_hex()],
            ),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Event(event))
        .await;
}

#[when(
    expr = "peers {string} and {string} concurrently publish signed kind 1 notes {string} and {string} at time {int}"
)]
async fn peers_concurrently_publish(
    w: &mut W,
    peer_a: String,
    peer_b: String,
    label_a: String,
    label_b: String,
    at: u64,
) {
    let event_a = make_signed_event(&peer_a, KIND_TEXT_NOTE, &label_a, at, vec![]).await;
    let event_b = make_signed_event(&peer_b, KIND_TEXT_NOTE, &label_b, at, vec![]).await;
    w.events.insert(label_a, event_a.clone());
    w.events.insert(label_b, event_b.clone());

    w.ensure_peer(&peer_a).await;
    w.ensure_peer(&peer_b).await;

    let mut client_a = w.peers.remove(&peer_a).unwrap();
    let mut client_b = w.peers.remove(&peer_b).unwrap();

    let (res_a, res_b) = tokio::join!(
        async {
            client_a
                .send_client(&ClientMessage::Event(event_a.clone()))
                .await;
            client_a.wait_ok(event_a.id).await
        },
        async {
            client_b
                .send_client(&ClientMessage::Event(event_b.clone()))
                .await;
            client_b.wait_ok(event_b.id).await
        }
    );

    w.peers.insert(peer_a, client_a);
    w.peers.insert(peer_b, client_b);
    w.race_results = vec![res_a, res_b];
}

#[when(
    expr = "peer {string} connects and sends a stored kind 1 note {string} without waiting for OK"
)]
async fn peer_sends_stored_without_waiting(w: &mut W, name: String, label: String) {
    let entered = w
        .gate_entered
        .as_ref()
        .expect("gate_entered present")
        .clone();
    let event = make_signed_event(&name, KIND_TEXT_NOTE, &label, 100, vec![]).await;
    w.events.insert(label, event.clone());
    let peer = w.ensure_peer(&name).await;
    peer.send_client(&ClientMessage::Event(event)).await;
    tokio::time::timeout(TIMEOUT, entered.notified())
        .await
        .expect("timed out waiting for on_stored gate entry");
}

#[when("the gated on_stored hook is released")]
async fn release_on_stored_gate(w: &mut W) {
    w.gate_release
        .as_ref()
        .expect("gate_release present")
        .notify_one();
}

#[when("the relay shuts down gracefully")]
async fn relay_shuts_down(w: &mut W) {
    w.peers.clear();
    let handle = w.handle.take().expect("relay handle");
    handle.shutdown().await;
}

#[then(expr = "the physical backend holds event {string}")]
fn then_physical_backend_holds(w: &mut W, label: String) {
    let id = w.event(&label).id;
    let backend = w
        .physical_backend
        .as_ref()
        .expect("physical backend present");
    let found = backend.read(&[FilterSnapshot::new().id(id)]).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id(), id);
}

// ---------------------------------------------------------------------------
// NIP-42 AUTH Steps
// ---------------------------------------------------------------------------

#[when(expr = "peer {string} connects and receives an AUTH challenge")]
async fn peer_connects_and_gets_challenge(w: &mut W, name: String) {
    let peer = w.ensure_peer(&name).await;
    peer.wait_auth_challenge().await;
}

#[then(expr = "peers {string} and {string} received distinct AUTH challenges")]
fn then_distinct_challenges(w: &mut W, a: String, b: String) {
    let ca = w.peers[&a].challenge.as_ref().expect("challenge a");
    let cb = w.peers[&b].challenge.as_ref().expect("challenge b");
    assert_eq!(ca.len(), 64);
    assert_eq!(cb.len(), 64);
    assert_ne!(ca, cb);
}

#[when(expr = "peer {string} authenticates with a valid NIP-42 AUTH event {string}")]
async fn peer_auth_self(w: &mut W, name: String, label: String) {
    let relay_url = w.url();
    let challenge = w
        .peer_mut(&name)
        .challenge
        .clone()
        .expect("challenge received");
    let now = Timestamp::now().as_secs();
    let event = make_signed_event(
        &name,
        KIND_AUTH,
        "",
        now,
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

#[when(expr = "peer {string} authenticates as {string} with a valid NIP-42 AUTH event {string}")]
async fn peer_auth_as(w: &mut W, peer_name: String, identity: String, label: String) {
    let relay_url = w.url();
    let challenge = w
        .peer_mut(&peer_name)
        .challenge
        .clone()
        .expect("challenge received");
    let now = Timestamp::now().as_secs();
    let event = make_signed_event(
        &identity,
        KIND_AUTH,
        "",
        now,
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&peer_name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

#[when(expr = "peer {string} submits kind 22242 event {string} inside an EVENT frame")]
async fn peer_submits_auth_as_event(w: &mut W, name: String, label: String) {
    let relay_url = w.url();
    let challenge = w
        .peer_mut(&name)
        .challenge
        .clone()
        .unwrap_or_else(|| "dummy".into());
    let now = Timestamp::now().as_secs();
    let event = make_signed_event(
        &name,
        KIND_AUTH,
        "",
        now,
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Event(event))
        .await;
}

#[when(expr = "peer {string} submits an AUTH event {string} with wrong challenge")]
async fn peer_auth_wrong_challenge(w: &mut W, name: String, label: String) {
    let relay_url = w.url();
    let event = make_signed_event(
        &name,
        KIND_AUTH,
        "",
        Timestamp::now().as_secs(),
        vec![
            Tag::custom("challenge", ["wrong-challenge"]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

#[when(expr = "peer {string} submits an AUTH event {string} with wrong relay URL")]
async fn peer_auth_wrong_relay(w: &mut W, name: String, label: String) {
    let challenge = w
        .peer_mut(&name)
        .challenge
        .clone()
        .expect("challenge received");
    let event = make_signed_event(
        &name,
        KIND_AUTH,
        "",
        Timestamp::now().as_secs(),
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", ["ws://127.0.0.1:1"]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

#[when(expr = "peer {string} submits an AUTH event {string} with timestamp {int} seconds old")]
async fn peer_auth_stale(w: &mut W, name: String, label: String, age_secs: u64) {
    let relay_url = w.url();
    let challenge = w
        .peer_mut(&name)
        .challenge
        .clone()
        .expect("challenge received");
    let event = make_signed_event(
        &name,
        KIND_AUTH,
        "",
        Timestamp::now().as_secs().saturating_sub(age_secs),
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

#[when(expr = "peer {string} submits an AUTH event {string} with kind {int}")]
async fn peer_auth_wrong_kind(w: &mut W, name: String, label: String, kind: u16) {
    let relay_url = w.url();
    let challenge = w
        .peer_mut(&name)
        .challenge
        .clone()
        .expect("challenge received");
    let event = make_signed_event(
        &name,
        kind,
        "",
        Timestamp::now().as_secs(),
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

#[when(expr = "peer {string} submits an AUTH event {string} with invalid signature")]
async fn peer_auth_bad_sig(w: &mut W, name: String, label: String) {
    let relay_url = w.url();
    let challenge = w
        .peer_mut(&name)
        .challenge
        .clone()
        .expect("challenge received");
    let mut event = make_signed_event(
        &name,
        KIND_AUTH,
        "",
        Timestamp::now().as_secs(),
        vec![
            Tag::custom("challenge", [challenge]),
            Tag::custom("relay", [relay_url]),
        ],
    )
    .await;
    event.sig = Some(Signature::from_byte_array([0x11; 64]));
    w.events.insert(label, event.clone());
    w.peer_mut(&name)
        .send_client(&ClientMessage::Auth(event))
        .await;
}

// ---------------------------------------------------------------------------
// NIP-11 HTTP Steps
// ---------------------------------------------------------------------------

#[when(expr = "an HTTP client sends GET with Accept {string}")]
async fn http_get_accept(w: &mut W, accept: String) {
    let client = reqwest::Client::new();
    let resp = client
        .get(w.http_url())
        .header(reqwest::header::ACCEPT, accept)
        .send()
        .await
        .expect("HTTP GET");
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_owned(),
            )
        })
        .collect();
    let body = resp.text().await.expect("HTTP body");
    w.http_response = Some(HttpSnapshot {
        status,
        headers,
        body,
    });
}

#[when("an HTTP client sends OPTIONS")]
async fn http_options(w: &mut W) {
    let client = reqwest::Client::new();
    let resp = client
        .request(reqwest::Method::OPTIONS, w.http_url())
        .send()
        .await
        .expect("HTTP OPTIONS");
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_owned(),
            )
        })
        .collect();
    let body = resp.text().await.expect("HTTP body");
    w.http_response = Some(HttpSnapshot {
        status,
        headers,
        body,
    });
}

#[when("an HTTP client sends a plain GET")]
async fn http_plain_get(w: &mut W) {
    let client = reqwest::Client::new();
    let resp = client.get(w.http_url()).send().await.expect("plain GET");
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_owned(),
            )
        })
        .collect();
    let body = resp.text().await.expect("HTTP body");
    w.http_response = Some(HttpSnapshot {
        status,
        headers,
        body,
    });
}

#[when(expr = "peer {string} connects with both Upgrade websocket and Accept {string}")]
async fn peer_connects_ws_with_accept(w: &mut W, name: String, accept: String) {
    let mut req = w
        .url()
        .into_client_request()
        .expect("valid ws client request");
    req.headers_mut()
        .insert("accept", accept.parse().expect("header value"));
    let (ws, _) = connect_async(req)
        .await
        .expect("WebSocket upgrade must win over Accept: application/nostr+json");
    w.peers.insert(name, Peer::new(ws));
}

#[then(expr = "the HTTP response has status {int}")]
fn then_http_status(w: &mut W, status: u16) {
    assert_eq!(w.http_response.as_ref().unwrap().status, status);
}

#[then(expr = "the HTTP response header {string} contains {string}")]
fn then_http_header_contains(w: &mut W, header: String, needle: String) {
    let value = w
        .http_response
        .as_ref()
        .unwrap()
        .headers
        .get(&header.to_ascii_lowercase())
        .unwrap_or_else(|| panic!("missing header {header}"));
    assert!(
        value.contains(&needle),
        "expected header {header}={value:?} to contain {needle:?}"
    );
}

#[then(expr = "the HTTP response header {string} equals {string}")]
fn then_http_header_equals(w: &mut W, header: String, expected: String) {
    let value = w
        .http_response
        .as_ref()
        .unwrap()
        .headers
        .get(&header.to_ascii_lowercase())
        .unwrap_or_else(|| panic!("missing header {header}"));
    assert_eq!(value, &expected);
}

#[then(expr = "the NIP-11 JSON has name {string} and supported NIPs {string}")]
fn then_nip11_json(w: &mut W, expected_name: String, expected_nips_csv: String) {
    let value: serde_json::Value =
        serde_json::from_str(&w.http_response.as_ref().unwrap().body).expect("valid NIP-11 JSON");
    assert_eq!(value["name"].as_str(), Some(expected_name.as_str()));
    let got: Vec<u16> = value["supported_nips"]
        .as_array()
        .expect("supported_nips array")
        .iter()
        .map(|n| n.as_u64().unwrap() as u16)
        .collect();
    let expected: Vec<u16> = expected_nips_csv
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    assert_eq!(got, expected);
}

#[then(expr = "peer {string} receives an AUTH challenge over WebSocket")]
async fn then_peer_gets_challenge_ws(w: &mut W, name: String) {
    let challenge = w.peer_mut(&name).wait_auth_challenge().await;
    assert_eq!(challenge.len(), 64);
}

// ---------------------------------------------------------------------------
// Resource Safety & Stress Steps (Slow Peer + 10k Bounded Memory)
// ---------------------------------------------------------------------------

#[given(expr = "a stalled peer opens subscription {string} to kind {int} and stops reading")]
async fn given_stalled_peer(w: &mut W, sub_id: String, kind: u16) {
    let url = w.url();
    let (ws, _) = connect_async(&url).await.expect("connect stalled peer");
    let mut peer = Peer::new(ws);
    peer.send_client(&ClientMessage::Req {
        subscription_id: sub_id.clone(),
        filters: vec![FilterSnapshot::new().kind(kind)],
    })
    .await;
    peer.collect_until_eose(&sub_id).await;
    // Stop reading completely from `peer.ws` while keeping the TCP connection open.
    w.stalled_ws = Some(peer.ws);
}

#[when(expr = "peer {string} connects and publishes {int} signed kind 1 events rapidly")]
async fn peer_publishes_rapidly(w: &mut W, name: String, count: usize) {
    // Move the healthy peer into a concurrent drainer task and track how many events it has
    // received so the publisher never outruns the healthy peer's bounded queue under heavy CPU
    // load, while the stalled peer (which never reads) still deterministically overflows.
    let (healthy_got_tx, mut healthy_got_rx) = tokio::sync::watch::channel(0_usize);
    let max_in_flight = (w.peer_queue_capacity.unwrap_or(32) / 2).max(1);
    let mut healthy = w.peers.remove("healthy").expect("healthy peer");
    let healthy_handle = tokio::spawn(async move {
        let mut got = 0_usize;
        while got < count {
            match healthy.recv_relay(STRESS_TIMEOUT).await {
                Some(RelayMessage::Event { .. }) => {
                    got += 1;
                    let _ = healthy_got_tx.send(got);
                }
                Some(_) => {}
                None => break,
            }
        }
        got
    });
    w.healthy_reader = Some(healthy_handle);

    let url = w.url();
    let (ws, _) = connect_async(&url).await.expect("connect publisher");
    let (mut sink, mut stream) = ws.split();

    let account = TestAccount::new(&name);
    // 8 KiB payload per event ensures 400 events (~3.2 MiB) exceed loopback TCP buffers and fill
    // the stalled peer's bounded outbound queue.
    let padding = "x".repeat(8 * 1024);

    let ok_reader = tokio::spawn(async move {
        let mut oks = 0_usize;
        while oks < count {
            match tokio::time::timeout(STRESS_TIMEOUT, stream.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => {
                    if let Ok(Some(RelayMessage::Ok { accepted: true, .. })) =
                        decode_relay_message(text.as_str())
                    {
                        oks += 1;
                    }
                }
                Ok(Some(Ok(_))) => {}
                _ => break,
            }
        }
        oks
    });

    for i in 0..count {
        if i.saturating_sub(*healthy_got_rx.borrow()) >= max_in_flight {
            let _ = tokio::time::timeout(
                STRESS_TIMEOUT,
                healthy_got_rx.wait_for(|&got| i.saturating_sub(got) < max_in_flight),
            )
            .await
            .expect("healthy peer stalled while publishing");
        }
        let content = format!("{i}:{padding}");
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content(content)
                    .created_at(Timestamp::from_secs(1_700_000_000 + i as u64))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        let frame = encode_client_message(&ClientMessage::Event(event)).unwrap();
        sink.send(Message::Text(frame.into()))
            .await
            .expect("send rapid event");
    }

    let oks = ok_reader.await.unwrap();
    assert_eq!(oks, count, "publisher must receive OK true for every event");
}

#[then(expr = "peer {string} receives all {int} published events")]
async fn then_healthy_received_all(w: &mut W, _name: String, expected: usize) {
    let got = w
        .healthy_reader
        .take()
        .expect("healthy reader")
        .await
        .unwrap();
    assert_eq!(got, expected);
}

#[then("the stalled peer is disconnected by the relay")]
async fn then_stalled_peer_disconnected(w: &mut W) {
    let mut stalled = w.stalled_ws.take().expect("stalled ws");
    // Drain whatever frames fit into the kernel TCP receive buffer before the server dropped the
    // stalled peer's socket; EOF or error must arrive promptly.
    let closed = tokio::time::timeout(TIMEOUT, async {
        loop {
            match stalled.next().await {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return true,
                Some(Ok(_)) => continue,
            }
        }
    })
    .await
    .expect("stalled peer socket was not disconnected in time");
    assert!(closed);
}

#[when(expr = "peer {string} connects and streams {int} regular and {int} ephemeral events")]
async fn peer_streams_many_events(
    w: &mut W,
    name: String,
    regular_count: usize,
    ephemeral_count: usize,
) {
    let total = regular_count + ephemeral_count;
    let mut watcher = w.peers.remove("watcher").expect("watcher peer");
    let watcher_handle = tokio::spawn(async move {
        let mut received = 0_usize;
        while received < total {
            match watcher.recv_relay(STRESS_TIMEOUT).await {
                Some(RelayMessage::Event { .. }) => received += 1,
                Some(_) => {}
                None => break,
            }
        }
        received
    });

    let url = w.url();
    let (ws, _) = connect_async(&url).await.expect("connect publisher");
    let (mut sink, mut stream) = ws.split();

    let ok_reader = tokio::spawn(async move {
        let mut oks = 0_usize;
        while oks < total {
            match tokio::time::timeout(STRESS_TIMEOUT, stream.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => {
                    if let Ok(Some(RelayMessage::Ok { accepted: true, .. })) =
                        decode_relay_message(text.as_str())
                    {
                        oks += 1;
                    }
                }
                Ok(Some(Ok(_))) => {}
                _ => break,
            }
        }
        oks
    });

    let account = TestAccount::new(&name);
    for i in 0..regular_count {
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content(format!("reg-{i}"))
                    .created_at(Timestamp::from_secs(1_700_000_000 + i as u64))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        let frame = encode_client_message(&ClientMessage::Event(event)).unwrap();
        sink.send(Message::Text(frame.into()))
            .await
            .expect("send regular event");
    }
    for i in 0..ephemeral_count {
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(20_001)
                    .set_content(format!("eph-{i}"))
                    .created_at(Timestamp::from_secs(1_700_100_000 + i as u64))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        let frame = encode_client_message(&ClientMessage::Event(event)).unwrap();
        sink.send(Message::Text(frame.into()))
            .await
            .expect("send ephemeral event");
    }

    assert_eq!(ok_reader.await.unwrap(), total);
    w.stream_received = watcher_handle.await.unwrap();
}

#[then(expr = "peer {string} receives all {int} streamed events")]
fn then_watcher_received_streamed(w: &mut W, _name: String, expected: usize) {
    assert_eq!(w.stream_received, expected);
}

// ---------------------------------------------------------------------------
// Assertion Steps
// ---------------------------------------------------------------------------

#[then(expr = "peer {string} receives OK true with empty message for {string}")]
async fn then_ok_true_empty(w: &mut W, name: String, label: String) {
    let id = w.event(&label).id;
    let (ok, message) = w.peer_mut(&name).wait_ok(id).await;
    assert!(ok, "expected OK true for {label}, got false ({message:?})");
    assert_eq!(message, "", "expected empty OK message for {label}");
}

#[then(expr = "peer {string} receives OK true with prefix {string} for {string}")]
async fn then_ok_true_prefix(w: &mut W, name: String, prefix: String, label: String) {
    let id = w.event(&label).id;
    let (ok, message) = w.peer_mut(&name).wait_ok(id).await;
    assert!(ok, "expected OK true for {label}, got false ({message:?})");
    assert!(
        message.starts_with(&prefix),
        "expected OK message {message:?} to start with {prefix:?}"
    );
}

#[then(expr = "peer {string} receives OK false with prefix {string} for {string}")]
async fn then_ok_false_prefix(w: &mut W, name: String, prefix: String, label: String) {
    let id = w.event(&label).id;
    let (ok, message) = w.peer_mut(&name).wait_ok(id).await;
    assert!(!ok, "expected OK false for {label}, got true ({message:?})");
    assert!(
        message.starts_with(&prefix),
        "expected OK message {message:?} to start with {prefix:?}"
    );
}

#[then(expr = "peer {string} receives event {string} on subscription {string}")]
async fn then_receives_event(w: &mut W, name: String, label: String, sub_id: String) {
    let expected_id = w.event(&label).id;
    let event = w.peer_mut(&name).wait_event(&sub_id).await;
    assert_eq!(event.id, expected_id);
}

#[then(expr = "peer {string} receives no further event on subscription {string}")]
async fn then_no_further_event(w: &mut W, name: String, sub_id: String) {
    let peer = w.peer_mut(&name);
    assert!(
        !peer.pending_events.iter().any(|(sub, _)| sub == &sub_id),
        "unexpected pending event already queued on {sub_id}"
    );
    let extra = peer.recv_relay(Duration::from_millis(80)).await;
    if let Some(RelayMessage::Event {
        subscription_id,
        event,
    }) = extra
    {
        assert_ne!(
            subscription_id, sub_id,
            "unexpected live event {} on {sub_id}",
            event.id
        );
    }
}

#[then(expr = "peer {string} receives historical events {string}")]
fn then_historical_events(w: &mut W, name: String, expected_csv: String) {
    let expected: Vec<EventId> = expected_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|label| w.event(label).id)
        .collect();
    assert_eq!(w.peers[&name].last_history, expected);
}

#[then(expr = "peer {string} receives historical events {string} on subscription {string}")]
fn then_historical_events_on_sub(w: &mut W, name: String, expected_csv: String, _sub_id: String) {
    then_historical_events(w, name, expected_csv);
}

#[then(expr = "peer {string} receives empty history before EOSE on {string}")]
fn then_empty_history(w: &mut W, name: String, _sub_id: String) {
    assert!(w.peers[&name].last_history.is_empty());
}

#[then(expr = "peer {string} receives a NOTICE")]
async fn then_receives_notice(w: &mut W, name: String) {
    let notice = w.peer_mut(&name).wait_notice().await;
    assert!(!notice.is_empty());
}

#[then(expr = "peer {string} receives CLOSED for {string} with prefix {string}")]
async fn then_receives_closed(w: &mut W, name: String, sub_id: String, prefix: String) {
    let reason = w.peer_mut(&name).wait_closed(&sub_id).await;
    assert!(
        reason.starts_with(&prefix),
        "expected CLOSED reason {reason:?} to start with {prefix:?}"
    );
}

#[then(expr = "the relay store contains {int} events")]
fn then_store_count(w: &mut W, expected: u64) {
    let store = w.store.as_ref().expect("store present");
    store.flush();
    assert_eq!(store.count().unwrap(), expected);
}

#[then(expr = "peer {string} receives events {string} on {string} before OK true for {string}")]
async fn then_receives_events_before_ok(
    w: &mut W,
    name: String,
    expected_csv: String,
    sub_id: String,
    trigger_label: String,
) {
    let trigger_id = w.event(&trigger_label).id;
    let pre_ok: Vec<EventId> = {
        let peer = w.peer_mut(&name);
        let (ok, message) = peer.wait_ok(trigger_id).await;
        assert!(
            ok,
            "expected OK true for {trigger_label}, got false ({message:?})"
        );
        assert_eq!(message, "");
        peer.pending_events
            .iter()
            .filter(|(sub, _)| sub == &sub_id)
            .map(|(_, ev)| ev.id)
            .collect()
    };
    let expected: Vec<EventId> = expected_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|label| w.event(label).id)
        .collect();
    assert_eq!(
        pre_ok, expected,
        "expected broadcasts before OK true on {sub_id}"
    );
}

#[then(expr = "on_stored was called {int} times")]
fn then_on_stored_calls(w: &mut W, expected: usize) {
    let calls = w
        .on_stored_calls
        .as_ref()
        .expect("on_stored_calls present")
        .load(Ordering::SeqCst);
    assert_eq!(calls, expected);
}

#[then(expr = "exactly {int} concurrent write succeeded and {int} failed with prefix {string}")]
fn then_concurrent_race_outcomes(w: &mut W, ok_count: usize, fail_count: usize, prefix: String) {
    let accepted = w.race_results.iter().filter(|(ok, _)| *ok).count();
    let rejected: Vec<&str> = w
        .race_results
        .iter()
        .filter(|(ok, _)| !*ok)
        .map(|(_, msg)| msg.as_str())
        .collect();
    assert_eq!(accepted, ok_count, "race results: {:?}", w.race_results);
    assert_eq!(
        rejected.len(),
        fail_count,
        "race results: {:?}",
        w.race_results
    );
    for msg in rejected {
        assert!(
            msg.starts_with(&prefix),
            "expected rejection {msg:?} to start with {prefix:?}"
        );
    }
}

#[then("no concurrent stored on_write or on_stored overlap occurred")]
fn then_no_concurrent_overlap(w: &mut W) {
    let overlapped = w
        .overlap_detected
        .as_ref()
        .expect("overlap_detected present")
        .load(Ordering::SeqCst);
    assert!(
        !overlapped,
        "concurrent stored on_write or on_stored overlapped"
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
