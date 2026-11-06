//! An in-memory [`Transport`] a test controls, in place of `fava-transport-websocket`.
//!
//! Each relay URL is a [`MockRelay`] that stores events and answers a `REQ` the way a relay does:
//! the newest matching stored events up to each filter's `limit`, newest first, then `EOSE`. The
//! test decides what each relay holds ([`MockRelay::store`]) and when new events arrive on the open
//! `REQ`s ([`MockRelay::push`]), can hold answers back and release them
//! ([`MockTransport::silent`], [`MockRelay::answer_held`]), refuse `REQ`s, take a relay offline,
//! and reads every `REQ` and `CLOSE` written, in order ([`MockTransport::sent`]).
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
use std::sync::{Arc, Mutex};

use fava_primitives::{Event, FilterSnapshot, RelayUrl, matches_filter};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Transport, TransportConnection, TransportError,
    TransportSession,
};
use tokio::sync::mpsc;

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
            .or_default()
            .clone()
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
                Sent::Req { relay, id, filters } => Some((relay, id, filters)),
                Sent::Close { .. } => None,
            })
            .collect()
    }

    /// Whether a `CLOSE` for subscription `id` was written.
    pub fn closed(&self, id: &str) -> bool {
        self.sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { id: closed, .. } if closed == id))
    }

    /// While on, relays keep each `REQ` open and answer nothing; [`MockRelay::answer_held`]
    /// answers what they kept.
    pub fn silent(&self, on: bool) {
        self.0.silent.store(on, Ordering::Release);
    }

    /// While on, relays answer every `REQ` with `CLOSED`.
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
        *self.relay(&url).0.incoming.lock().unwrap() = Some(incoming);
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
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Ok(None) })
    }
}

/// One relay. Clones share it.
#[derive(Clone, Default)]
pub struct MockRelay(Arc<RelayState>);

#[derive(Default)]
struct RelayState {
    stored: Mutex<Vec<Event>>,
    open: Mutex<BTreeMap<String, Vec<FilterSnapshot>>>,
    incoming: Mutex<Option<mpsc::Sender<Result<RelayMessage, TransportError>>>>,
    /// The `REQ`s received while silent and not answered yet.
    held: Mutex<Vec<(String, Vec<FilterSnapshot>)>>,
    cap: AtomicUsize,
    strays: Mutex<Vec<Event>>,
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

    /// How many `REQ`s the relay received while silent and has not answered.
    pub fn held(&self) -> usize {
        self.0.held.lock().unwrap().len()
    }

    /// Answers the `REQ`s held while silent.
    pub async fn answer_held(&self) {
        let held = std::mem::take(&mut *self.0.held.lock().unwrap());
        for (subscription_id, filters) in held {
            self.answer(subscription_id, &filters).await;
        }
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

    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let relay = self.transport.relay(&self.url);
        let world = Arc::clone(&self.transport.0);
        let url = self.url.clone();
        Box::pin(async move {
            match message {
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
                    if world.silent.load(Ordering::Acquire) {
                        relay
                            .0
                            .held
                            .lock()
                            .unwrap()
                            .push((subscription_id, filters));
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
                        id: subscription_id,
                    });
                }
                ClientMessage::Event(_) => {}
            }
            Ok(())
        })
    }
}
