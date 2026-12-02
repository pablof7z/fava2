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
                Sent::Close { .. } | Sent::Event { .. } => None,
            })
            .collect()
    }

    /// The `EVENT`s written to any relay, in order: relay, event.
    pub fn events(&self) -> Vec<(RelayUrl, Event)> {
        self.sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Event { relay, event } => Some((relay, event)),
                Sent::Req { .. } | Sent::Close { .. } => None,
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

    /// A new connection to `url`: the relay forgets what the last one had open.
    fn open_session(&self, url: &RelayUrl) -> TransportSession {
        let (incoming, received) = mpsc::channel(1000);
        let (answers, answering) = mpsc::unbounded_channel();
        let session = Arc::new(Session {
            url: url.clone(),
            incoming: Mutex::new(Some(incoming)),
            answers,
            traffic: Mutex::new(None),
            order: Mutex::new(()),
            closed: AtomicBool::new(false),
            ended: tokio::sync::Notify::new(),
        });
        let relay = self.relay(url);
        tokio::spawn(answer_in_order(Arc::downgrade(&relay.0), answering));
        relay.0.open.lock().unwrap().clear();
        relay.0.held.lock().unwrap().clear();
        *relay.0.session.lock().unwrap() = Some(Arc::clone(&session));
        TransportSession {
            connection: Arc::new(Writer {
                transport: self.clone(),
                session,
            }),
            incoming: received,
        }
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
        let session = self.open_session(&url);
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
    open: Mutex<BTreeMap<String, Vec<FilterSnapshot>>>,
    session: Mutex<Option<Arc<Session>>>,
    /// The `REQ`s and `EVENT`s received while silent and not answered yet.
    held: Mutex<Vec<Held>>,
    cap: AtomicUsize,
    strays: Mutex<Vec<Event>>,
    silent: Mutex<Option<bool>>,
    refuse: Mutex<Option<bool>>,
    connects: AtomicUsize,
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
            open: Mutex::default(),
            session: Mutex::default(),
            held: Mutex::default(),
            cap: AtomicUsize::default(),
            strays: Mutex::default(),
            silent: Mutex::default(),
            refuse: Mutex::default(),
            connects: AtomicUsize::default(),
            document: Mutex::default(),
            stepped: AtomicBool::default(),
            connects_waiting: Queue::default(),
            writes_waiting: Queue::default(),
            documents_waiting: Queue::default(),
        }
    }
}

/// What a connection reads from and tells the test about.
struct Session {
    url: RelayUrl,
    /// `None` once the connection ended.
    incoming: Mutex<Option<mpsc::Sender<Result<RelayMessage, TransportError>>>>,
    /// What the relay answers on its own, in the order written. A write does not wait for its
    /// answer to be read, so an answer of any size cannot block the client that reads it.
    answers: mpsc::UnboundedSender<Held>,
    traffic: Mutex<Option<TrafficCallback>>,
    /// Serializes the traffic callback.
    order: Mutex<()>,
    closed: AtomicBool,
    /// Wakes writes in flight when the connection ends.
    ended: tokio::sync::Notify,
}

impl Session {
    fn observe(&self, traffic: impl FnOnce() -> Traffic<'static>) {
        let callback = self.traffic.lock().unwrap().clone();
        if let Some(callback) = callback {
            let _order = self.order.lock().unwrap();
            callback(&self.url, traffic());
        }
    }

    fn observe_text(&self, text: impl FnOnce() -> String, traffic: for<'a> fn(&'a str) -> Traffic<'a>) {
        let callback = self.traffic.lock().unwrap().clone();
        if let Some(callback) = callback {
            let text = text();
            let _order = self.order.lock().unwrap();
            callback(&self.url, traffic(&text));
        }
    }

    async fn deliver(&self, message: RelayMessage) {
        self.observe_text(|| relay_text(&message), |text| Traffic::Received(text));
        let incoming = self.incoming.lock().unwrap().clone();
        if let Some(incoming) = incoming {
            let _ = incoming.send(Ok(message)).await;
        }
    }
}

enum Held {
    Req(String, Vec<FilterSnapshot>),
    Event(Event),
}

/// Answers each message of one connection in turn. Ends when the connection is dropped.
async fn answer_in_order(relay: Weak<RelayState>, mut answers: mpsc::UnboundedReceiver<Held>) {
    while let Some(held) = answers.recv().await {
        let Some(relay) = relay.upgrade().map(MockRelay) else {
            return;
        };
        match held {
            Held::Req(subscription_id, filters) => {
                relay.answer_req(subscription_id, &filters).await;
            }
            Held::Event(event) => relay.answer_event(&event).await,
        }
    }
}

impl MockRelay {
    /// History: stored, answered to later `REQ`s, never pushed to open ones.
    pub fn store(&self, events: impl IntoIterator<Item = Event>) {
        self.0.stored.lock().unwrap().extend(events);
    }

    /// A new event: stored, and sent on every open `REQ` it matches.
    pub async fn push(&self, event: Event) {
        self.0.stored.lock().unwrap().push(event.clone());
        let matching: Vec<String> = self
            .0
            .open
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, filters)| filters.iter().any(|filter| matches_filter(&event, filter)))
            .map(|(id, _)| id.clone())
            .collect();
        for subscription_id in matching {
            self.reply(RelayMessage::Event {
                subscription_id,
                event: event.clone(),
            })
            .await;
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

    /// How many `REQ`s and `EVENT`s the relay received while silent and has not answered.
    pub fn held(&self) -> usize {
        self.0.held.lock().unwrap().len()
    }

    /// Answers the `REQ`s and `EVENT`s held while silent.
    pub async fn answer_held(&self) {
        let held = std::mem::take(&mut *self.0.held.lock().unwrap());
        for held in held {
            match held {
                Held::Req(subscription_id, filters) => {
                    self.answer_req(subscription_id, &filters).await;
                }
                Held::Event(event) => self.answer_event(&event).await,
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

    /// Ends the current connection: the relay forgets what it had open and the client sees the
    /// session end, so it reconnects while it has demand.
    pub fn disconnect(&self) {
        let session = self.0.session.lock().unwrap().clone();
        if let Some(session) = session {
            session.closed.store(true, Ordering::Release);
            session.ended.notify_waiters();
            session.incoming.lock().unwrap().take();
        }
        self.0.open.lock().unwrap().clear();
        self.0.held.lock().unwrap().clear();
    }

    /// Sends `message` to the client on the current connection, as the relay would.
    pub async fn reply(&self, message: RelayMessage) {
        let session = self
            .0
            .session
            .lock()
            .unwrap()
            .clone()
            .expect("connected");
        session.deliver(message).await;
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
    async fn answer_req(&self, subscription_id: String, filters: &[FilterSnapshot]) {
        if self.refuse_now() {
            self.reply(RelayMessage::Closed {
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
            self.reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event,
            })
            .await;
        }
        self.reply(RelayMessage::Eose { subscription_id }).await;
    }

    /// `OK false` when refusing, otherwise `OK true`.
    async fn answer_event(&self, event: &Event) {
        let refused = self.refuse_now();
        self.reply(RelayMessage::Ok {
            event_id: event.id,
            accepted: !refused,
            message: Some(if refused { "blocked: refused" } else { "" }.to_owned()),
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
    /// Opens the connection.
    pub fn accept(self) {
        let session = self.transport.open_session(&self.url);
        let _ = self.grant.send(Ok(session));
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
}

impl Write {
    /// The message written.
    pub fn message(&self) -> &ClientMessage {
        &self.message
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
                relay
                    .0
                    .open
                    .lock()
                    .unwrap()
                    .insert(subscription_id.clone(), filters.clone());
                Held::Req(subscription_id.clone(), filters.clone())
            }
            ClientMessage::Close { subscription_id } => {
                relay.0.open.lock().unwrap().remove(subscription_id);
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
        };
        if stepped {
            return self.hand_over(&relay, message).await;
        }
        self.session.observe(|| Traffic::Sent);
        if relay.silent_now() {
            relay.0.held.lock().unwrap().push(answer);
            return Ok(());
        }
        let _ = self.session.answers.send(answer);
        Ok(())
    }

    /// Gives `message` to the test; the write ends when the test finishes it.
    async fn hand_over(
        &self,
        relay: &MockRelay,
        message: ClientMessage,
    ) -> Result<(), TransportError> {
        let (done, finished) = oneshot::channel();
        relay.0.writes_waiting.push(Write { message, done });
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
        self.session.closed.store(true, Ordering::Release);
        self.session.ended.notify_waiters();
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
    use fava_primitives::KIND_TEXT_NOTE;
    use fava_relay::{Relay, ReqOptions, SendOutcome};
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
            relay.send(event.clone()).await,
            Some(SendOutcome::Accepted { .. })
        ));
        assert_eq!(transport.events(), [(url(), event.clone())]);

        transport.relay(&url()).refuse(true);
        assert!(matches!(
            relay.send(event.clone()).await,
            Some(SendOutcome::Refused { .. })
        ));

        // The relay's own setting wins over the transport's.
        transport.refuse(true);
        transport.relay(&url()).refuse(false);
        assert!(matches!(
            relay.send(event).await,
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
        let send = relay.send(TestAccount::new("alice").note("held", 1).await);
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
            document.snapshot().as_ref().as_ref().unwrap().as_ref().unwrap().fields,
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
}
