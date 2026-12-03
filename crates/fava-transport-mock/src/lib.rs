//! An in-memory [`Transport`] a test controls, in place of `fava-transport-websocket`.
//!
//! Each relay URL is a [`MockRelay`] that stores events and answers a `REQ` the way a relay does:
//! the newest matching stored events up to each filter's `limit`, newest first, then `EOSE`; an
//! `EVENT` is recorded and answered `OK true`. The test decides what each relay holds
//! ([`MockRelay::store`]) and when new events arrive on the open `REQ`s ([`MockRelay::push`]), can
//! hold answers back and release them ([`MockRelay::silent`], [`MockRelay::answer_held`]), refuse
//! `REQ`s and `EVENT`s ([`MockRelay::refuse`]), take a relay offline or end its connection
//! ([`MockRelay::disconnect`]), serve a NIP-11 document ([`MockRelay::document`]), count connection
//! attempts ([`MockRelay::connects`]), observe raw traffic as the real transport does
//! (`on_traffic`), and reads every `REQ`, `CLOSE` and `EVENT` written, in order
//! ([`MockTransport::sent`]).
//!
//! A relay in step-by-step mode ([`MockRelay::stepped`]) answers nothing by itself: the test
//! accepts each connection ([`MockRelay::next_connect`]), takes each message written
//! ([`MockRelay::next_write`]), answers each NIP-11 fetch ([`MockRelay::next_document`]) and sends
//! whatever the relay sends ([`MockRelay::reply`]).
//!
//! ```
//! use fava_primitives::RelayUrl;
//! use fava_relay::Transport;
//! use fava_transport_mock::MockTransport;
//!
//! let transport = MockTransport::new();
//! let url = RelayUrl::parse("wss://a.example").unwrap();
//! transport.relay(&url).store([]);
//! let _: &dyn Transport = &transport;
//! assert!(transport.sent().is_empty());
//! ```

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_primitives::{Event, FilterSnapshot, RelayUrl, matches_filter};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Traffic, TrafficCallback, Transport,
    TransportConnection, TransportError, TransportSession, encode,
};
use tokio::sync::{mpsc, oneshot};

/// A message written to a relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Req {
        relay: RelayUrl,
        id: String,
        filters: Vec<FilterSnapshot>,
    },
    Close {
        relay: RelayUrl,
        id: String,
    },
    Event {
        relay: RelayUrl,
        event: Event,
    },
    Auth {
        relay: RelayUrl,
        event: Event,
    },
}

/// The transport: one [`MockRelay`] per URL, created on first use. Clones share the relays.
#[derive(Clone, Default)]
pub struct MockTransport(Arc<World>);

#[derive(Default)]
struct World {
    relays: Mutex<BTreeMap<RelayUrl, MockRelay>>,
    sent: Mutex<Vec<Sent>>,
    silent: AtomicBool,
    refuse: AtomicBool,
    offline: Mutex<BTreeSet<RelayUrl>>,
}

impl MockTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// The relay at `url`.
    pub fn relay(&self, url: &RelayUrl) -> MockRelay {
        self.0
            .relays
            .lock()
            .unwrap()
            .entry(url.clone())
            .or_insert_with(|| MockRelay(Arc::new(RelayState::new(Arc::downgrade(&self.0)))))
            .clone()
    }

    /// Every `REQ`, `CLOSE` and `EVENT` written to any relay, in the order written.
    pub fn sent(&self) -> Vec<Sent> {
        self.0.sent.lock().unwrap().clone()
    }

    /// The `REQ`s written to any relay, in order: relay, subscription id, filters.
    pub fn reqs(&self) -> Vec<(RelayUrl, String, Vec<FilterSnapshot>)> {
        self.sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Req { relay, id, filters } => Some((relay, id, filters)),
                Sent::Close { .. } | Sent::Event { .. } | Sent::Auth { .. } => None,
            })
            .collect()
    }

    /// The `EVENT`s written to any relay, in order: relay, event.
    pub fn events(&self) -> Vec<(RelayUrl, Event)> {
        self.sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Event { relay, event } => Some((relay, event)),
                Sent::Req { .. } | Sent::Close { .. } | Sent::Auth { .. } => None,
            })
            .collect()
    }

    /// The `AUTH`s written to any relay, in order: relay, event.
    pub fn auths(&self) -> Vec<(RelayUrl, Event)> {
        self.sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Auth { relay, event } => Some((relay, event)),
                Sent::Req { .. } | Sent::Close { .. } | Sent::Event { .. } => None,
            })
            .collect()
    }

    /// Whether a `CLOSE` for subscription `id` was written.
    pub fn closed(&self, id: &str) -> bool {
        self.sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { id: closed, .. } if closed == id))
    }

    /// The default for relays without their own [`MockRelay::silent`]: while on, they keep each
    /// `REQ` open and each `EVENT` and answer nothing; [`MockRelay::answer_held`] answers what they
    /// kept.
    pub fn silent(&self, on: bool) {
        self.0.silent.store(on, Ordering::Release);
    }

    /// The default for relays without their own [`MockRelay::refuse`]: while on, they answer every
    /// `REQ` with `CLOSED` and every `EVENT` with `OK false`.
    pub fn refuse(&self, on: bool) {
        self.0.refuse.store(on, Ordering::Release);
    }

    /// While on, connecting to `url` fails.
    pub fn offline(&self, url: &RelayUrl, on: bool) {
        let mut offline = self.0.offline.lock().unwrap();
        if on {
            offline.insert(url.clone());
        } else {
            offline.remove(url);
        }
    }

    /// A new connection to `url`, tracked alongside any other open connections to the same URL.
    fn open_session(&self, url: &RelayUrl) -> (TransportSession, MockSession) {
        let (incoming, received) = mpsc::channel(1000);
        let (answers, answering) = mpsc::unbounded_channel();
        let relay = self.relay(url);
        let id = relay.0.next_session_id.fetch_add(1, Ordering::AcqRel);
        let session = Arc::new(Session {
            id,
            url: url.clone(),
            incoming: Mutex::new(Some(incoming)),
            answers: Mutex::new(Some(answers)),
            open: Mutex::new(BTreeMap::new()),
            held: Mutex::new(Vec::new()),
            traffic: Mutex::new(None),
            order: Mutex::new(()),
            closed: AtomicBool::new(false),
            ended: tokio::sync::Notify::new(),
            liveness_checks: AtomicUsize::new(0),
        });
        tokio::spawn(answer_in_order(
            Arc::downgrade(&relay.0),
            Arc::downgrade(&session),
            answering,
        ));
        relay.0.register_session(Arc::clone(&session));
        let mock_session = MockSession {
            relay: Arc::downgrade(&relay.0),
            session: Arc::clone(&session),
        };
        let transport_session = TransportSession {
            connection: Arc::new(Writer {
                transport: self.clone(),
                relay: Arc::downgrade(&relay.0),
                session,
            }),
            incoming: received,
        };
        (transport_session, mock_session)
    }
}

impl Transport for MockTransport {
    fn connect(&self, url: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let relay = self.relay(&url);
        relay.0.connects.fetch_add(1, Ordering::AcqRel);
        if self.0.offline.lock().unwrap().contains(&url) {
            return Box::pin(async { Err(TransportError::new("connection refused")) });
        }
        if relay.0.stepped.load(Ordering::Acquire) {
            let (grant, granted) = oneshot::channel();
            relay.0.connects_waiting.push(Connect {
                transport: self.clone(),
                url,
                grant,
            });
            return Box::pin(async move {
                granted
                    .await
                    .map_err(|_| TransportError::new("connection refused"))?
            });
        }
        let (session, _mock_session) = self.open_session(&url);
        Box::pin(async move { Ok(session) })
    }

    fn document(
        &self,
        url: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        let relay = self.relay(&url);
        if relay.0.stepped.load(Ordering::Acquire) {
            let (answer, answered) = oneshot::channel();
            relay.0.documents_waiting.push(DocumentFetch { answer });
            return Box::pin(async move {
                answered
                    .await
                    .map_err(|_| TransportError::new("document fetch dropped"))?
            });
        }
        let document = relay.0.document.lock().unwrap().clone();
        Box::pin(async move { Ok(document) })
    }
}

/// A queue the test takes from, in order, waiting for the next item.
struct Queue<T> {
    items: mpsc::UnboundedSender<T>,
    next: tokio::sync::Mutex<mpsc::UnboundedReceiver<T>>,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        let (items, next) = mpsc::unbounded_channel();
        Self {
            items,
            next: tokio::sync::Mutex::new(next),
        }
    }
}

impl<T> Queue<T> {
    fn push(&self, item: T) {
        let _ = self.items.send(item);
    }

    async fn next(&self) -> T {
        self.next
            .lock()
            .await
            .recv()
            .await
            .expect("the queue keeps its sender")
    }
}

/// One relay. Clones share it.
#[derive(Clone)]
pub struct MockRelay(Arc<RelayState>);

struct RelayState {
    world: Weak<World>,
    stored: Mutex<Vec<Event>>,
    sessions: Mutex<Vec<Arc<Session>>>,
    next_session_id: AtomicUsize,
    cap: AtomicUsize,
    strays: Mutex<Vec<Event>>,
    silent: Mutex<Option<bool>>,
    refuse: Mutex<Option<bool>>,
    connects: AtomicUsize,
    liveness_checks: AtomicUsize,
    document: Mutex<Option<serde_json::Value>>,
    stepped: AtomicBool,
    connects_waiting: Queue<Connect>,
    writes_waiting: Queue<Write>,
    documents_waiting: Queue<DocumentFetch>,
}

impl RelayState {
    fn new(world: Weak<World>) -> Self {
        Self {
            world,
            stored: Mutex::default(),
            sessions: Mutex::default(),
            next_session_id: AtomicUsize::default(),
            cap: AtomicUsize::default(),
            strays: Mutex::default(),
            silent: Mutex::default(),
            refuse: Mutex::default(),
            connects: AtomicUsize::default(),
            liveness_checks: AtomicUsize::default(),
            document: Mutex::default(),
            stepped: AtomicBool::default(),
            connects_waiting: Queue::default(),
            writes_waiting: Queue::default(),
            documents_waiting: Queue::default(),
        }
    }

    fn prune_sessions(sessions: &mut Vec<Arc<Session>>) -> Vec<Arc<Session>> {
        let mut dead = Vec::new();
        sessions.retain(|session| {
            if session.is_live() {
                true
            } else {
                dead.push(Arc::clone(session));
                false
            }
        });
        dead
    }

    fn register_session(&self, session: Arc<Session>) {
        let dead = {
            let mut sessions = self.sessions.lock().unwrap();
            let dead = Self::prune_sessions(&mut sessions);
            sessions.push(session);
            dead
        };
        for session in dead {
            session.close();
        }
    }

    fn live_sessions(&self) -> Vec<Arc<Session>> {
        let (live, dead) = {
            let mut sessions = self.sessions.lock().unwrap();
            let dead = Self::prune_sessions(&mut sessions);
            (sessions.clone(), dead)
        };
        for session in dead {
            session.close();
        }
        live
    }

    fn remove_session(&self, id: usize) {
        self.sessions
            .lock()
            .unwrap()
            .retain(|session| session.id != id);
    }
}

/// One open connection to a [`MockRelay`]. Clones share it.
#[derive(Clone)]
pub struct MockSession {
    relay: Weak<RelayState>,
    session: Arc<Session>,
}

impl PartialEq for MockSession {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.session, &other.session)
    }
}

impl Eq for MockSession {}

impl std::fmt::Debug for MockSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockSession")
            .field("id", &self.session.id)
            .field("url", &self.session.url)
            .field("open", &self.session.is_live())
            .finish()
    }
}

impl MockSession {
    /// Ends this connection without affecting other open connections to the same relay.
    pub fn disconnect(&self) {
        self.session.close();
        if let Some(relay) = self.relay.upgrade() {
            relay.remove_session(self.session.id);
        }
    }

    /// Sends `message` to the client on this connection, as the relay would.
    pub async fn reply(&self, message: RelayMessage) {
        self.session.deliver(message).await;
    }

    /// How many `REQ`s and `EVENT`s this connection received while silent and has not answered.
    pub fn held(&self) -> usize {
        if !self.session.is_live() {
            return 0;
        }
        self.session.held.lock().unwrap().len()
    }

    /// Answers the `REQ`s and `EVENT`s held on this connection while silent.
    pub async fn answer_held(&self) {
        let Some(relay) = self.relay.upgrade().map(MockRelay) else {
            return;
        };
        relay.answer_held_on(&self.session).await;
    }

    /// Whether this connection is still open.
    pub fn is_open(&self) -> bool {
        self.session.is_live()
    }

    /// Total `TransportConnection::check_liveness` calls received on this specific session.
    pub fn liveness_checks(&self) -> usize {
        self.session.liveness_checks.load(Ordering::Acquire)
    }
}

/// What a connection reads from and tells the test about.
struct Session {
    id: usize,
    url: RelayUrl,
    /// `None` once the connection ended.
    incoming: Mutex<Option<mpsc::Sender<Result<RelayMessage, TransportError>>>>,
    /// What the relay answers on its own, in the order written. A write does not wait for its
    /// answer to be read, so an answer of any size cannot block the client that reads it.
    answers: Mutex<Option<mpsc::UnboundedSender<Held>>>,
    /// Subscriptions currently open on this connection.
    open: Mutex<BTreeMap<String, Vec<FilterSnapshot>>>,
    /// `REQ`s and `EVENT`s received on this connection while silent and not answered yet.
    held: Mutex<Vec<Held>>,
    traffic: Mutex<Option<TrafficCallback>>,
    /// Serializes the traffic callback.
    order: Mutex<()>,
    closed: AtomicBool,
    /// Wakes writes in flight when the connection ends.
    ended: tokio::sync::Notify,
    liveness_checks: AtomicUsize,
}

impl Session {
    fn is_live(&self) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        self.incoming
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|incoming| !incoming.is_closed())
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.ended.notify_waiters();
        self.incoming.lock().unwrap().take();
        self.answers.lock().unwrap().take();
        self.open.lock().unwrap().clear();
        self.held.lock().unwrap().clear();
    }

    fn observe(&self, traffic: impl FnOnce() -> Traffic<'static>) {
        let callback = self.traffic.lock().unwrap().clone();
        if let Some(callback) = callback {
            let _order = self.order.lock().unwrap();
            callback(&self.url, traffic());
        }
    }

    fn observe_text(
        &self,
        text: impl FnOnce() -> String,
        traffic: for<'a> fn(&'a str) -> Traffic<'a>,
    ) {
        let callback = self.traffic.lock().unwrap().clone();
        if let Some(callback) = callback {
            let text = text();
            let _order = self.order.lock().unwrap();
            callback(&self.url, traffic(&text));
        }
    }

    async fn deliver(&self, message: RelayMessage) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let incoming = self.incoming.lock().unwrap().clone();
        let Some(incoming) = incoming else {
            return;
        };
        if incoming.is_closed() {
            return;
        }
        self.observe_text(|| relay_text(&message), |text| Traffic::Received(text));
        let _ = incoming.send(Ok(message)).await;
    }
}

enum Held {
    Req(String, Vec<FilterSnapshot>),
    Event(Event),
    Auth(Event),
}

/// Answers each message of one connection in turn. Ends when the connection closes or is dropped.
async fn answer_in_order(
    relay: Weak<RelayState>,
    session: Weak<Session>,
    mut answers: mpsc::UnboundedReceiver<Held>,
) {
    while let Some(held) = answers.recv().await {
        let (Some(relay), Some(session)) = (relay.upgrade().map(MockRelay), session.upgrade())
        else {
            return;
        };
        if !session.is_live() {
            return;
        }
        match held {
            Held::Req(subscription_id, filters) => {
                relay
                    .answer_req_on(&session, subscription_id, &filters)
                    .await;
            }
            Held::Event(event) => relay.answer_event_on(&session, &event).await,
            Held::Auth(event) => relay.answer_auth_on(&session, &event).await,
        }
    }
}

impl MockRelay {
    /// History: stored, answered to later `REQ`s, never pushed to open ones.
    pub fn store(&self, events: impl IntoIterator<Item = Event>) {
        self.0.stored.lock().unwrap().extend(events);
    }

    /// A new event: stored, and sent on every open `REQ` it matches across all open connections.
    pub async fn push(&self, event: Event) {
        self.0.stored.lock().unwrap().push(event.clone());
        let sessions = self.0.live_sessions();
        for session in sessions {
            let matching: Vec<String> = session
                .open
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, filters)| filters.iter().any(|filter| matches_filter(&event, filter)))
                .map(|(id, _)| id.clone())
                .collect();
            for subscription_id in matching {
                session
                    .deliver(RelayMessage::Event {
                        subscription_id,
                        event: event.clone(),
                    })
                    .await;
            }
        }
    }

    /// The most events the relay returns per filter, whatever the limit asked; 0 for no cap.
    pub fn cap(&self, cap: usize) {
        self.0.cap.store(cap, Ordering::Release);
    }

    /// An event the relay sends after its answer to every `REQ`, whether or not the `REQ` asks
    /// for it.
    pub fn stray(&self, event: Event) {
        self.0.strays.lock().unwrap().push(event);
    }

    /// Whether this relay holds `REQ`s and `EVENT`s unanswered, whatever the transport's
    /// [`MockTransport::silent`] says.
    pub fn silent(&self, on: bool) {
        *self.0.silent.lock().unwrap() = Some(on);
    }

    /// Whether this relay refuses `REQ`s with `CLOSED` and `EVENT`s with `OK false`, whatever the
    /// transport's [`MockTransport::refuse`] says.
    pub fn refuse(&self, on: bool) {
        *self.0.refuse.lock().unwrap() = Some(on);
    }

    /// How many `REQ`s and `EVENT`s the relay received while silent and has not answered, across
    /// all open connections.
    pub fn held(&self) -> usize {
        self.0
            .live_sessions()
            .into_iter()
            .map(|session| session.held.lock().unwrap().len())
            .sum()
    }

    /// Answers the `REQ`s and `EVENT`s held while silent, each on the connection that sent it.
    pub async fn answer_held(&self) {
        let sessions = self.0.live_sessions();
        for session in sessions {
            self.answer_held_on(&session).await;
        }
    }

    async fn answer_held_on(&self, session: &Session) {
        let held = std::mem::take(&mut *session.held.lock().unwrap());
        for held in held {
            if !session.is_live() {
                return;
            }
            match held {
                Held::Req(subscription_id, filters) => {
                    self.answer_req_on(session, subscription_id, &filters).await;
                }
                Held::Event(event) => self.answer_event_on(session, &event).await,
                Held::Auth(event) => self.answer_auth_on(session, &event).await,
            }
        }
    }

    /// The NIP-11 document the relay serves; none until set.
    pub fn document(&self, document: serde_json::Value) {
        *self.0.document.lock().unwrap() = Some(document);
    }

    /// How many connection attempts the transport made to this relay, failed ones included.
    pub fn connects(&self) -> usize {
        self.0.connects.load(Ordering::Acquire)
    }

    /// Total `TransportConnection::check_liveness` calls received across sessions of this relay.
    pub fn liveness_checks(&self) -> usize {
        self.0.liveness_checks.load(Ordering::Acquire)
    }

    /// Every currently open connection to this relay, in the order opened.
    pub fn sessions(&self) -> Vec<MockSession> {
        self.0
            .live_sessions()
            .into_iter()
            .map(|session| MockSession {
                relay: Arc::downgrade(&self.0),
                session,
            })
            .collect()
    }

    /// Ends every open connection: the relay forgets what each had open and each client sees its
    /// session end, so it reconnects while it has demand.
    pub fn disconnect(&self) {
        let sessions = std::mem::take(&mut *self.0.sessions.lock().unwrap());
        for session in sessions {
            session.close();
        }
    }

    /// Sends `message` to the client on the most recently opened live connection, as the relay
    /// would. For multi-connection tests, use [`MockSession::reply`] on a specific session.
    pub async fn reply(&self, message: RelayMessage) {
        if let Some(session) = self.0.live_sessions().pop() {
            session.deliver(message).await;
            return;
        }
        assert!(
            self.0.next_session_id.load(Ordering::Acquire) > 0,
            "connected"
        );
    }

    /// While on, the relay answers nothing itself and the test does each step: it accepts or
    /// refuses each connection ([`MockRelay::next_connect`]), takes each message written
    /// ([`MockRelay::next_write`]), answers each NIP-11 fetch ([`MockRelay::next_document`]) and
    /// sends what the relay sends ([`MockRelay::reply`]). Turn it on before the first connection.
    pub fn stepped(&self, on: bool) {
        self.0.stepped.store(on, Ordering::Release);
    }

    /// The next connection attempt on a [stepped](MockRelay::stepped) relay, waiting for one.
    pub async fn next_connect(&self) -> Connect {
        self.0.connects_waiting.next().await
    }

    /// The next message written on a [stepped](MockRelay::stepped) relay, waiting for one. Its
    /// write stays in flight until the test finishes it.
    pub async fn next_write(&self) -> Write {
        self.0.writes_waiting.next().await
    }

    /// The next NIP-11 fetch on a [stepped](MockRelay::stepped) relay, waiting for one.
    pub async fn next_document(&self) -> DocumentFetch {
        self.0.documents_waiting.next().await
    }

    fn silent_now(&self) -> bool {
        let own = *self.0.silent.lock().unwrap();
        own.unwrap_or_else(|| {
            self.0
                .world
                .upgrade()
                .is_some_and(|world| world.silent.load(Ordering::Acquire))
        })
    }

    fn refuse_now(&self) -> bool {
        let own = *self.0.refuse.lock().unwrap();
        own.unwrap_or_else(|| {
            self.0
                .world
                .upgrade()
                .is_some_and(|world| world.refuse.load(Ordering::Acquire))
        })
    }

    /// `CLOSED` when refusing, otherwise the newest matching events up to each filter's limit
    /// (and the cap), newest first, the strays, then `EOSE`.
    async fn answer_req_on(
        &self,
        session: &Session,
        subscription_id: String,
        filters: &[FilterSnapshot],
    ) {
        if self.refuse_now() {
            session
                .deliver(RelayMessage::Closed {
                    subscription_id,
                    message: "rate-limited: slow down".to_owned(),
                })
                .await;
            return;
        }
        let cap = match self.0.cap.load(Ordering::Acquire) {
            0 => usize::MAX,
            cap => cap,
        };
        let mut answer = BTreeMap::new();
        for filter in filters {
            let mut matching: Vec<Event> = self
                .0
                .stored
                .lock()
                .unwrap()
                .iter()
                .filter(|event| matches_filter(event, filter))
                .cloned()
                .collect();
            matching.sort_by_key(|event| (Reverse(event.created_at), event.id));
            matching.truncate(filter.limit.unwrap_or(usize::MAX).min(cap));
            answer.extend(matching.into_iter().map(|event| (event.id, event)));
        }
        // Newest first (NIP-01).
        let mut answer: Vec<Event> = answer.into_values().collect();
        answer.sort_by_key(|event| (Reverse(event.created_at), event.id));
        answer.extend(self.0.strays.lock().unwrap().iter().cloned());
        for event in answer {
            if !session.is_live() {
                return;
            }
            session
                .deliver(RelayMessage::Event {
                    subscription_id: subscription_id.clone(),
                    event,
                })
                .await;
        }
        if session.is_live() {
            session
                .deliver(RelayMessage::Eose { subscription_id })
                .await;
        }
    }

    /// `OK false` when refusing, otherwise `OK true`.
    async fn answer_event_on(&self, session: &Session, event: &Event) {
        let refused = self.refuse_now();
        session
            .deliver(RelayMessage::Ok {
                event_id: event.id,
                accepted: !refused,
                message: Some(if refused { "blocked: refused" } else { "" }.to_owned()),
            })
            .await;
    }

    /// `OK false "refused"` when refusing, otherwise `OK true ""`.
    async fn answer_auth_on(&self, session: &Session, event: &Event) {
        let refused = self.refuse_now();
        session
            .deliver(RelayMessage::Ok {
                event_id: event.id,
                accepted: !refused,
                message: Some(if refused { "refused" } else { "" }.to_owned()),
            })
            .await;
    }
}

/// A connection attempt on a stepped relay. Dropping it refuses the connection.
pub struct Connect {
    transport: MockTransport,
    url: RelayUrl,
    grant: oneshot::Sender<Result<TransportSession, TransportError>>,
}

impl Connect {
    /// Opens the connection and returns a handle to that session.
    pub fn accept(self) -> MockSession {
        let (session, mock_session) = self.transport.open_session(&self.url);
        if self.grant.send(Ok(session)).is_err() {
            mock_session.disconnect();
        }
        mock_session
    }

    /// Fails the attempt.
    pub fn refuse(self) {
        let _ = self
            .grant
            .send(Err(TransportError::new("connection refused")));
    }
}

/// A message written on a stepped relay. The write stays in flight until it is finished or
/// dropped.
pub struct Write {
    message: ClientMessage,
    done: oneshot::Sender<()>,
    session: MockSession,
}

impl Write {
    /// The message written.
    pub fn message(&self) -> &ClientMessage {
        &self.message
    }

    /// The connection that wrote this message.
    pub fn session(&self) -> MockSession {
        self.session.clone()
    }

    /// Completes the write and returns the message.
    pub fn finish(self) -> ClientMessage {
        let _ = self.done.send(());
        self.message
    }
}

/// A NIP-11 fetch on a stepped relay. Dropping it fails the fetch.
pub struct DocumentFetch {
    answer: oneshot::Sender<Result<Option<serde_json::Value>, TransportError>>,
}

impl DocumentFetch {
    /// Answers the fetch.
    pub fn answer(self, document: Result<Option<serde_json::Value>, TransportError>) {
        let _ = self.answer.send(document);
    }
}

struct Writer {
    transport: MockTransport,
    relay: Weak<RelayState>,
    session: Arc<Session>,
}

fn closed() -> TransportError {
    TransportError::new("connection is closed")
}

/// The text of a message a relay sends, as it is on the wire.
fn relay_text(message: &RelayMessage) -> String {
    match message {
        RelayMessage::Event {
            subscription_id,
            event,
        } => serde_json::json!(["EVENT", subscription_id, event]),
        RelayMessage::Eose { subscription_id } => serde_json::json!(["EOSE", subscription_id]),
        RelayMessage::Closed {
            subscription_id,
            message,
        } => serde_json::json!(["CLOSED", subscription_id, message]),
        RelayMessage::Ok {
            event_id,
            accepted,
            message,
        } => serde_json::json!(["OK", event_id.to_string(), accepted, message]),
        RelayMessage::Notice { message } => serde_json::json!(["NOTICE", message]),
        RelayMessage::Auth { challenge } => serde_json::json!(["AUTH", challenge]),
    }
    .to_string()
}

impl Writer {
    /// Records `message`, then lets the relay answer it.
    async fn receive(&self, message: ClientMessage) -> Result<(), TransportError> {
        let world = Arc::clone(&self.transport.0);
        let url = self.session.url.clone();
        let relay = self.transport.relay(&url);
        let stepped = relay.0.stepped.load(Ordering::Acquire);
        let answer = match &message {
            ClientMessage::Req {
                subscription_id,
                filters,
            } => {
                world.sent.lock().unwrap().push(Sent::Req {
                    relay: url,
                    id: subscription_id.clone(),
                    filters: filters.clone(),
                });
                let mut open = self.session.open.lock().unwrap();
                if !self.session.closed.load(Ordering::Acquire) {
                    open.insert(subscription_id.clone(), filters.clone());
                }
                Held::Req(subscription_id.clone(), filters.clone())
            }
            ClientMessage::Close { subscription_id } => {
                self.session.open.lock().unwrap().remove(subscription_id);
                world.sent.lock().unwrap().push(Sent::Close {
                    relay: url,
                    id: subscription_id.clone(),
                });
                // A `CLOSE` is never answered.
                if stepped {
                    return self.hand_over(&relay, message).await;
                }
                self.session.observe(|| Traffic::Sent);
                return Ok(());
            }
            ClientMessage::Event(event) => {
                world.sent.lock().unwrap().push(Sent::Event {
                    relay: url,
                    event: event.clone(),
                });
                Held::Event(event.clone())
            }
            ClientMessage::Auth(event) => {
                world.sent.lock().unwrap().push(Sent::Auth {
                    relay: url,
                    event: event.clone(),
                });
                Held::Auth(event.clone())
            }
        };
        if stepped {
            return self.hand_over(&relay, message).await;
        }
        self.session.observe(|| Traffic::Sent);
        if relay.silent_now() {
            let mut held = self.session.held.lock().unwrap();
            if !self.session.closed.load(Ordering::Acquire) {
                held.push(answer);
            }
            return Ok(());
        }
        let answers = self.session.answers.lock().unwrap().clone();
        if let Some(answers) = answers {
            let _ = answers.send(answer);
        }
        Ok(())
    }

    /// Gives `message` to the test; the write ends when the test finishes it.
    async fn hand_over(
        &self,
        relay: &MockRelay,
        message: ClientMessage,
    ) -> Result<(), TransportError> {
        let (done, finished) = oneshot::channel();
        let session = MockSession {
            relay: Arc::downgrade(&relay.0),
            session: Arc::clone(&self.session),
        };
        relay.0.writes_waiting.push(Write {
            message,
            done,
            session,
        });
        let ended = self.session.ended.notified();
        tokio::pin!(ended);
        // Register before checking, so an end between the check and the wait is not missed.
        ended.as_mut().enable();
        if self.session.closed.load(Ordering::Acquire) {
            return Err(closed());
        }
        tokio::select! {
            _ = finished => {}
            _ = ended => return Err(closed()),
        }
        self.session.observe(|| Traffic::Sent);
        Ok(())
    }
}

impl TransportConnection for Writer {
    fn close(&self) {
        self.session.close();
        if let Some(relay) = self.relay.upgrade() {
            relay.remove_session(self.session.id);
        }
    }

    fn check_liveness(&self) {
        if self.session.closed.load(Ordering::Acquire) {
            return;
        }
        self.session.liveness_checks.fetch_add(1, Ordering::AcqRel);
        if let Some(relay) = self.relay.upgrade() {
            relay.liveness_checks.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn on_traffic(
        &self,
        callback: Option<TrafficCallback>,
    ) -> BoxFuture<Result<(), TransportError>> {
        let session = Arc::clone(&self.session);
        Box::pin(async move {
            if session.closed.load(Ordering::Acquire) {
                return Err(closed());
            }
            *session.traffic.lock().unwrap() = callback;
            Ok(())
        })
    }

    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let writer = Writer {
            transport: self.transport.clone(),
            relay: self.relay.clone(),
            session: Arc::clone(&self.session),
        };
        Box::pin(async move {
            if writer.session.closed.load(Ordering::Acquire) {
                return Err(closed());
            }
            writer.session.observe_text(
                || encode(&message).expect("a message encodes"),
                |text| Traffic::Sending(text),
            );
            writer.receive(message).await
        })
    }
}

#[cfg(test)]
mod tests {
    use fava_event_model::EventInput;
    use fava_primitives::{EventId, KIND_TEXT_NOTE};
    use fava_relay::{Connection, Relay, ReqOptions, SendOutcome};
    use fava_test_support::TestAccount;

    use super::*;

    fn url() -> RelayUrl {
        RelayUrl::parse("wss://a.example").unwrap()
    }

    fn relay_over(transport: &MockTransport) -> Relay {
        Relay::builder(
            url(),
            Arc::new(transport.clone()),
            EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .build()
    }

    async fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("condition not reached");
    }

    fn notes() -> Vec<FilterSnapshot> {
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]
    }

    #[tokio::test]
    async fn an_event_is_recorded_answered_and_refused_per_relay() {
        let transport = MockTransport::new();
        let relay = relay_over(&transport);
        let event = TestAccount::new("alice").note("hello", 1).await;

        assert!(matches!(
            relay.send(event.clone(), None).await,
            Some(SendOutcome::Accepted { .. })
        ));
        assert_eq!(transport.events(), [(url(), event.clone())]);

        transport.relay(&url()).refuse(true);
        assert!(matches!(
            relay.send(event.clone(), None).await,
            Some(SendOutcome::Refused { .. })
        ));

        // The relay's own setting wins over the transport's.
        transport.refuse(true);
        transport.relay(&url()).refuse(false);
        assert!(matches!(
            relay.send(event, None).await,
            Some(SendOutcome::Accepted { .. })
        ));
    }

    #[tokio::test]
    async fn an_answer_of_more_events_than_the_channel_holds_reaches_the_client() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let account = TestAccount::new("alice");
        let mut events = Vec::new();
        for n in 0..2500 {
            events.push(account.note(&format!("note {n}"), n).await);
        }
        mock.store(events);
        let heard = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&heard);
        let relay = Relay::builder(
            url(),
            Arc::new(transport.clone()),
            EventInput {
                record: Arc::new(move |_, _| {
                    counted.fetch_add(1, Ordering::AcqRel);
                }),
                settled: Arc::new(|task| task()),
            },
        )
        .build();
        let req = relay.request(notes(), ReqOptions::default());
        let mut progress = req.progress();
        while !progress.snapshot().eose {
            tokio::time::timeout(std::time::Duration::from_secs(10), progress.changed())
                .await
                .expect("the answer never reached EOSE")
                .unwrap();
        }
        assert_eq!(heard.load(Ordering::Acquire), 2500);
    }

    #[tokio::test]
    async fn a_silent_relay_holds_an_event_until_answered() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        mock.silent(true);
        let relay = relay_over(&transport);
        let send = relay.send(TestAccount::new("alice").note("held", 1).await, None);
        until(|| mock.held() == 1).await;

        mock.answer_held().await;
        assert!(matches!(send.await, Some(SendOutcome::Accepted { .. })));
    }

    #[tokio::test]
    async fn disconnect_makes_the_relay_reconnect_and_connects_counts_the_attempts() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let relay = relay_over(&transport);
        let _req = relay.request(notes(), ReqOptions::default());
        until(|| transport.reqs().len() == 1).await;
        assert_eq!(mock.connects(), 1);

        mock.disconnect();
        until(|| transport.reqs().len() == 2).await;
        assert_eq!(mock.connects(), 2);
    }

    #[tokio::test]
    async fn a_relay_serves_its_document() {
        let transport = MockTransport::new();
        transport
            .relay(&url())
            .document(serde_json::json!({"name": "mock"}));
        let relay = relay_over(&transport);
        let mut document = relay.nip11();
        while document.snapshot().is_none() {
            document.changed().await.unwrap();
        }
        assert_eq!(
            document
                .snapshot()
                .as_ref()
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .fields,
            serde_json::json!({"name": "mock"})
        );
    }

    #[tokio::test]
    async fn traffic_sees_what_the_real_transport_shows() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let relay = relay_over(&transport);
        let _req = relay.request(notes(), ReqOptions::default());
        until(|| relay.transport().is_some()).await;
        let log = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&log);
        relay
            .transport()
            .unwrap()
            .on_traffic(Some(Arc::new(move |_, traffic| {
                recorded.lock().unwrap().push(match traffic {
                    Traffic::Sending(text) => format!("sending {text}"),
                    Traffic::Sent => "sent".to_owned(),
                    Traffic::SendFailed(error) => format!("failed {error}"),
                    Traffic::Received(text) => format!("received {text}"),
                });
            })))
            .await
            .unwrap();

        until(|| !transport.reqs().is_empty()).await;
        mock.push(TestAccount::new("alice").note("seen", 1).await)
            .await;
        let received_event = || {
            log.lock()
                .unwrap()
                .iter()
                .any(|line| line.starts_with("received [\"EVENT\","))
        };
        until(received_event).await;
    }

    #[tokio::test]
    async fn a_stepped_relay_waits_for_the_test_at_each_step() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        mock.stepped(true);
        let relay = relay_over(&transport);
        let _req = relay.request(notes(), ReqOptions::default());

        mock.next_connect().await.accept();
        let write = mock.next_write().await;
        let ClientMessage::Req {
            subscription_id, ..
        } = write.finish()
        else {
            panic!("expected REQ");
        };
        mock.reply(RelayMessage::Eose { subscription_id }).await;

        mock.disconnect();
        mock.next_connect().await.refuse();
        assert_eq!(mock.connects(), 2);
    }

    fn recording_relay(transport: &MockTransport) -> (Relay, Arc<Mutex<Vec<EventId>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let relay = Relay::builder(
            url(),
            Arc::new(transport.clone()),
            EventInput {
                record: Arc::new(move |arrival, _| {
                    recorded.lock().unwrap().push(arrival.event.id);
                }),
                settled: Arc::new(|task| task()),
            },
        )
        .build();
        (relay, seen)
    }

    #[tokio::test]
    async fn concurrent_relays_share_url_exchange_frames_and_disconnect_independently() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");

        let (relay_a, seen_a) = recording_relay(&transport);
        let (relay_b, seen_b) = recording_relay(&transport);

        let filter_a = vec![
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .author(alice.public_key()),
        ];
        let filter_b = vec![
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .author(bob.public_key()),
        ];

        let req_a = relay_a.request(filter_a, ReqOptions::default());
        let req_b = relay_b.request(filter_b, ReqOptions::default());

        until(|| req_a.progress().snapshot().eose && req_b.progress().snapshot().eose).await;
        assert_eq!(mock.connects(), 2);
        assert_eq!(mock.sessions().len(), 2);

        // Concurrent sends on the two connections both complete on their own sessions.
        let sent_a = alice.note("from alice", 1).await;
        let sent_b = bob.note("from bob", 2).await;
        let (out_a, out_b) = tokio::join!(
            relay_a.send(sent_a.clone(), None),
            relay_b.send(sent_b.clone(), None)
        );
        assert!(matches!(out_a, Some(SendOutcome::Accepted { .. })));
        assert!(matches!(out_b, Some(SendOutcome::Accepted { .. })));

        // Pushed events route only to the session whose open subscription matches.
        let note_a = alice.note("pushed for alice", 3).await;
        let note_b = bob.note("pushed for bob", 4).await;
        mock.push(note_a.clone()).await;
        mock.push(note_b.clone()).await;

        until(|| seen_a.lock().unwrap().contains(&note_a.id)).await;
        until(|| seen_b.lock().unwrap().contains(&note_b.id)).await;
        assert_eq!(*seen_a.lock().unwrap(), vec![sent_a.id, note_a.id]);
        assert_eq!(*seen_b.lock().unwrap(), vec![sent_b.id, note_b.id]);

        // Closing relay_a's demand disconnects only relay_a; relay_b keeps its open session.
        drop(req_a);
        until(|| *relay_a.connection().snapshot() == Connection::Disconnected).await;
        until(|| mock.sessions().len() == 1).await;
        assert_eq!(*relay_b.connection().snapshot(), Connection::Connected);

        let note_b2 = bob.note("still listening", 5).await;
        mock.push(note_b2.clone()).await;
        until(|| seen_b.lock().unwrap().contains(&note_b2.id)).await;
        assert_eq!(
            *seen_b.lock().unwrap(),
            vec![sent_b.id, note_b.id, note_b2.id]
        );
        assert_eq!(*seen_a.lock().unwrap(), vec![sent_a.id, note_a.id]);

        drop(req_b);
    }

    #[tokio::test]
    async fn concurrent_silent_sessions_hold_and_disconnect_independently() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        mock.silent(true);

        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let relay_a = relay_over(&transport);
        let relay_b = relay_over(&transport);

        let send_a = relay_a.send(alice.note("held a", 1).await, None);
        until(|| mock.held() == 1 && mock.sessions().len() == 1).await;
        let session_a = mock.sessions().pop().unwrap();

        let send_b = relay_b.send(bob.note("held b", 2).await, None);
        until(|| mock.held() == 2 && mock.sessions().len() == 2).await;
        let session_b = mock
            .sessions()
            .into_iter()
            .find(|session| session != &session_a)
            .expect("second session");
        assert_eq!(session_a.held(), 1);
        assert_eq!(session_b.held(), 1);

        // Disconnecting session_a clears only its held queue; session_b stays open and held.
        session_a.disconnect();
        assert!(!session_a.is_open());
        assert!(session_b.is_open());
        assert_eq!(session_a.held(), 0);
        assert_eq!(session_b.held(), 1);

        // Because send_a is still retained, relay_a reconnects on a new session while session_b
        // stays undisturbed.
        until(|| mock.connects() == 3 && mock.held() == 2).await;
        let session_a2 = mock
            .sessions()
            .into_iter()
            .find(|session| session != &session_b)
            .expect("reconnected session");
        assert_ne!(session_a2, session_a);
        assert!(session_b.is_open());
        assert_eq!(session_a2.held(), 1);
        assert_eq!(session_b.held(), 1);

        // Answering only session_b completes send_b while leaving session_a2 held.
        session_b.answer_held().await;
        assert!(matches!(send_b.await, Some(SendOutcome::Accepted { .. })));
        assert_eq!(session_b.held(), 0);
        assert_eq!(session_a2.held(), 1);
        assert_eq!(mock.held(), 1);

        mock.answer_held().await;
        assert!(matches!(send_a.await, Some(SendOutcome::Accepted { .. })));
        assert_eq!(mock.held(), 0);
    }

    #[tokio::test]
    async fn concurrent_stepped_sessions_exchange_frames_and_disconnect_independently() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        mock.stepped(true);

        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let (relay_a, seen_a) = recording_relay(&transport);
        let (relay_b, seen_b) = recording_relay(&transport);

        let req_a = relay_a.request(
            vec![
                FilterSnapshot::new()
                    .kind(KIND_TEXT_NOTE)
                    .author(alice.public_key()),
            ],
            ReqOptions::default(),
        );
        let req_b = relay_b.request(
            vec![
                FilterSnapshot::new()
                    .kind(KIND_TEXT_NOTE)
                    .author(bob.public_key()),
            ],
            ReqOptions::default(),
        );

        let session_1 = mock.next_connect().await.accept();
        let session_2 = mock.next_connect().await.accept();
        assert_ne!(session_1, session_2);

        let mut alice_sub = None;
        let mut bob_sub = None;
        for _ in 0..2 {
            let write = mock.next_write().await;
            let session = write.session();
            let ClientMessage::Req {
                subscription_id,
                filters,
            } = write.finish()
            else {
                panic!("expected REQ");
            };
            if filters[0]
                .authors
                .as_ref()
                .is_some_and(|authors| authors.contains(&alice.public_key()))
            {
                alice_sub = Some((session, subscription_id));
            } else if filters[0]
                .authors
                .as_ref()
                .is_some_and(|authors| authors.contains(&bob.public_key()))
            {
                bob_sub = Some((session, subscription_id));
            } else {
                panic!("unexpected filter: {filters:?}");
            }
        }
        let (alice_session, alice_sub_id) = alice_sub.expect("alice REQ");
        let (bob_session, bob_sub_id) = bob_sub.expect("bob REQ");
        assert_ne!(alice_session, bob_session);

        // Replying EOSE on Alice's session completes only req_a.
        alice_session
            .reply(RelayMessage::Eose {
                subscription_id: alice_sub_id,
            })
            .await;
        until(|| req_a.progress().snapshot().eose).await;
        assert!(!req_b.progress().snapshot().eose);

        // Replying EOSE on Bob's session completes req_b.
        bob_session
            .reply(RelayMessage::Eose {
                subscription_id: bob_sub_id.clone(),
            })
            .await;
        until(|| req_b.progress().snapshot().eose).await;

        // Disconnecting Alice's session reconnects only relay_a; bob_session keeps receiving frames.
        alice_session.disconnect();
        assert!(!alice_session.is_open());
        assert!(bob_session.is_open());

        mock.next_connect().await.refuse();
        assert_eq!(mock.connects(), 3);
        assert_eq!(*relay_b.connection().snapshot(), Connection::Connected);

        let bob_note = bob.note("still open", 9).await;
        bob_session
            .reply(RelayMessage::Event {
                subscription_id: bob_sub_id,
                event: bob_note.clone(),
            })
            .await;
        until(|| seen_b.lock().unwrap().contains(&bob_note.id)).await;
        assert!(seen_a.lock().unwrap().is_empty());

        drop(req_a);
        drop(req_b);
    }

    #[tokio::test]
    async fn auth_frames_are_recorded_and_answered_in_normal_silent_and_refuse_modes() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let alice = TestAccount::new("alice");
        let auth_event = alice.note("auth-payload", 1).await;

        let mut session = transport.connect(url()).await.unwrap();
        session
            .connection
            .write(ClientMessage::Auth(auth_event.clone()))
            .await
            .unwrap();
        assert_eq!(transport.auths(), [(url(), auth_event.clone())]);
        assert!(matches!(
            session.incoming.recv().await,
            Some(Ok(RelayMessage::Ok {
                event_id,
                accepted: true,
                message: Some(msg),
            })) if event_id == auth_event.id && msg.is_empty()
        ));

        mock.refuse(true);
        session
            .connection
            .write(ClientMessage::Auth(auth_event.clone()))
            .await
            .unwrap();
        assert!(matches!(
            session.incoming.recv().await,
            Some(Ok(RelayMessage::Ok {
                event_id,
                accepted: false,
                message: Some(msg),
            })) if event_id == auth_event.id && msg == "refused"
        ));

        mock.refuse(false);
        mock.silent(true);
        session
            .connection
            .write(ClientMessage::Auth(auth_event.clone()))
            .await
            .unwrap();
        assert_eq!(mock.held(), 1);
        mock.answer_held().await;
        assert!(matches!(
            session.incoming.recv().await,
            Some(Ok(RelayMessage::Ok {
                event_id,
                accepted: true,
                message: Some(msg),
            })) if event_id == auth_event.id && msg.is_empty()
        ));
    }

    #[tokio::test]
    async fn liveness_checks_count_per_session_and_per_relay_and_stop_after_close() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let session = transport.connect(url()).await.unwrap();
        let mock_session = mock.sessions().pop().unwrap();

        assert_eq!(mock.liveness_checks(), 0);
        assert_eq!(mock_session.liveness_checks(), 0);

        session.connection.check_liveness();
        session.connection.check_liveness();
        assert_eq!(mock.liveness_checks(), 2);
        assert_eq!(mock_session.liveness_checks(), 2);

        session.connection.close();
        session.connection.check_liveness();
        assert_eq!(mock.liveness_checks(), 2);
        assert_eq!(mock_session.liveness_checks(), 2);
    }
}
