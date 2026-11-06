//! An in-memory [`Transport`] a test controls, in place of `fava-transport-websocket`.
//!
//! Each relay URL is a [`MockRelay`] that stores events and answers a `REQ` the way a relay does:
//! the newest matching stored events up to each filter's `limit`, newest first, then `EOSE`. The
//! test decides what each relay holds ([`MockRelay::store`]) and when new events arrive on the open
//! `REQ`s ([`MockRelay::push`]), can hold answers back and release them
//! ([`MockTransport::silent`], [`MockRelay::answer_held`]), refuse `REQ`s and `EVENT`s, take a relay
//! offline or end its connection, serve a NIP-11 document, and reads every `REQ`, `CLOSE` and
//! `EVENT` written, in order and with the time ([`MockTransport::sent`]). A relay accepts an
//! `EVENT` as relays do: it stores it, sends it on the open `REQ`s it matches and answers `OK`.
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
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use fava_primitives::{Event, FilterSnapshot, RelayUrl, matches_filter};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, TrafficCallback, Traffic, Transport,
    TransportConnection, TransportError, TransportSession, encode,
};
use tokio::sync::mpsc;

/// A message written to a relay, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Req {
        relay: RelayUrl,
        at: Instant,
        id: String,
        filters: Vec<FilterSnapshot>,
    },
    Close {
        relay: RelayUrl,
        at: Instant,
        id: String,
    },
    Event {
        relay: RelayUrl,
        at: Instant,
        event: Event,
    },
}

impl Sent {
    /// The relay it was written to.
    pub fn relay(&self) -> &RelayUrl {
        match self {
            Sent::Req { relay, .. } | Sent::Close { relay, .. } | Sent::Event { relay, .. } => {
                relay
            }
        }
    }

    /// When it was written.
    pub fn at(&self) -> Instant {
        match self {
            Sent::Req { at, .. } | Sent::Close { at, .. } | Sent::Event { at, .. } => *at,
        }
    }

    /// The message as `fava-relay` writes it on the wire.
    pub fn message(&self) -> ClientMessage {
        match self {
            Sent::Req { id, filters, .. } => ClientMessage::Req {
                subscription_id: id.clone(),
                filters: filters.clone(),
            },
            Sent::Close { id, .. } => ClientMessage::Close {
                subscription_id: id.clone(),
            },
            Sent::Event { event, .. } => ClientMessage::Event(event.clone()),
        }
    }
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
        let relay = self
            .0
            .relays
            .lock()
            .unwrap()
            .entry(url.clone())
            .or_default()
            .clone();
        relay.0.url.get_or_init(|| url.clone());
        relay
    }

    /// Every `REQ` and `CLOSE` written to any relay, in the order written.
    pub fn sent(&self) -> Vec<Sent> {
        self.0.sent.lock().unwrap().clone()
    }

    /// The `REQ`s written to any relay, in order: relay, subscription id, filters.
    pub fn reqs(&self) -> Vec<(RelayUrl, String, Vec<FilterSnapshot>)> {
        self.sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Req {
                    relay, id, filters, ..
                } => Some((relay, id, filters)),
                Sent::Close { .. } | Sent::Event { .. } => None,
            })
            .collect()
    }

    /// Waits until at least `count` `REQ`s were written, in all; panics after 5 seconds.
    pub async fn until_reqs(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.reqs().len() < count {
            assert!(
                Instant::now() < deadline,
                "{count} REQs never went out; {:?}",
                self.reqs()
            );
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    /// Whether a `CLOSE` for subscription `id` was written.
    pub fn closed(&self, id: &str) -> bool {
        self.sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { id: closed, .. } if closed == id))
    }

    /// While on, relays keep each `REQ` open and each `EVENT` and answer nothing;
    /// [`MockRelay::answer_held`] answers what they kept.
    pub fn silent(&self, on: bool) {
        self.0.silent.store(on, Ordering::Release);
    }

    /// While on, relays answer every `REQ` with `CLOSED` and every `EVENT` with `OK false`.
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
}

impl Transport for MockTransport {
    fn connect(&self, url: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        if self.0.offline.lock().unwrap().contains(&url) {
            return Box::pin(async { Err(TransportError::new("connection refused")) });
        }
        let (incoming, received) = mpsc::channel(1000);
        let relay = self.relay(&url);
        *relay.0.incoming.lock().unwrap() = Some(incoming);
        *relay.0.traffic.lock().unwrap() = None;
        relay.0.connects.fetch_add(1, Ordering::AcqRel);
        let writer = Arc::new(Writer {
            transport: self.clone(),
            url,
        });
        Box::pin(async move {
            Ok(TransportSession {
                connection: writer,
                incoming: received,
            })
        })
    }

    fn document(
        &self,
        url: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        let document = self.relay(&url).0.document.lock().unwrap().clone();
        Box::pin(async move { Ok(document) })
    }
}

/// One relay. Clones share it.
#[derive(Clone, Default)]
pub struct MockRelay(Arc<RelayState>);

#[derive(Default)]
struct RelayState {
    url: OnceLock<RelayUrl>,
    stored: Mutex<Vec<Event>>,
    open: Mutex<BTreeMap<String, Vec<FilterSnapshot>>>,
    incoming: Mutex<Option<mpsc::Sender<Result<RelayMessage, TransportError>>>>,
    /// The `REQ`s and `EVENT`s received while silent and not answered yet.
    held: Mutex<Vec<Held>>,
    cap: AtomicUsize,
    strays: Mutex<Vec<Event>>,
    document: Mutex<Option<serde_json::Value>>,
    connects: AtomicUsize,
    traffic: Mutex<Option<TrafficCallback>>,
}

enum Held {
    Req(String, Vec<FilterSnapshot>),
    Event(Event),
}

impl MockRelay {
    /// History: stored, answered to later `REQ`s, never pushed to open ones.
    pub fn store(&self, events: impl IntoIterator<Item = Event>) {
        self.0.stored.lock().unwrap().extend(events);
    }

    /// The NIP-11 document the relay serves; none by default.
    pub fn serve_document(&self, document: serde_json::Value) {
        *self.0.document.lock().unwrap() = Some(document);
    }

    /// How many times the transport connected to the relay.
    pub fn connects(&self) -> usize {
        self.0.connects.load(Ordering::Acquire)
    }

    /// Ends the current connection: the relay forgets its open `REQ`s and the client sees the
    /// session close, so it reconnects while it has demand.
    pub fn disconnect(&self) {
        self.0.incoming.lock().unwrap().take();
        self.0.open.lock().unwrap().clear();
        self.0.held.lock().unwrap().clear();
    }

    /// Whether the current connection has a traffic callback installed (`on_traffic`). It sees
    /// every message written on the connection, and the text of [`MockRelay::receive_raw`].
    pub fn traffic_installed(&self) -> bool {
        self.0.traffic.lock().unwrap().is_some()
    }

    /// Plays `raw` as text the relay sent, to the traffic callback only; the client's session sees
    /// no message.
    pub fn receive_raw(&self, raw: &str) {
        let callback = self.0.traffic.lock().unwrap().clone();
        if let Some(callback) = callback {
            callback(self.0.url.get().expect("created by relay()"), Traffic::Received(raw));
        }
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
        let incoming = self.incoming();
        for subscription_id in matching {
            incoming
                .send(Ok(RelayMessage::Event {
                    subscription_id,
                    event: event.clone(),
                }))
                .await
                .unwrap();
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
                    self.answer(subscription_id, &filters).await;
                }
                Held::Event(event) => self.accept(event, false).await,
            }
        }
    }

    /// A published `EVENT`: stored once, sent on the open `REQ`s it matches, then `OK`; or
    /// `OK false` when `refuse`.
    async fn accept(&self, event: Event, refuse: bool) {
        let incoming = self.incoming();
        let message = if refuse {
            RelayMessage::Ok {
                event_id: event.id,
                accepted: false,
                message: Some("blocked: rate-limited".to_owned()),
            }
        } else {
            let stored = self
                .0
                .stored
                .lock()
                .unwrap()
                .iter()
                .any(|stored| stored.id == event.id);
            let message = RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: stored.then(|| "duplicate: already have this event".to_owned()),
            };
            if !stored {
                self.push(event).await;
            }
            message
        };
        incoming.send(Ok(message)).await.unwrap();
    }

    fn incoming(&self) -> mpsc::Sender<Result<RelayMessage, TransportError>> {
        self.0.incoming.lock().unwrap().clone().expect("connected")
    }

    /// The newest matching events up to each filter's limit (and the cap), newest first, the
    /// strays, then `EOSE`.
    async fn answer(&self, subscription_id: String, filters: &[FilterSnapshot]) {
        let incoming = self.incoming();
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
            incoming
                .send(Ok(RelayMessage::Event {
                    subscription_id: subscription_id.clone(),
                    event,
                }))
                .await
                .unwrap();
        }
        incoming
            .send(Ok(RelayMessage::Eose { subscription_id }))
            .await
            .unwrap();
    }
}

struct Writer {
    transport: MockTransport,
    url: RelayUrl,
}

impl TransportConnection for Writer {
    fn close(&self) {}

    fn on_traffic(
        &self,
        callback: Option<TrafficCallback>,
    ) -> BoxFuture<Result<(), TransportError>> {
        *self.transport.relay(&self.url).0.traffic.lock().unwrap() = callback;
        Box::pin(async { Ok(()) })
    }

    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let relay = self.transport.relay(&self.url);
        let world = Arc::clone(&self.transport.0);
        let url = self.url.clone();
        let traffic = relay.0.traffic.lock().unwrap().clone();
        if let Some(callback) = &traffic {
            callback(&url, Traffic::Sending(&encode(&message).unwrap()));
            callback(&url, Traffic::Sent);
        }
        Box::pin(async move {
            match message {
                ClientMessage::Req {
                    subscription_id,
                    filters,
                } => {
                    world.sent.lock().unwrap().push(Sent::Req {
                        relay: url,
                        at: Instant::now(),
                        id: subscription_id.clone(),
                        filters: filters.clone(),
                    });
                    relay
                        .0
                        .open
                        .lock()
                        .unwrap()
                        .insert(subscription_id.clone(), filters.clone());
                    if world.silent.load(Ordering::Acquire) {
                        relay
                            .0
                            .held
                            .lock()
                            .unwrap()
                            .push(Held::Req(subscription_id, filters));
                        return Ok(());
                    }
                    if world.refuse.load(Ordering::Acquire) {
                        relay
                            .incoming()
                            .send(Ok(RelayMessage::Closed {
                                subscription_id,
                                message: "rate-limited: slow down".to_owned(),
                            }))
                            .await
                            .unwrap();
                        return Ok(());
                    }
                    relay.answer(subscription_id, &filters).await;
                }
                ClientMessage::Close { subscription_id } => {
                    relay.0.open.lock().unwrap().remove(&subscription_id);
                    world.sent.lock().unwrap().push(Sent::Close {
                        relay: url,
                        at: Instant::now(),
                        id: subscription_id,
                    });
                }
                ClientMessage::Event(event) => {
                    world.sent.lock().unwrap().push(Sent::Event {
                        relay: url,
                        at: Instant::now(),
                        event: event.clone(),
                    });
                    if world.silent.load(Ordering::Acquire) {
                        relay.0.held.lock().unwrap().push(Held::Event(event));
                    } else {
                        relay
                            .accept(event, world.refuse.load(Ordering::Acquire))
                            .await;
                    }
                }
            }
            Ok(())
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

    fn relay_over(transport: &MockTransport, url: &RelayUrl) -> Relay {
        Relay::new(
            url.clone(),
            Arc::new(transport.clone()),
            EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
    }

    #[tokio::test]
    async fn a_published_event_is_recorded_and_acknowledged() {
        let transport = MockTransport::new();
        let url = RelayUrl::parse("wss://a.example").unwrap();
        let relay = relay_over(&transport, &url);
        let event = TestAccount::new("alice").note("hello", 1).await;

        assert!(matches!(
            relay.send(event.clone()).await,
            Some(SendOutcome::Accepted { .. })
        ));
        assert!(matches!(
            transport.sent().as_slice(),
            [Sent::Event { event: sent, .. }] if *sent == event
        ));
        assert_eq!(transport.relay(&url).connects(), 1);

        // Once stored, a REQ is answered with it.
        let _req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        transport.until_reqs(1).await;
    }

    #[tokio::test]
    async fn a_relay_serves_its_document_and_reconnects_after_a_disconnect() {
        let transport = MockTransport::new();
        let url = RelayUrl::parse("wss://a.example").unwrap();
        transport
            .relay(&url)
            .serve_document(serde_json::json!({"name": "mock"}));
        let relay = relay_over(&transport, &url);
        let mut document = relay.nip11();
        while document.snapshot().is_none() {
            document.changed().await.unwrap();
        }
        assert!(matches!(document.snapshot().as_ref(), Some(Ok(_))));

        let _req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        transport.until_reqs(1).await;
        transport.relay(&url).disconnect();
        transport.until_reqs(2).await;
        assert_eq!(transport.relay(&url).connects(), 2);
    }
}
