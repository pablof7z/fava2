use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};

use fava_event_model::{EventContinuation, EventInput, EventWithRelays};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, PublicKey, RelayUrl};
use serde_json::Value as JsonValue;
use tokio::sync::{Notify, oneshot};

use crate::{ClientMessage, RelayMessage, Transport, TransportError, TransportSession};

/// The relay's own answer to one published event, carried in its `OK`
/// message.
///
/// See [`Relay::new`]'s example, which awaits a [`SendHandle`] to this value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    /// The relay stored the event.
    Accepted {
        /// The relay's human-readable reason, or an empty string if it
        /// didn't send one.
        message: String,
    },
    /// The relay rejected the event.
    Refused {
        /// The relay's human-readable reason, or an empty string if it
        /// didn't send one.
        message: String,
    },
}

/// A relay's NIP-11 document, retaining its original JSON fields.
///
/// See [`Relay::nip11`]'s example, which reads one from a local HTTP
/// fixture.
#[derive(Clone, Debug, PartialEq)]
pub struct RelayDocument {
    /// The document exactly as the relay served it.
    pub fields: JsonValue,
    /// The relay's own `self` field, parsed as a `PublicKey` when present
    /// and valid.
    pub self_key: Option<PublicKey>,
}

type DocumentState = Option<Result<RelayDocument, String>>;

/// Count of connection attempts made while a [`SendHandle`] is retained.
///
/// A connect that fails, or a connection that never gets to write the
/// event, still counts. A second `SendHandle` for the same event, made after the
/// first one already wrote it, starts its own count at zero. See
/// [`Relay::new`]'s example, which reads `attempts` right after the event
/// is first written, and [`SendHandle::release`]'s example, which reads it again
/// across a reconnect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendProgress {
    /// How many connection attempts have been made, including ones that
    /// failed to connect or never got to write the event.
    pub attempts: u32,
}

/// A relay REQ's current wire progress. EOSE is progress only: holding a REQ
/// continues to ask for later matching events.
///
/// See [`Relay::request`]'s example, which reads one through [`Req::progress`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReqProgress {
    /// Whether this subscription is currently on the relay connection.
    pub state: ReqState,
    /// Whether the relay's `EOSE` has arrived for this subscription. This
    /// resets to `false` on every reconnect; holding the `Req` after `EOSE`
    /// keeps asking for later matching events.
    pub eose: bool,
}

/// How a [`Req`] shares the wire and what it hears of the relay's conversation on its
/// subscription, one callback per kind of frame. Every callback runs on the event worker, so they arrive in one order with its
/// own work: `on_event_seen` as the continuation of the event it hears (`EventInput::record`),
/// after the worker handled that event, `on_eose` and `on_closed` through `EventInput::settled`,
/// after every event the relay sent before the frame was handled and, for `on_eose`,
/// after [`Req::progress`] reads `eose`. No callback runs under a lock of this crate.
///
/// The hooks belong to the demand: they follow it through [`Req::set_filters`] and end with the
/// [`Req`]. A `Req` that shares a wire subscription hears the frames that arrive after it joined.
/// See [`Relay::request`].
#[derive(Clone)]
pub struct ReqOptions {
    /// `true` (the default) lets this `Req` share a wire subscription with equal filters. `false`
    /// gives it a `REQ` of its own: it joins no subscription and no other `Req` joins its.
    /// Holds through [`Req::set_filters`].
    pub groupable: bool,
    /// An `EVENT` frame arrived on this subscription and `fava-events` handled its event: the
    /// verified event, new or already held (the held copy), repeats included. Never runs for an
    /// event that is invalid, deleted or expired.
    pub on_event_seen: Option<EventSeenHook>,
    /// The relay's `EOSE` arrived on the current connection, or this `Req` joined a subscription
    /// that already had it. Can run again after a reconnect.
    pub on_eose: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The relay closed the subscription with this `CLOSED` message on the current connection.
    /// Can run again after a reconnect, which rewrites the `REQ`.
    pub on_closed: Option<ClosedHook>,
}

/// Hears a verified event that arrived on a subscription.
pub type EventSeenHook = Arc<dyn Fn(&Arc<Event>) + Send + Sync>;

/// Hears the `CLOSED` message of a subscription.
pub type ClosedHook = Arc<dyn Fn(&str) + Send + Sync>;

impl Default for ReqOptions {
    fn default() -> Self {
        Self {
            groupable: true,
            on_event_seen: None,
            on_eose: None,
            on_closed: None,
        }
    }
}

/// Where a [`Relay`] is in its connection life: [`Relay::connection`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    /// No session and no attempt in flight: nothing wants the relay, or it has not been needed yet.
    #[default]
    Disconnected,
    /// A connection attempt is in flight.
    Connecting,
    /// A transport session is open.
    Connected,
    /// The last attempt failed; the relay waits to try again. A session that ends with demand left
    /// goes to `Connecting`, not here.
    Retrying,
}

/// Whether a retained REQ is currently on the relay connection.
///
/// `Closed` is per-connection, not terminal: a reconnect resets every
/// still-retained subscription back to `Pending` and rewrites its `REQ`,
/// `Closed` included. See [`Relay::request`]'s example, which observes
/// `Pending` and `Active`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ReqState {
    /// Not yet written on the current connection.
    #[default]
    Pending,
    /// Written on the current connection.
    Active,
    /// The relay closed this subscription with a `CLOSED` message, carried
    /// here.
    Closed(String),
}

/// One REQ on the wire, which every [`Req`] with equal filters shares. Read
/// through [`Relay::subscriptions`].
#[derive(Clone, Debug, PartialEq)]
pub struct RelaySubscription {
    /// The subscription id written in the `REQ` message.
    pub id: String,
    /// The filters this REQ asks for.
    pub filters: Vec<FilterSnapshot>,
    /// How many retained [`Req`]s share this REQ. It is 0 while the `CLOSE`
    /// is not yet written.
    pub holders: usize,
    /// This REQ's wire progress, as every holder's [`Req::progress`] reads it.
    pub progress: ReqProgress,
}

/// One retained relay demand for a REQ subscription, from [`Relay::request`].
/// Dropping it sends CLOSE when the relay is connected and this was the
/// subscription's last holder.
pub struct Req {
    demand: u64,
    inner: Arc<Inner>,
    progress: Value<ReqProgress>,
    hooks: Arc<ReqOptions>,
}

impl Req {
    /// This REQ's current wire progress. See [`Relay::request`]'s example,
    /// which reads this across EOSE and a refilter.
    pub fn progress(&self) -> Live<ReqProgress> {
        self.progress.live()
    }

    /// Moves this demand to a (possibly new, possibly another existing)
    /// subscription with `filters`, regardless of the current state. The
    /// only no-op is calling this with filters that already equal what this
    /// `Req` currently has. See [`Relay::request`]'s example, which
    /// refilters one shared subscription without closing a sibling `Req`.
    pub fn set_filters(&self, filters: Vec<FilterSnapshot>) {
        move_demand(
            &self.inner,
            self.demand,
            self.progress.clone(),
            Arc::clone(&self.hooks),
            filters,
        );
        self.inner.wake.notify.notify_one();
    }
}

impl Drop for Req {
    fn drop(&mut self) {
        detach_demand(&self.inner, self.demand);
        self.inner.wake.notify.notify_one();
    }
}

/// A retained request to publish one event, from [`Relay::send`]. Implements
/// `Future<Output = Option<SendOutcome>>`, resolving only on the relay's own `OK`
/// for this event id. While retained it is written again on every new
/// connection, indefinitely, until that `OK` arrives. Dropping it, or
/// calling [`release`](SendHandle::release), stops the retries once this was the
/// event's last unreleased `SendHandle`; a sibling `SendHandle` for the same event id
/// (from another `Relay::send` call) keeps it retried until that one, too,
/// drops or releases.
///
/// See [`Relay::new`]'s example, which sends an event through a real sink
/// and awaits this value.
pub struct SendHandle {
    answer: Option<oneshot::Receiver<SendOutcome>>,
    progress: Value<SendProgress>,
    event_id: EventId,
    demand: u64,
    inner: Arc<Inner>,
}

impl SendHandle {
    /// Actual connection attempts made while this `SendHandle` is retained. See
    /// [`Relay::new`]'s example, which reads this right after the event is
    /// first written.
    pub fn progress(&self) -> Live<SendProgress> {
        self.progress.live()
    }

    /// Stops reconnecting and rewriting this event through this handle,
    /// while retaining an answer that may already arrive on the current
    /// connection. A sibling `SendHandle` for the same event id keeps it retried
    /// until that one also drops or releases.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// use std::sync::Arc;
    /// use fava_relay::{BoxFuture, Relay, SendOutcome, Transport, TransportError, TransportSession, TransportWriter};
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::{FilterSnapshot, Kind, RelayUrl};
    /// use tokio::sync::{mpsc, oneshot};
    ///
    /// # #[derive(Clone)]
    /// struct TestTransport {
    ///     connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    /// }
    /// struct RecordingWriter(mpsc::UnboundedSender<fava_relay::ClientMessage>);
    /// impl TransportWriter for RecordingWriter {
    ///     fn write(&self, message: fava_relay::ClientMessage) -> BoxFuture<Result<(), TransportError>> {
    ///         let sent = self.0.send(message);
    ///         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
    ///     }
    /// }
    /// impl Transport for TestTransport {
    ///     fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
    ///         let connects = self.connects.clone();
    ///         Box::pin(async move {
    ///             let (session, received) = oneshot::channel();
    ///             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
    ///             received.await.map_err(|_| TransportError::new("connection refused"))
    ///         })
    ///     }
    ///     fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
    ///         Box::pin(async { Ok(None) })
    ///     }
    /// }
    ///
    /// let event = TestAccount::new("alice").note("progress across a reconnect", 1).await;
    /// let (connects, mut connection_requests) = mpsc::unbounded_channel();
    /// let relay = Relay::new(
    ///     "wss://relay.example".parse::<RelayUrl>().unwrap(),
    ///     Arc::new(TestTransport { connects }),
    ///     fava_event_model::EventInput {
    ///         record: Arc::new(|_, _| {}),
    ///         settled: Arc::new(|task| task()),
    ///     },
    /// );
    ///
    /// // This `Req` is the *other* demand that keeps the connection open
    /// // long enough, after release below, for the in-flight answer to arrive.
    /// let _kept_open = relay.request(vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)], Default::default());
    ///
    /// let send = relay.send(event.clone());
    ///
    /// let first = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(first.send(TransportSession { writer: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
    /// assert!(matches!(written.recv().await, Some(fava_relay::ClientMessage::Event(written)) if written.id == event.id));
    /// assert_eq!(send.progress().snapshot().attempts, 1);
    ///
    /// // Ending this connection leaves the `Req`'s demand in place, so the
    /// // relay reconnects and rewrites the still unanswered event.
    /// drop(incoming_tx);
    /// let second = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(second.send(TransportSession { writer: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
    /// assert!(matches!(written.recv().await, Some(fava_relay::ClientMessage::Event(written)) if written.id == event.id));
    /// assert_eq!(send.progress().snapshot().attempts, 2);
    ///
    /// // Releasing stops further rewrites of this handle's demand, but
    /// // `_kept_open` keeps this connection alive, so the in-flight answer
    /// // still arrives.
    /// let reply = send.release();
    /// incoming_tx.send(Ok(fava_relay::RelayMessage::Ok {
    ///     event_id: event.id,
    ///     accepted: true,
    ///     message: Some("stored".into()),
    /// })).await.unwrap();
    /// assert_eq!(reply.await, Some(SendOutcome::Accepted { message: "stored".into() }));
    /// # }
    /// ```
    pub fn release(mut self) -> SendReply {
        release_send(&self.inner, self.event_id, self.demand);
        SendReply {
            answer: self
                .answer
                .take()
                .expect("released send has no answer receiver"),
        }
    }
}

/// A released [`SendHandle`]'s still-pending answer: `Future<Output = Option<SendOutcome>>`.
/// Unlike `SendHandle`, it keeps none of the relay's shared state alive on its
/// own. It resolves to `None` if the connection the event was last written
/// on ends before an `OK` arrives, and also if [`SendHandle::release`] was called
/// before the event was ever written on any connection. See
/// [`SendHandle::release`]'s example, which awaits one after the event was
/// already written once.
pub struct SendReply {
    answer: oneshot::Receiver<SendOutcome>,
}

impl Future for SendReply {
    type Output = Option<SendOutcome>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer).poll(cx).map(Result::ok)
    }
}

impl Future for SendHandle {
    type Output = Option<SendOutcome>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(
            self.answer
                .as_mut()
                .expect("released send cannot be awaited"),
        )
        .poll(cx)
        .map(Result::ok)
    }
}

impl Drop for SendHandle {
    fn drop(&mut self) {
        if self.answer.is_none() {
            return;
        }
        let mut pending = self
            .inner
            .pending
            .lock()
            .expect("relay pending lock poisoned");
        let Some(pending_answer) = pending.get_mut(&self.event_id) else {
            return;
        };
        pending_answer
            .answers
            .retain(|answer| answer.demand != self.demand && !answer.sender.is_closed());
        if pending_answer.answers.is_empty() && pending_answer.sent_on == 0 {
            pending.remove(&self.event_id);
        } else {
            pending_answer.cancelled = !pending_answer.answers.iter().any(|answer| answer.active);
            self.inner.wake.notify.notify_one();
        }
    }
}

fn release_send(inner: &Inner, event_id: EventId, demand: u64) {
    let mut pending = inner.pending.lock().expect("relay pending lock poisoned");
    let mut remove = false;
    if let Some(pending) = pending.get_mut(&event_id) {
        if let Some(answer) = pending
            .answers
            .iter_mut()
            .find(|answer| answer.demand == demand)
        {
            answer.active = false;
            answer.reply_on = (pending.sent_on != 0).then_some(pending.sent_on);
        }
        if pending.sent_on == 0 {
            pending.answers.retain(|answer| answer.demand != demand);
        }
        pending.cancelled = !pending.answers.iter().any(|answer| answer.active);
        remove = pending.answers.is_empty();
    }
    if remove {
        pending.remove(&event_id);
    }
    inner.wake.notify.notify_one();
}

struct Pending {
    event: Event,
    answers: Vec<PendingAnswer>,
    sent_on: u64,
    cancelled: bool,
}

struct PendingAnswer {
    demand: u64,
    sender: oneshot::Sender<SendOutcome>,
    progress: Value<SendProgress>,
    active: bool,
    reply_on: Option<u64>,
}

struct Request {
    filters: Vec<FilterSnapshot>,
    sent_on: u64,
    /// Opened for a demand that is not groupable: nothing joins it.
    exclusive: bool,
    progress: ReqProgress,
    demands: BTreeMap<u64, Demand>,
}

/// One holder of a wire subscription: where its progress is published and who it tells.
struct Demand {
    progress: Value<ReqProgress>,
    hooks: Arc<ReqOptions>,
}

/// The demand-wake signal. Held strongly by `run()` so it can wait for new
/// demand without keeping the much larger `Inner` alive: `Drop for Inner`
/// calls `notify_one`, which stores a permit if `run()` isn't currently
/// waiting, so an idle `run()` exits promptly once the last `Relay` handle
/// is dropped. `run()` is `Wake`'s only consumer, so a single stored permit
/// is always enough.
struct Wake {
    notify: Notify,
}

struct Inner {
    relay: RelayUrl,
    transport: Arc<dyn Transport>,
    input: EventInput,
    pending: Mutex<BTreeMap<EventId, Pending>>,
    requests: Mutex<BTreeMap<String, Request>>,
    next_request: AtomicU64,
    next_demand: AtomicU64,
    document: Value<DocumentState>,
    document_requested: AtomicBool,
    document_fetch_order: Mutex<u64>,
    connection: Value<Connection>,
    connect_error: Value<Option<TransportError>>,
    subscriptions: Value<Arc<[RelaySubscription]>>,
    wake: Arc<Wake>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.wake.notify.notify_one();
    }
}

/// One shared reconnecting relay runtime: a connection that opens once
/// anything creates demand (a retained [`Req`] or [`SendHandle`]) and closes once
/// nothing holds any. `Relay` is a cheap `Clone` `Arc` handle over this
/// shared state: cloning it does not add or remove demand, it is another
/// handle to the same connection, the same pending sends and the same REQs.
///
/// See [`Relay::new`]'s example, which constructs one.
#[derive(Clone)]
pub struct Relay(Arc<Inner>);

impl Relay {
    /// Creates a relay runtime for `relay`, talking over `transport`, and
    /// calling `input.record` for every event it accepts, and `input.settled` to apply `EOSE`/`CLOSED`
    /// after the events sent before them. Must be called from
    /// inside a Tokio runtime: it spawns one background task that drives
    /// the relay for as long as any strong handle to its shared state
    /// exists (a `Relay` clone, a retained `Req`, or an unreleased `SendHandle`),
    /// and ends on its own once the last one drops.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// use std::sync::Arc;
    /// use fava_relay::{BoxFuture, Relay, SendOutcome, Transport, TransportError, TransportSession, TransportWriter};
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::RelayUrl;
    /// use tokio::sync::{mpsc, oneshot};
    ///
    /// // A minimal in-process stand-in for a real network connection.
    /// #[derive(Clone)]
    /// struct TestTransport {
    ///     connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    /// }
    /// struct RecordingWriter(mpsc::UnboundedSender<fava_relay::ClientMessage>);
    /// impl TransportWriter for RecordingWriter {
    ///     fn write(&self, message: fava_relay::ClientMessage) -> BoxFuture<Result<(), TransportError>> {
    ///         let sent = self.0.send(message);
    ///         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
    ///     }
    /// }
    /// impl Transport for TestTransport {
    ///     fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
    ///         let connects = self.connects.clone();
    ///         Box::pin(async move {
    ///             let (session, received) = oneshot::channel();
    ///             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
    ///             received.await.map_err(|_| TransportError::new("connection refused"))
    ///         })
    ///     }
    ///     fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
    ///         Box::pin(async { Ok(None) })
    ///     }
    /// }
    ///
    /// let (connects, mut connection_requests) = mpsc::unbounded_channel();
    ///
    /// // A real sink: forward every accepted record instead of discarding it,
    /// // the way `fava`'s own assembly does.
    /// let (sunk, mut arrived) = mpsc::unbounded_channel::<fava_event_model::EventWithRelays>();
    /// let records: fava_event_model::EventRecorder = Arc::new(move |record, _| {
    ///     let _ = sunk.send(record);
    /// });
    /// let relay = Relay::new(
    ///     "wss://relay.example".parse::<RelayUrl>().unwrap(),
    ///     Arc::new(TestTransport { connects }),
    ///     fava_event_model::EventInput { record: records, settled: Arc::new(|task| task()) },
    /// );
    /// let mut connection = relay.connection();
    /// assert_eq!(*connection.snapshot(), fava_relay::Connection::Disconnected);
    ///
    /// let event = TestAccount::new("alice").note("hello", 1).await;
    /// let send = relay.send(event);
    ///
    /// // Answer the connection the relay opened because `send` gave it demand.
    /// let accept = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(accept.send(TransportSession { writer: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
    ///
    /// let sent_id = match written.recv().await.unwrap() {
    ///     fava_relay::ClientMessage::Event(written) => written.id,
    ///     other => panic!("expected EVENT, got {other:?}"),
    /// };
    /// while *connection.snapshot() != fava_relay::Connection::Connected {
    ///     connection.changed().await.unwrap();
    /// }
    /// assert_eq!(send.progress().snapshot().attempts, 1);
    ///
    /// // The transport decodes the relay's answer and hands it to `incoming`;
    /// // here the test plays the relay's part directly.
    /// incoming_tx.send(Ok(fava_relay::RelayMessage::Ok {
    ///     event_id: sent_id,
    ///     accepted: true,
    ///     message: Some("stored".into()),
    /// })).await.unwrap();
    ///
    /// assert_eq!(send.await, Some(SendOutcome::Accepted { message: "stored".into() }));
    /// // An accepted `OK` re-emits the caller's own event to the sink.
    /// assert_eq!(arrived.recv().await.unwrap().id(), sent_id);
    ///
    /// // Nothing retains any demand anymore, so the relay disconnects on its own.
    /// while *connection.snapshot() != fava_relay::Connection::Disconnected {
    ///     connection.changed().await.unwrap();
    /// }
    /// # }
    /// ```
    pub fn new(relay: RelayUrl, transport: Arc<dyn Transport>, input: EventInput) -> Self {
        let wake = Arc::new(Wake {
            notify: Notify::new(),
        });
        let relay = Self(Arc::new(Inner {
            relay,
            transport,
            input,
            pending: Mutex::new(BTreeMap::new()),
            requests: Mutex::new(BTreeMap::new()),
            next_request: AtomicU64::new(1),
            next_demand: AtomicU64::new(1),
            document: Value::new(None),
            document_requested: AtomicBool::new(false),
            document_fetch_order: Mutex::new(0),
            connection: Value::new(Connection::Disconnected),
            connect_error: Value::new(None),
            subscriptions: Value::new(Arc::from([])),
            wake: Arc::clone(&wake),
        }));
        tokio::spawn(run(Arc::downgrade(&relay.0), wake));
        relay
    }

    /// Retains a request to publish `event` (already signed). Returns a
    /// [`SendHandle`] at once; two `send()` calls for the same event share one
    /// tracked entry and one wire write, but each caller's own `SendHandle` keeps
    /// an independent [`SendProgress`]. See [`Relay::new`]'s example, which
    /// sends an event through a real sink and awaits the answer, and
    /// [`SendHandle::release`]'s example, which releases one while another demand
    /// keeps the connection reachable.
    pub fn send(&self, event: Event) -> SendHandle {
        let (answer, receiver) = oneshot::channel();
        let event_id = event.id;
        let demand = self.0.next_demand.fetch_add(1, Ordering::Relaxed);
        let progress = {
            let mut pending = self.0.pending.lock().expect("relay pending lock poisoned");
            pending
                .entry(event.id)
                .or_insert_with(|| Pending {
                    event,
                    answers: Vec::new(),
                    sent_on: 0,
                    cancelled: false,
                })
                .cancelled = false;
            let pending = pending
                .get_mut(&event_id)
                .expect("pending event was inserted");
            pending.answers.retain(|answer| !answer.sender.is_closed());
            let progress = Value::new(SendProgress::default());
            pending.answers.push(PendingAnswer {
                demand,
                sender: answer,
                progress: progress.clone(),
                active: true,
                reply_on: None,
            });
            progress
        };
        self.0.wake.notify.notify_one();
        SendHandle {
            answer: Some(receiver),
            progress,
            event_id,
            demand,
            inner: Arc::clone(&self.0),
        }
    }

    /// Retains one ordinary Nostr REQ for `filters`. Events remain ordinary
    /// full records on the relay's record channel; EOSE never completes
    /// this demand. Retained REQs are keyed by their exact filter list: two
    /// `Req`s created with equal filters share one wire subscription; a
    /// `Req` that joins an existing subscription has its [`Req::progress`]
    /// brought up to that subscription's current facts immediately, and hears
    /// `on_eose` at once when the subscription already has its `EOSE` on the
    /// current connection; it hears only the frames that arrive after it joined.
    /// A subscription the relay closed is never joined: an equal request opens
    /// a subscription of its own, as does one with `groupable: false`, which no
    /// other request joins either.
    ///
    /// `hooks` are the demand's own and follow it through [`Req::set_filters`].
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// use std::sync::Arc;
    /// use fava_relay::{BoxFuture, ClientMessage, Relay, ReqState, Transport, TransportError, TransportSession, TransportWriter};
    /// use fava_primitives::{FilterSnapshot, Kind, RelayUrl};
    /// use tokio::sync::{mpsc, oneshot};
    ///
    /// #[derive(Clone)]
    /// struct TestTransport {
    ///     connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    /// }
    /// struct RecordingWriter(mpsc::UnboundedSender<ClientMessage>);
    /// impl TransportWriter for RecordingWriter {
    ///     fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
    ///         let sent = self.0.send(message);
    ///         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
    ///     }
    /// }
    /// impl Transport for TestTransport {
    ///     fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
    ///         let connects = self.connects.clone();
    ///         Box::pin(async move {
    ///             let (session, received) = oneshot::channel();
    ///             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
    ///             received.await.map_err(|_| TransportError::new("connection refused"))
    ///         })
    ///     }
    ///     fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
    ///         Box::pin(async { Ok(None) })
    ///     }
    /// }
    ///
    /// let (connects, mut connection_requests) = mpsc::unbounded_channel();
    /// let relay = Relay::new(
    ///     "wss://relay.example".parse::<RelayUrl>().unwrap(),
    ///     Arc::new(TestTransport { connects }),
    ///     fava_event_model::EventInput {
    ///         record: Arc::new(|_, _| {}),
    ///         settled: Arc::new(|task| task()),
    ///     },
    /// );
    ///
    /// let notes = vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)];
    /// let first = relay.request(notes.clone(), Default::default());
    /// assert_eq!(first.progress().snapshot().state, ReqState::Pending);
    ///
    /// let accept = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(accept.send(TransportSession { writer: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
    /// let subscription_id = match written.recv().await.unwrap() {
    ///     ClientMessage::Req { subscription_id, .. } => subscription_id,
    ///     other => panic!("expected REQ, got {other:?}"),
    /// };
    /// assert_eq!(first.progress().snapshot().state, ReqState::Active);
    ///
    /// // A second `Req` with the *same* filters joins the subscription
    /// // already on the wire: no new REQ is written for it.
    /// let second = relay.request(notes.clone(), Default::default());
    /// assert_eq!(second.progress().snapshot().state, ReqState::Active);
    ///
    /// incoming_tx.send(Ok(fava_relay::RelayMessage::Eose { subscription_id: subscription_id.clone() })).await.unwrap();
    /// let mut first_progress = first.progress();
    /// while !first_progress.snapshot().eose {
    ///     first_progress.changed().await.unwrap();
    /// }
    ///
    /// // Refiltering `first` moves its demand to a new subscription;
    /// // `second` alone still holds the old one, so it is not closed by this.
    /// first.set_filters(vec![FilterSnapshot::new().kind(Kind::METADATA)]);
    /// let new_subscription_id = match written.recv().await.unwrap() {
    ///     ClientMessage::Req { subscription_id, filters } => {
    ///         assert_eq!(filters, vec![FilterSnapshot::new().kind(Kind::METADATA)]);
    ///         subscription_id
    ///     }
    ///     other => panic!("expected REQ, got {other:?}"),
    /// };
    /// assert_ne!(new_subscription_id, subscription_id);
    ///
    /// // `second` was the old subscription's last holder: dropping it closes that one.
    /// drop(second);
    /// assert!(matches!(
    ///     written.recv().await,
    ///     Some(ClientMessage::Close { subscription_id: closed }) if closed == subscription_id
    /// ));
    /// // `first` was the refiltered subscription's only holder: dropping it closes that one.
    /// drop(first);
    /// assert!(matches!(
    ///     written.recv().await,
    ///     Some(ClientMessage::Close { subscription_id: closed }) if closed == new_subscription_id
    /// ));
    /// # }
    /// ```
    pub fn request(&self, filters: Vec<FilterSnapshot>, hooks: ReqOptions) -> Req {
        let demand = self.0.next_demand.fetch_add(1, Ordering::Relaxed);
        let progress = Value::new(ReqProgress::default());
        let hooks = Arc::new(hooks);
        move_demand(
            &self.0,
            demand,
            progress.clone(),
            Arc::clone(&hooks),
            filters,
        );
        self.0.wake.notify.notify_one();
        Req {
            demand,
            inner: Arc::clone(&self.0),
            progress,
            hooks,
        }
    }

    /// This relay's REQs, republished whenever one opens, moves, closes or
    /// changes progress. Observing it creates no demand and opens no
    /// connection; a REQ leaves the list once its `CLOSE` is written or the
    /// connection ends with no holder left.
    pub fn subscriptions(&self) -> Live<Arc<[RelaySubscription]>> {
        self.0.subscriptions.live()
    }

    /// The URL this relay connects to.
    ///
    /// ```
    /// # use fava_relay::{Relay, Transport, TransportSession, TransportError, BoxFuture};
    /// # use fava_primitives::RelayUrl;
    /// # use std::sync::Arc;
    /// # struct Offline;
    /// # impl Transport for Offline {
    /// #     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
    /// #         Box::pin(async { Err(TransportError::new("offline")) })
    /// #     }
    /// #     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
    /// #         Box::pin(async { Ok(None) })
    /// #     }
    /// # }
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// let url = "wss://relay.example".parse::<RelayUrl>().unwrap();
    /// let relay = Relay::new(
    /// url.clone(),
    /// Arc::new(Offline),
    /// fava_event_model::EventInput { record: Arc::new(|_, _| {}), settled: Arc::new(|task| task()) },
    /// );
    /// assert_eq!(relay.url(), &url);
    /// # }
    /// ```
    pub fn url(&self) -> &RelayUrl {
        &self.0.relay
    }

    /// The relay's connection state. [`Connection::Disconnected`] initially and whenever it waits with no
    /// demand; [`Connection::Connecting`] while an attempt is in flight; [`Connection::Connected`]
    /// from the moment a transport session is acquired until it ends (a failed initial write, no
    /// work, or a read failure); [`Connection::Retrying`] after a failed attempt while it waits to
    /// try again. A session that ends with demand left goes back through `Connecting`. Observing
    /// it opens no connection. See [`Relay::new`]'s example, which reads this before any demand
    /// exists and after the relay disconnects on its own.
    pub fn connection(&self) -> Live<Connection> {
        self.0.connection.live()
    }

    /// Why the last connection attempt failed: the transport's error, or
    /// `None` when the last attempt succeeded or none has been made. It is
    /// replaced by each failed attempt, cleared when a connection opens, and
    /// unchanged by a session ending afterwards. Observing it opens no
    /// connection.
    pub fn connect_error(&self) -> Live<Option<TransportError>> {
        self.0.connect_error.live()
    }

    /// The NIP-11 document, fetched once on first observation and again when
    /// a later connection opens. Observing it does not open a connection,
    /// but calling this for the first time is itself a side effect: it
    /// always starts one HTTP fetch right away, even though it never opens
    /// a WebSocket.
    ///
    /// The returned value reads `None` until the first fetch completes,
    /// then `Some(Ok(document))` once one is fetched successfully, or
    /// `Some(Err(message))` if the fetch failed — including the case where
    /// the relay answers but serves no NIP-11 document at all, which counts
    /// as a failure rather than a document with nothing in it.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// use std::sync::Arc;
    /// use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::RelayUrl;
    /// use serde_json::Value as JsonValue;
    /// use tokio::io::{AsyncReadExt, AsyncWriteExt};
    /// use tokio::net::{TcpListener, TcpStream};
    ///
    /// /// Never asked to open a WebSocket in this example; only `document` is used.
    /// #[derive(Clone)]
    /// struct FixtureTransport {
    ///     document_addr: std::net::SocketAddr,
    /// }
    ///
    /// impl Transport for FixtureTransport {
    ///     fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
    ///         Box::pin(async { Err(TransportError::new("fixture never opens a connection")) })
    ///     }
    ///
    ///     fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
    ///         let addr = self.document_addr;
    ///         Box::pin(async move {
    ///             let mut stream = TcpStream::connect(addr).await.map_err(|error| TransportError::new(error.to_string()))?;
    ///             stream.write_all(b"GET / HTTP/1.1\r\n\r\n").await.map_err(|error| TransportError::new(error.to_string()))?;
    ///             let mut response = Vec::new();
    ///             stream.read_to_end(&mut response).await.map_err(|error| TransportError::new(error.to_string()))?;
    ///             let text = String::from_utf8_lossy(&response);
    ///             let body = text.split("\r\n\r\n").nth(1).unwrap_or_default();
    ///             serde_json::from_str(body).map(Some).map_err(|error| TransportError::new(error.to_string()))
    ///         })
    ///     }
    /// }
    ///
    /// let self_key = TestAccount::new("relay").public_key();
    /// let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    /// let address = listener.local_addr().unwrap();
    /// let body = serde_json::json!({ "name": "fixture relay", "self": self_key.to_hex() }).to_string();
    /// let server = tokio::spawn(async move {
    ///     let (mut stream, _) = listener.accept().await.unwrap();
    ///     let mut request = [0_u8; 1024];
    ///     let _ = stream.read(&mut request).await.unwrap();
    ///     let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    ///     stream.write_all(response.as_bytes()).await.unwrap();
    /// });
    ///
    /// let relay = Relay::new(
    ///     "wss://relay.example".parse::<RelayUrl>().unwrap(),
    ///     Arc::new(FixtureTransport { document_addr: address }),
    ///     fava_event_model::EventInput {
    ///         record: Arc::new(|_, _| {}),
    ///         settled: Arc::new(|task| task()),
    ///     },
    /// );
    ///
    /// let mut document = relay.nip11();
    /// while document.snapshot().is_none() {
    ///     document.changed().await.unwrap();
    /// }
    /// match document.snapshot().as_ref() {
    ///     Some(Ok(document)) => {
    ///         assert_eq!(document.fields["name"], "fixture relay");
    ///         assert_eq!(document.self_key, Some(self_key));
    ///     }
    ///     other => panic!("expected a fetched document, got {other:?}"),
    /// }
    /// server.await.unwrap();
    /// # }
    /// ```
    pub fn nip11(&self) -> Live<DocumentState> {
        if !self.0.document_requested.swap(true, Ordering::AcqRel) {
            fetch_document(Arc::clone(&self.0));
        }
        self.0.document.live()
    }
}

fn note_connection_opened(inner: &Arc<Inner>) {
    if inner.document_requested.load(Ordering::Acquire) {
        fetch_document(Arc::clone(inner));
    }
}

fn fetch_document(inner: Arc<Inner>) {
    let fetch_order = {
        let mut latest = inner
            .document_fetch_order
            .lock()
            .expect("relay document fetch order lock poisoned");
        *latest += 1;
        *latest
    };
    let transport = Arc::clone(&inner.transport);
    let relay = inner.relay.clone();
    let task_inner = Arc::clone(&inner);
    tokio::spawn(async move {
        let result = transport.document(relay).await;
        let latest = task_inner
            .document_fetch_order
            .lock()
            .expect("relay document fetch order lock poisoned");
        if *latest != fetch_order {
            return;
        }
        let state = match result {
            Ok(Some(fields)) => {
                let self_key = fields
                    .get("self")
                    .and_then(JsonValue::as_str)
                    .and_then(|key| PublicKey::from_hex(key).ok());
                Ok(RelayDocument { fields, self_key })
            }
            Ok(None) => Err("relay serves no NIP-11 document".into()),
            Err(_) if matches!(task_inner.document.snapshot().as_ref(), Some(Ok(_))) => return,
            Err(error) => Err(error.to_string()),
        };
        let _ = task_inner.document.set(Some(state));
    });
}

fn detach_demand(inner: &Inner, demand: u64) {
    let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
    for request in requests.values_mut() {
        request.demands.remove(&demand);
    }
    publish_subscriptions(inner, &requests);
}

/// Republishes [`Relay::subscriptions`] from `requests` when it differs from
/// what is published. Callers hold the `requests` lock, so publications
/// arrive in mutation order.
fn publish_subscriptions(inner: &Inner, requests: &BTreeMap<String, Request>) {
    let subscriptions: Arc<[RelaySubscription]> = requests
        .iter()
        .map(|(id, request)| RelaySubscription {
            id: id.clone(),
            filters: request.filters.clone(),
            holders: request.demands.len(),
            progress: request.progress.clone(),
        })
        .collect();
    if *inner.subscriptions.snapshot() != subscriptions {
        let _ = inner.subscriptions.set(subscriptions);
    }
}

/// Moves `demand` to the subscription with `filters`, joining an open one that is not closed.
///
/// A demand that joins a subscription which already has its `EOSE` on the current connection
/// hears `on_eose` through `settled`, so the call is ordered after the events handled so far. The
/// task rechecks, on that connection, that the subscription still has its `EOSE` and the demand.
fn move_demand(
    inner: &Arc<Inner>,
    demand: u64,
    progress: Value<ReqProgress>,
    hooks: Arc<ReqOptions>,
    filters: Vec<FilterSnapshot>,
) {
    let late = {
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        if requests
            .values()
            .any(|request| request.demands.contains_key(&demand) && request.filters == filters)
        {
            return;
        }
        for request in requests.values_mut() {
            request.demands.remove(&demand);
        }
        let subscription_id = hooks
            .groupable
            .then(|| {
                requests.iter().find_map(|(id, request)| {
                    (!request.demands.is_empty()
                        && !request.exclusive
                        && !matches!(request.progress.state, ReqState::Closed(_))
                        && request.filters == filters)
                        .then(|| id.clone())
                })
            })
            .flatten()
            .unwrap_or_else(|| {
                format!(
                    "fava-{}",
                    inner.next_request.fetch_add(1, Ordering::Relaxed)
                )
            });
        let exclusive = !hooks.groupable;
        let request = requests
            .entry(subscription_id.clone())
            .or_insert_with(|| Request {
                filters,
                sent_on: 0,
                exclusive,
                progress: ReqProgress::default(),
                demands: BTreeMap::new(),
            });
        let _ = progress.set(request.progress.clone());
        let late = (request.progress.eose && hooks.on_eose.is_some())
            .then_some((subscription_id, request.sent_on));
        request.demands.insert(
            demand,
            Demand {
                progress,
                hooks: Arc::clone(&hooks),
            },
        );
        publish_subscriptions(inner, &requests);
        late
    };
    if let Some((subscription_id, joined_on)) = late {
        let inner_for_task = Arc::clone(inner);
        (inner.input.settled)(Box::new(move || {
            let still_held = inner_for_task
                .requests
                .lock()
                .expect("relay requests lock poisoned")
                .get(&subscription_id)
                .is_some_and(|request| {
                    request.sent_on == joined_on
                        && request.progress.eose
                        && request.demands.contains_key(&demand)
                });
            if still_held && let Some(on_eose) = &hooks.on_eose {
                on_eose();
            }
        }));
    }
}

fn set_progress(request: &mut Request, progress: ReqProgress) {
    request.progress = progress.clone();
    for demand in request.demands.values() {
        let _ = demand.progress.set(progress.clone());
    }
}

/// Runs for as long as at least one `Relay` handle (hence a strong `Inner`)
/// exists. Holds only a `Weak<Inner>` plus the small, cycle-free `Wake`
/// handle, so the last `Relay` handle dropping runs `Drop for Inner`, which
/// notifies this loop; it then fails to upgrade and returns, ending the
/// task.
async fn run(inner: Weak<Inner>, wake: Arc<Wake>) {
    let mut connection = 0;
    let mut failures: u32 = 0;
    loop {
        let Some(strong) = inner.upgrade() else {
            return;
        };
        discard_cancelled(&strong);
        if !has_demand(&strong) {
            // Release the strong handle before an indefinite wait: holding it
            // here would keep `Inner` alive forever once the last `Relay`
            // handle is gone, defeating the exit this loop exists to take.
            set_connection(&strong, Connection::Disconnected);
            drop(strong);
            wake.notify.notified().await;
            continue;
        }
        note_send_attempt(&strong);
        set_connection(&strong, Connection::Connecting);
        let session = match strong.transport.connect(strong.relay.clone()).await {
            Ok(session) => session,
            Err(error) => {
                if strong.connect_error.snapshot().as_ref().as_ref() != Some(&error) {
                    let _ = strong.connect_error.set(Some(error));
                }
                failures = failures.saturating_add(1);
                set_connection(&strong, Connection::Retrying);
                drop(strong);
                if !wait_to_reconnect(&inner, &wake, failed_attempt_wait(failures)).await {
                    return;
                }
                continue;
            }
        };
        failures = 0;
        if strong.connect_error.snapshot().is_some() {
            let _ = strong.connect_error.set(None);
        }
        let TransportSession {
            writer,
            mut incoming,
        } = session;
        connection += 1;
        set_connection(&strong, Connection::Connected);
        note_connection_opened(&strong);
        if write_pending(&strong, &writer, connection).await.is_ok()
            && has_session_work(&strong, connection)
        {
            loop {
                tokio::select! {
                    _ = wake.notify.notified() => {
                        if write_pending(&strong, &writer, connection).await.is_err()
                            || !has_session_work(&strong, connection)
                        {
                            break;
                        }
                    },
                    received = incoming.recv() => match received {
                        Some(Ok(message)) => if !receive(&strong, message, connection) { break; },
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
        disconnect_pending(&strong, connection);
        disconnect_requests(&strong);
        // Demand left after the session: the next attempt follows the short wait below.
        set_connection(
            &strong,
            if has_demand(&strong) {
                Connection::Connecting
            } else {
                Connection::Disconnected
            },
        );
        drop(strong);
        if !wait_to_reconnect(&inner, &wake, RECONNECT_AFTER_DROP).await {
            return;
        }
    }
}

/// Publishes `state` unless it is already current, so watchers see only real changes.
fn set_connection(inner: &Inner, state: Connection) {
    if *inner.connection.snapshot() != state {
        let _ = inner.connection.set(state);
    }
}

/// Wait before connecting again after an open connection dropped.
const RECONNECT_AFTER_DROP: std::time::Duration = std::time::Duration::from_millis(100);

/// Wait after the `failures`th failed attempt in a row: 200 ms, doubling,
/// capped at 5 min.
fn failed_attempt_wait(failures: u32) -> std::time::Duration {
    const FIRST_MS: u64 = 200;
    const CAP_MS: u64 = 5 * 60 * 1000;
    let doublings = failures.saturating_sub(1).min(20);
    std::time::Duration::from_millis((FIRST_MS << doublings).min(CAP_MS))
}

/// Sleeps for `wait` without keeping `Inner` alive. Returns false when the
/// last `Relay` handle dropped meanwhile and the loop should end. Wake-ups for
/// new demand do not cut the wait short.
async fn wait_to_reconnect(inner: &Weak<Inner>, wake: &Wake, wait: std::time::Duration) -> bool {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return inner.strong_count() > 0,
            _ = wake.notify.notified() => {
                if inner.strong_count() == 0 {
                    return false;
                }
            }
        }
    }
}

fn note_send_attempt(inner: &Inner) {
    let pending = inner.pending.lock().expect("relay pending lock poisoned");
    for pending in pending.values().filter(|pending| !pending.cancelled) {
        for answer in pending.answers.iter().filter(|answer| answer.active) {
            let attempts = answer.progress.snapshot().attempts;
            let _ = answer.progress.set(SendProgress {
                attempts: attempts + 1,
            });
        }
    }
}

fn discard_cancelled(inner: &Inner) {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .retain(|_, pending| !pending.cancelled);
}

fn disconnect_pending(inner: &Inner, connection: u64) {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .retain(|_, pending| {
            pending
                .answers
                .retain(|answer| answer.active || answer.reply_on != Some(connection));
            if pending.sent_on == connection {
                pending.sent_on = 0;
            }
            pending.cancelled = !pending.answers.iter().any(|answer| answer.active);
            !pending.answers.is_empty()
        });
}

fn has_demand(inner: &Inner) -> bool {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .values()
        .any(|pending| !pending.cancelled)
        || inner
            .requests
            .lock()
            .expect("relay requests lock poisoned")
            .values()
            .any(|request| {
                !request.demands.is_empty()
                    && !matches!(request.progress.state, ReqState::Closed(_))
            })
}

fn has_session_work(inner: &Inner, connection: u64) -> bool {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .values()
        .any(|pending| !pending.cancelled)
        || inner
            .requests
            .lock()
            .expect("relay requests lock poisoned")
            .values()
            .any(|request| {
                !request.demands.is_empty()
                    || (request.demands.is_empty() && request.sent_on == connection)
            })
}

fn disconnect_requests(inner: &Inner) {
    let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
    requests.retain(|_, request| !request.demands.is_empty());
    // A request that closed and a request opened with equal filters after it (A46) are equal
    // again once both are reset: the later one's demands move to the earlier one.
    let ids = requests.keys().cloned().collect::<Vec<_>>();
    let mut merged = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        if merged.contains(id) || requests[id].exclusive {
            continue;
        }
        for later in &ids[index + 1..] {
            if requests[later].exclusive || requests[later].filters != requests[id].filters {
                continue;
            }
            let moved = std::mem::take(
                &mut requests
                    .get_mut(later)
                    .expect("relay request listed above")
                    .demands,
            );
            requests
                .get_mut(id)
                .expect("relay request listed above")
                .demands
                .extend(moved);
            merged.push(later.clone());
        }
    }
    for id in &merged {
        requests.remove(id);
    }
    for request in requests.values_mut() {
        request.sent_on = 0;
        set_progress(request, ReqProgress::default());
    }
    publish_subscriptions(inner, &requests);
}

async fn write_pending(
    inner: &Inner,
    writer: &Arc<dyn crate::TransportWriter>,
    connection: u64,
) -> Result<(), ()> {
    let events = inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .iter()
        .filter(|(_, pending)| !pending.cancelled && pending.sent_on != connection)
        .map(|(id, pending)| (*id, pending.event.clone()))
        .collect::<Vec<_>>();
    for (id, event) in events {
        writer
            .write(ClientMessage::Event(event))
            .await
            .map_err(|_| ())?;
        if let Some(pending) = inner
            .pending
            .lock()
            .expect("relay pending lock poisoned")
            .get_mut(&id)
        {
            pending.sent_on = connection;
        }
    }
    let requests = {
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        requests.retain(|_, request| !request.demands.is_empty() || request.sent_on == connection);
        publish_subscriptions(inner, &requests);
        requests
            .iter()
            .filter_map(|(id, request)| {
                if request.demands.is_empty() {
                    Some((id.clone(), None))
                } else if request.sent_on != connection
                    && !matches!(request.progress.state, ReqState::Closed(_))
                {
                    Some((id.clone(), Some(request.filters.clone())))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    for (subscription_id, filters) in requests {
        let closing = filters.is_none();
        let message = match filters {
            Some(filters) => ClientMessage::Req {
                subscription_id: subscription_id.clone(),
                filters,
            },
            None => ClientMessage::Close {
                subscription_id: subscription_id.clone(),
            },
        };
        writer.write(message).await.map_err(|_| ())?;
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        let Some(request) = requests.get_mut(&subscription_id) else {
            continue;
        };
        if closing && request.demands.is_empty() {
            requests.remove(&subscription_id);
            publish_subscriptions(inner, &requests);
            continue;
        } else if closing {
            request.sent_on = 0;
            set_progress(request, ReqProgress::default());
        } else {
            request.sent_on = connection;
            if !request.demands.is_empty() && !matches!(request.progress.state, ReqState::Closed(_))
            {
                set_progress(
                    request,
                    ReqProgress {
                        state: ReqState::Active,
                        eose: false,
                    },
                );
            }
        }
        publish_subscriptions(inner, &requests);
    }
    Ok(())
}

/// Applies `EOSE` or `CLOSED` once every event this relay sent before it has been delivered or
/// rejected, then tells the demands' hooks. A reconnect in between drops it: the request is no
/// longer on `connection`.
///
/// The progress is set and the lock released before any hook runs, so a hook can close its
/// request, open another and read the progress it was told about.
fn receive_progress(
    inner: &Arc<Inner>,
    subscription_id: String,
    progress: ReqProgress,
    connection: u64,
) {
    let apply = {
        let inner = Arc::clone(inner);
        move || {
            let hooks: Vec<Arc<ReqOptions>> = {
                let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
                let Some(request) = requests.get_mut(&subscription_id) else {
                    return;
                };
                if request.sent_on != connection {
                    return;
                }
                let hooks = request
                    .demands
                    .values()
                    .map(|demand| Arc::clone(&demand.hooks))
                    .collect();
                set_progress(request, progress.clone());
                publish_subscriptions(&inner, &requests);
                hooks
            };
            match &progress.state {
                ReqState::Closed(message) => {
                    for hook in hooks.iter().filter_map(|hooks| hooks.on_closed.as_ref()) {
                        hook(message);
                    }
                }
                _ => {
                    for hook in hooks.iter().filter_map(|hooks| hooks.on_eose.as_ref()) {
                        hook();
                    }
                }
            }
        }
    };
    (inner.input.settled)(Box::new(apply));
}

/// The continuation that tells the hooks of the demands on `subscription_id` about an event
/// frame, once `fava-events` handled the event: they hear the verified event, and nothing when
/// the event was rejected, deleted or expired. The frame counts when the request is on this
/// connection at the time it is read, so a frame still queued when the connection ends is
/// reported. `None` when no demand listens.
fn event_seen(
    inner: &Arc<Inner>,
    subscription_id: &str,
    connection: u64,
) -> Option<EventContinuation> {
    let seen: Vec<EventSeenHook> = {
        let requests = inner.requests.lock().expect("relay requests lock poisoned");
        let request = requests.get(subscription_id)?;
        if request.sent_on != connection {
            return None;
        }
        request
            .demands
            .values()
            .filter_map(|demand| demand.hooks.on_event_seen.clone())
            .collect()
    };
    if seen.is_empty() {
        return None;
    }
    Some(Box::new(move |event| {
        if let Some(event) = event {
            for hook in seen {
                hook(&event);
            }
        }
    }))
}

fn receive(inner: &Arc<Inner>, received: RelayMessage, connection: u64) -> bool {
    match received {
        RelayMessage::Event {
            subscription_id,
            event,
        } => {
            let seen = event_seen(inner, &subscription_id, connection);
            emit(inner, event, seen);
        }
        RelayMessage::Eose { subscription_id } => receive_progress(
            inner,
            subscription_id,
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            },
            connection,
        ),
        RelayMessage::Closed {
            subscription_id,
            message,
        } => receive_progress(
            inner,
            subscription_id,
            ReqProgress {
                state: ReqState::Closed(message),
                eose: false,
            },
            connection,
        ),
        RelayMessage::Ok {
            event_id,
            accepted,
            message,
        } => {
            let pending = inner
                .pending
                .lock()
                .expect("relay pending lock poisoned")
                .remove(&event_id);
            if let Some(pending) = pending {
                let answer = if accepted {
                    SendOutcome::Accepted {
                        message: message.unwrap_or_default(),
                    }
                } else {
                    SendOutcome::Refused {
                        message: message.unwrap_or_default(),
                    }
                };
                for waiter in pending.answers {
                    let _ = waiter.sender.send(answer.clone());
                }
                if accepted {
                    emit(inner, pending.event, None);
                }
            }
        }
        _ => {}
    }
    has_session_work(inner, connection)
}

fn emit(inner: &Inner, event: Event, then: Option<EventContinuation>) {
    (inner.input.record)(
        EventWithRelays {
            event: Arc::new(event),
            relays: [inner.relay.clone()].into(),
        },
        then,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoxFuture, TransportSession, TransportWriter};
    use fava_event_model::EventRecorder;
    use fava_primitives::Kind;
    use fava_test_support::TestAccount;
    use tokio::sync::mpsc;

    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    struct TestWriter(mpsc::UnboundedSender<ClientMessage>);

    struct GateWriter {
        writes: mpsc::UnboundedSender<ClientMessage>,
        permits: Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<()>>>,
    }

    fn immediate(record: EventRecorder) -> EventInput {
        EventInput {
            record,
            settled: Arc::new(|task| task()),
        }
    }

    fn record_sink(records: mpsc::UnboundedSender<EventWithRelays>) -> EventInput {
        immediate(Arc::new(move |record, _| {
            let _ = records.send(record);
        }))
    }

    /// Waits until `live` shows `state`.
    async fn reaches(live: &mut Live<Connection>, state: Connection) {
        while *live.snapshot() != state {
            live.changed().await.unwrap();
        }
    }

    fn discarded_records() -> EventInput {
        immediate(Arc::new(|_, _| {}))
    }

    impl TransportWriter for TestWriter {
        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(message);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    impl TransportWriter for GateWriter {
        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let writes = self.writes.clone();
            let permits = Arc::clone(&self.permits);
            Box::pin(async move {
                writes
                    .send(message)
                    .map_err(|_| TransportError::new("test connection closed"))?;
                permits
                    .lock()
                    .await
                    .recv()
                    .await
                    .ok_or_else(|| TransportError::new("test connection closed"))
            })
        }
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
            Box::pin(async { Err(TransportError::new("test transport has no document")) })
        }
    }

    struct DocumentTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
        documents:
            mpsc::UnboundedSender<oneshot::Sender<Result<Option<JsonValue>, TransportError>>>,
    }

    impl Transport for DocumentTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("document test stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("document test refused connection"))
            })
        }

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
            let documents = self.documents.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                documents
                    .send(completion)
                    .map_err(|_| TransportError::new("document test stopped"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("document test dropped completion"))?
            })
        }
    }

    async fn event(content: &str) -> Event {
        TestAccount::new("relay-tests").note(content, 1).await
    }

    #[tokio::test]
    async fn nip11_is_cached_on_the_relay_without_connecting() {
        let (connects, mut connection_requests) = mpsc::unbounded_channel();
        let (documents, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(DocumentTransport {
                connects,
                documents,
            }),
            discarded_records(),
        );

        let mut document = relay.nip11();
        assert_eq!(*document.snapshot(), None);
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        request
            .send(Ok(Some(serde_json::json!({"name": "fixture"}))))
            .unwrap();
        document.changed().await.unwrap();
        assert_eq!(
            document.snapshot().as_ref(),
            &Some(Ok(RelayDocument {
                fields: serde_json::json!({"name": "fixture"}),
                self_key: None,
            }))
        );
        assert!(matches!(
            connection_requests.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        ));
    }

    #[tokio::test]
    async fn nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch() {
        let (connects, mut connection_requests) = mpsc::unbounded_channel();
        let (documents, mut document_requests) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(DocumentTransport {
                connects,
                documents,
            }),
            discarded_records(),
        );
        let mut document = relay.nip11();
        let lazy = document_requests.recv().await.unwrap();

        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let first = connection_requests.recv().await.unwrap();
        let (_writes, _incoming, first_session) = session();
        assert!(first.send(first_session).is_ok());
        let refresh = document_requests.recv().await.unwrap();
        refresh
            .send(Ok(Some(serde_json::json!({"name": "connected"}))))
            .unwrap();
        document.changed().await.unwrap();
        lazy.send(Ok(Some(serde_json::json!({"name": "lazy"}))))
            .unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), document.changed())
                .await
                .is_err()
        );
        assert_eq!(
            document
                .snapshot()
                .as_ref()
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .fields,
            serde_json::json!({"name": "connected"})
        );
        drop(request);
    }

    async fn subscriptions_until(
        live: &mut Live<Arc<[RelaySubscription]>>,
        ready: impl Fn(&[RelaySubscription]) -> bool,
    ) -> Arc<[RelaySubscription]> {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let snapshot = (*live.snapshot()).clone();
                if ready(&snapshot) {
                    return snapshot;
                }
                live.changed().await.unwrap();
            }
        })
        .await
        .expect("subscriptions did not reach the expected state")
    }

    #[tokio::test]
    async fn subscriptions_follow_requests_holders_progress_and_close() {
        let (connects, mut connection_requests) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let mut subscriptions = relay.subscriptions();
        assert!(subscriptions.snapshot().is_empty());
        // Observing opens nothing.
        assert!(matches!(
            connection_requests.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        ));

        let notes = vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)];
        let first = relay.request(notes.clone(), Default::default());
        let second = relay.request(notes.clone(), Default::default());
        let listed = subscriptions_until(&mut subscriptions, |all| {
            all.len() == 1 && all[0].holders == 2
        })
        .await;
        assert_eq!(listed[0].filters, notes);
        assert_eq!(listed[0].progress, ReqProgress::default());
        let id = listed[0].id.clone();

        let (mut written, incoming, connection) = session();
        assert!(
            connection_requests
                .recv()
                .await
                .unwrap()
                .send(connection)
                .is_ok()
        );
        assert!(matches!(
            written.recv().await,
            Some(ClientMessage::Req { subscription_id, .. }) if subscription_id == id
        ));
        let listed = subscriptions_until(&mut subscriptions, |all| {
            all[0].progress.state == ReqState::Active
        })
        .await;
        assert!(!listed[0].progress.eose);

        incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: id.clone(),
            }))
            .await
            .unwrap();
        subscriptions_until(&mut subscriptions, |all| all[0].progress.eose).await;

        // Moving one holder splits the shared REQ; the other keeps its progress.
        let metadata = vec![FilterSnapshot::new().kind(Kind::METADATA)];
        first.set_filters(metadata.clone());
        let listed = subscriptions_until(&mut subscriptions, |all| {
            all.len() == 2 && all.iter().all(|one| one.holders == 1)
        })
        .await;
        let kept = listed.iter().find(|one| one.id == id).unwrap();
        assert_eq!(kept.filters, notes);
        assert!(kept.progress.eose);
        let moved = listed.iter().find(|one| one.id != id).unwrap();
        assert_eq!(moved.filters, metadata);
        assert!(!moved.progress.eose);

        drop(second);
        subscriptions_until(&mut subscriptions, |all| {
            all.len() == 1 && all[0].filters == metadata
        })
        .await;
        drop(first);
        subscriptions_until(&mut subscriptions, |all| all.is_empty()).await;
        drop(incoming);
    }

    fn session() -> (
        mpsc::UnboundedReceiver<ClientMessage>,
        mpsc::Sender<Result<RelayMessage, TransportError>>,
        TransportSession,
    ) {
        let (writes, written) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        (
            written,
            incoming,
            TransportSession {
                writer: Arc::new(TestWriter(writes)),
                incoming: received,
            },
        )
    }

    type GatedSession = (
        mpsc::UnboundedReceiver<ClientMessage>,
        mpsc::UnboundedSender<()>,
        mpsc::Sender<Result<RelayMessage, TransportError>>,
        TransportSession,
    );

    fn gated_session() -> GatedSession {
        let (writes, written) = mpsc::unbounded_channel();
        let (permits, permitted) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        (
            written,
            permits,
            incoming,
            TransportSession {
                writer: Arc::new(GateWriter {
                    writes,
                    permits: Arc::new(tokio::sync::Mutex::new(permitted)),
                }),
                incoming: received,
            },
        )
    }

    #[tokio::test]
    async fn send_progress_counts_connections_while_the_send_is_retained() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );

        let send = relay.send(event("count connections").await);
        let _connection = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(send.progress().snapshot().attempts, 1);
    }

    #[tokio::test]
    async fn shared_event_sends_keep_independent_attempt_counts() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );

        let event = event("shared event").await;
        let first = relay.send(event.clone());
        let _connection = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let second = relay.send(event);

        assert_eq!(first.progress().snapshot().attempts, 1);
        assert_eq!(second.progress().snapshot().attempts, 0);
    }

    #[tokio::test]
    async fn shares_demand_reconnects_and_emits_full_records() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, mut received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );

        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );

        let first = event("first").await;
        let first_send = relay.send(first.clone());
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (mut writes, incoming, first_session) = session();
        assert!(request.send(first_session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == first.id)
        );

        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: "read".into(),
                event: first.clone(),
            }))
            .await
            .unwrap();
        let observed = received.recv().await.unwrap();
        assert_eq!(observed.id(), first.id);
        assert_eq!(observed.relays.len(), 1);

        let second = event("second").await;
        let second_send = relay.send(second.clone());
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == second.id)
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );

        drop(incoming);
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (mut writes, incoming, second_session) = session();
        assert!(request.send(second_session).is_ok());
        let resent = [writes.recv().await.unwrap(), writes.recv().await.unwrap()]
            .into_iter()
            .map(|message| match message {
                ClientMessage::Event(event) => event.id,
                _ => panic!("relay wrote a non-event"),
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            resent,
            std::collections::BTreeSet::from([first.id, second.id])
        );

        for event in [&first, &second] {
            incoming
                .send(Ok(RelayMessage::Ok {
                    event_id: event.id,
                    accepted: true,
                    message: Some("stored".into()),
                }))
                .await
                .unwrap();
        }
        assert_eq!(
            first_send.await,
            Some(SendOutcome::Accepted {
                message: "stored".into()
            })
        );
        assert_eq!(
            second_send.await,
            Some(SendOutcome::Accepted {
                message: "stored".into()
            })
        );
        let accepted = [
            received.recv().await.unwrap(),
            received.recv().await.unwrap(),
        ];
        assert_eq!(
            accepted
                .into_iter()
                .map(|record| record.id())
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([first.id, second.id])
        );
        drop(incoming);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn released_written_send_receives_an_answer_while_another_demand_keeps_the_socket_open() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, mut received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let demand = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let event = event("late answer").await;
        let send = relay.send(event.clone());
        let request = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(request.send(session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id)
        );

        drop(send);
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
        assert_eq!(received.recv().await.unwrap().id(), event.id);
        drop(demand);
        drop(incoming);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn released_same_event_reply_ends_on_disconnect_before_another_send_retries() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let event = event("shared late answer").await;
        let old = relay.send(event.clone());
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, first_session) = session();
        assert!(connect.send(first_session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id)
        );

        let other = relay.send(event.clone());
        let old_reply = old.release();
        drop(incoming);

        let reconnect = requested.recv().await.unwrap();
        let (mut writes, incoming, second_session) = session();
        assert!(reconnect.send(second_session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id)
        );
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();

        assert_eq!(
            other.await,
            Some(SendOutcome::Accepted {
                message: "stored".into()
            })
        );
        assert_eq!(old_reply.await, None);
    }

    #[tokio::test]
    async fn request_stays_open_after_eose_and_reports_progress() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let connect = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        assert_eq!(request.progress().snapshot().state, ReqState::Active);
        incoming
            .send(Ok(RelayMessage::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if request.progress().snapshot().eose {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(matches!(
            request.progress().snapshot().state,
            ReqState::Active
        ));
        drop(request);
    }

    type Held = Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>;
    type Log = Arc<Mutex<Vec<&'static str>>>;

    /// An event input standing in for a slow event worker: each event is logged as it arrives, and
    /// each settle request is logged and its task held until the test runs it. An event that
    /// comes with a continuation holds it too, until the test runs it; the worker accepts the
    /// event unless its content is `"rejected"`.
    fn held_input() -> (Held, Log, EventInput) {
        let held: Held = Arc::default();
        let log: Log = Arc::default();
        let (events, settles) = (Arc::clone(&log), Arc::clone(&log));
        let (continued, queue) = (Arc::clone(&held), Arc::clone(&held));
        (
            held,
            log,
            EventInput {
                record: Arc::new(move |record, then| {
                    events.lock().unwrap().push("event");
                    if let Some(then) = then {
                        let rejected = record.event.content == "rejected";
                        continued.lock().unwrap().push(Box::new(move || {
                            then((!rejected).then_some(record.event));
                        }));
                    }
                }),
                settled: Arc::new(move |task| {
                    settles.lock().unwrap().push("settle");
                    queue.lock().unwrap().push(task);
                }),
            },
        )
    }

    struct HeldSession {
        relay: Relay,
        request: Req,
        held: Held,
        log: Log,
        subscription_id: String,
        incoming: mpsc::Sender<Result<RelayMessage, TransportError>>,
        writes: mpsc::UnboundedReceiver<ClientMessage>,
    }

    async fn held_session() -> HeldSession {
        held_session_with(ReqOptions::default()).await
    }

    async fn held_session_with(hooks: ReqOptions) -> HeldSession {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let (held, log, input) = held_input();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            input,
        );
        let request = relay.request(vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)], hooks);
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let ClientMessage::Req {
            subscription_id, ..
        } = writes.recv().await.unwrap()
        else {
            panic!("expected REQ");
        };
        HeldSession {
            relay,
            request,
            held,
            log,
            subscription_id,
            incoming,
            writes,
        }
    }

    /// Runs the oldest held task, waiting for one.
    async fn run_next(held: &Held) {
        let task = held_task(held).await;
        task();
    }

    async fn held_task(held: &Held) -> Box<dyn FnOnce() + Send> {
        // The message has been read once its settle task is held.
        while held.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        held.lock().unwrap().remove(0)
    }

    #[tokio::test]
    async fn eose_is_applied_only_after_the_events_before_it_settle() {
        let session = held_session().await;
        let progress = session.request.progress();
        let id = session.subscription_id.clone();
        for _ in 0..2 {
            session
                .incoming
                .send(Ok(RelayMessage::Event {
                    subscription_id: id.clone(),
                    event: event("before eose").await,
                }))
                .await
                .unwrap();
        }
        session
            .incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: id,
            }))
            .await
            .unwrap();
        let task = held_task(&session.held).await;
        // Both events reached the event input before the EOSE asked to be ordered after them.
        assert_eq!(*session.log.lock().unwrap(), ["event", "event", "settle"]);
        assert!(!progress.snapshot().eose);
        task();
        assert!(progress.snapshot().eose);
    }

    type Heard = Arc<Mutex<Vec<String>>>;

    /// Hooks that write what they hear into one list.
    fn listening() -> (Heard, ReqOptions) {
        let heard = Heard::default();
        let (seen, eose, closed) = (Arc::clone(&heard), Arc::clone(&heard), Arc::clone(&heard));
        (
            heard,
            ReqOptions {
                groupable: true,
                on_event_seen: Some(Arc::new(move |event| {
                    seen.lock().unwrap().push(format!("seen {}", event.id));
                })),
                on_eose: Some(Arc::new(move || eose.lock().unwrap().push("eose".into()))),
                on_closed: Some(Arc::new(move |message| {
                    closed.lock().unwrap().push(format!("closed {message}"));
                })),
            },
        )
    }

    async fn send_message(session: &HeldSession, message: RelayMessage) {
        session.incoming.send(Ok(message)).await.unwrap();
    }

    #[tokio::test]
    async fn every_valid_event_frame_on_the_subscription_is_heard_after_the_worker_handled_it() {
        let (heard, hooks) = listening();
        let session = held_session_with(hooks).await;
        let id = session.subscription_id.clone();
        let account = TestAccount::new("relay-tests");
        let (first, second) = (account.note("one", 1).await, account.note("two", 2).await);
        let ids = [first.id, second.id, first.id];
        // An event on another subscription is not this request's.
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: "other".into(),
                event: account.note("elsewhere", 3).await,
            },
        )
        .await;
        for event in [first.clone(), second, first] {
            send_message(
                &session,
                RelayMessage::Event {
                    subscription_id: id.clone(),
                    event,
                },
            )
            .await;
        }
        for _ in 0..3 {
            run_next(&session.held).await;
        }
        assert_eq!(
            *heard.lock().unwrap(),
            ids.map(|id| format!("seen {id}")),
            "repeats included, in arrival order"
        );
        assert_eq!(
            *session.log.lock().unwrap(),
            ["event", "event", "event", "event"],
            "one send per frame (the other subscription's included): no settle task"
        );
    }

    #[tokio::test]
    async fn a_rejected_event_frame_is_not_heard() {
        let (heard, hooks) = listening();
        let session = held_session_with(hooks).await;
        let account = TestAccount::new("relay-tests");
        let (rejected, kept) = (
            account.note("rejected", 1).await,
            account.note("kept", 2).await,
        );
        for event in [rejected, kept.clone()] {
            send_message(
                &session,
                RelayMessage::Event {
                    subscription_id: session.subscription_id.clone(),
                    event,
                },
            )
            .await;
        }
        for _ in 0..2 {
            run_next(&session.held).await;
        }
        assert_eq!(*heard.lock().unwrap(), [format!("seen {}", kept.id)]);
    }

    #[tokio::test]
    async fn a_frame_with_no_listener_passes_no_continuation() {
        let session = held_session().await;
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: session.subscription_id.clone(),
                event: event("nobody listens").await,
            },
        )
        .await;
        while session.log.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        assert!(session.held.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_event_frame_queued_across_a_reconnect_is_still_heard() {
        let (heard, hooks) = listening();
        let session = held_session_with(hooks).await;
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: session.subscription_id.clone(),
                event: event("queued").await,
            },
        )
        .await;
        let task = held_task(&session.held).await;
        let HeldSession {
            request,
            incoming,
            writes,
            ..
        } = session;
        drop(incoming);
        drop(writes);
        while request.progress().snapshot().state != ReqState::Pending {
            tokio::task::yield_now().await;
        }
        task();
        assert_eq!(heard.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn eose_and_closed_reach_their_hooks_after_the_progress_is_set() {
        let (heard, mut hooks) = listening();
        // Each hook records the progress it reads when it runs.
        let read: Arc<Mutex<Option<Live<ReqProgress>>>> = Arc::default();
        let (at_eose, eose_heard) = (Arc::clone(&read), Arc::clone(&heard));
        hooks.on_eose = Some(Arc::new(move || {
            let eose = at_eose.lock().unwrap().as_ref().unwrap().snapshot().eose;
            eose_heard
                .lock()
                .unwrap()
                .push(format!("eose, reads eose {eose}"));
        }));
        let (at_closed, closed_heard) = (Arc::clone(&read), Arc::clone(&heard));
        hooks.on_closed = Some(Arc::new(move |message| {
            let state = at_closed
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .snapshot()
                .state
                .clone();
            closed_heard
                .lock()
                .unwrap()
                .push(format!("closed {message}, reads {state:?}"));
        }));
        let session = held_session_with(hooks).await;
        let progress = session.request.progress();
        *read.lock().unwrap() = Some(progress.clone());
        let id = session.subscription_id.clone();
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: id.clone(),
            },
        )
        .await;
        let task = held_task(&session.held).await;
        assert!(heard.lock().unwrap().is_empty());
        task();
        assert_eq!(*heard.lock().unwrap(), ["eose, reads eose true"]);

        send_message(
            &session,
            RelayMessage::Closed {
                subscription_id: id,
                message: "auth-required".into(),
            },
        )
        .await;
        run_next(&session.held).await;
        assert_eq!(
            *heard.lock().unwrap(),
            [
                "eose, reads eose true",
                "closed auth-required, reads Closed(\"auth-required\")"
            ]
        );
    }

    #[tokio::test]
    async fn a_hook_runs_with_no_relay_lock_held() {
        let (_, mut hooks) = listening();
        let session_relay: Arc<Mutex<Option<Relay>>> = Arc::default();
        let relay_for_hook = Arc::clone(&session_relay);
        hooks.on_eose = Some(Arc::new(move || {
            let relay = relay_for_hook.lock().unwrap().clone().unwrap();
            // Opening a request takes the relay's locks.
            drop(relay.request(
                vec![FilterSnapshot::new().kind(Kind::METADATA)],
                Default::default(),
            ));
        }));
        let session = held_session_with(hooks).await;
        *session_relay.lock().unwrap() = Some(session.relay.clone());
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: session.subscription_id.clone(),
            },
        )
        .await;
        run_next(&session.held).await;
    }

    #[tokio::test]
    async fn a_late_joiner_hears_eose_once_settled_and_only_later_frames() {
        let session = held_session().await;
        let id = session.subscription_id.clone();
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: id.clone(),
                event: event("before the join").await,
            },
        )
        .await;
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: id.clone(),
            },
        )
        .await;
        run_next(&session.held).await;
        assert!(session.request.progress().snapshot().eose);

        let (heard, hooks) = listening();
        let late = session
            .relay
            .request(vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)], hooks);
        assert!(
            late.progress().snapshot().eose,
            "joined at the current facts"
        );
        assert!(heard.lock().unwrap().is_empty(), "ordered after the worker");
        run_next(&session.held).await;
        assert_eq!(*heard.lock().unwrap(), ["eose"]);

        let later = event("after the join").await;
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: id,
                event: later.clone(),
            },
        )
        .await;
        run_next(&session.held).await;
        assert_eq!(
            *heard.lock().unwrap(),
            ["eose".to_string(), format!("seen {}", later.id)]
        );
    }

    #[tokio::test]
    async fn a_late_joiners_eose_is_dropped_when_the_connection_ends_before_it_settles() {
        let session = held_session().await;
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: session.subscription_id.clone(),
            },
        )
        .await;
        run_next(&session.held).await;
        let (heard, hooks) = listening();
        let late = session
            .relay
            .request(vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)], hooks);
        let task = held_task(&session.held).await;
        let HeldSession {
            request,
            incoming,
            writes,
            ..
        } = session;
        drop(incoming);
        drop(writes);
        while request.progress().snapshot().state != ReqState::Pending {
            tokio::task::yield_now().await;
        }
        task();
        assert!(heard.lock().unwrap().is_empty());
        drop(late);
    }

    /// Release-only diagnostic: the reader's cost per `EVENT` frame, with and without an
    /// `on_event_seen` hook. The sink runs inline and calls the continuation, so the difference
    /// is the lookup of the demands' hooks, the boxed continuation and the hook call itself.
    /// `tools/cargow test -p fava-relay --release event_seen_cost -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "release-only diagnostic; run alone"]
    async fn event_seen_cost_per_frame() {
        const FRAMES: usize = 400_000;
        let note = event("measured").await;
        for round in 0..3 {
            for hooked in [false, true] {
                let (connects, mut requested) = mpsc::unbounded_channel();
                let received = Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let sink = Arc::clone(&received);
                let relay = Relay::new(
                    RelayUrl::parse("wss://relay.example").unwrap(),
                    Arc::new(TestTransport { connects }),
                    EventInput {
                        record: Arc::new(move |record, then| {
                            sink.fetch_add(1, Ordering::Relaxed);
                            if let Some(then) = then {
                                then(Some(record.event));
                            }
                        }),
                        settled: Arc::new(|task| task()),
                    },
                );
                let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let counted = Arc::clone(&seen);
                let request = relay.request(
                    vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
                    ReqOptions {
                        on_event_seen: hooked.then(|| {
                            Arc::new(move |_: &Arc<Event>| {
                                counted.fetch_add(1, Ordering::Relaxed);
                            }) as _
                        }),
                        ..ReqOptions::default()
                    },
                );
                let connect = requested.recv().await.unwrap();
                // Every frame is queued before the reader starts, so the clock measures the
                // reader alone (the first request of a relay is `fava-1`).
                let (writes, written) = mpsc::unbounded_channel();
                let (incoming, received_frames) = mpsc::channel(FRAMES);
                for _ in 0..FRAMES {
                    incoming
                        .send(Ok(RelayMessage::Event {
                            subscription_id: "fava-1".into(),
                            event: note.clone(),
                        }))
                        .await
                        .unwrap();
                }
                let _keep_open = (incoming, written);
                let started = std::time::Instant::now();
                assert!(
                    connect
                        .send(TransportSession {
                            writer: Arc::new(TestWriter(writes)),
                            incoming: received_frames,
                        })
                        .is_ok()
                );
                let wanted = if hooked { &seen } else { &received };
                while wanted.load(Ordering::Relaxed) < FRAMES {
                    tokio::task::yield_now().await;
                }
                let elapsed = started.elapsed();
                if hooked {
                    assert_eq!(seen.load(Ordering::Relaxed), FRAMES);
                }
                println!(
                    "round {round} on_event_seen {}: {:.0} ns/frame ({FRAMES} frames, {elapsed:?})",
                    if hooked { "on " } else { "off" },
                    elapsed.as_nanos() as f64 / FRAMES as f64
                );
                drop(request);
            }
        }
    }

    #[tokio::test]
    async fn a_request_that_is_not_groupable_joins_nothing_and_nothing_joins_it() {
        let mut session = held_session().await;
        let notes = vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)];
        let alone = session.relay.request(
            notes.clone(),
            ReqOptions {
                groupable: false,
                ..ReqOptions::default()
            },
        );
        let ClientMessage::Req {
            subscription_id: own,
            ..
        } = session.writes.recv().await.unwrap()
        else {
            panic!("expected a REQ of its own");
        };
        assert_ne!(own, session.subscription_id);
        // An ordinary equal request joins the first subscription, not the exclusive one.
        let joined = session.relay.request(notes.clone(), Default::default());
        let listed = session.relay.subscriptions().snapshot();
        let holders = |id: &str| listed.iter().find(|s| s.id == id).map(|s| s.holders);
        assert_eq!(holders(&session.subscription_id), Some(2));
        assert_eq!(holders(&own), Some(1));
        // A refilter back and forth stays exclusive.
        alone.set_filters(vec![FilterSnapshot::new().kind(Kind::METADATA)]);
        alone.set_filters(vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)]);
        let listed = session.relay.subscriptions().snapshot();
        let exclusive = listed
            .iter()
            .find(|s| s.holders == 1 && s.filters == notes)
            .map(|s| s.id.clone())
            .unwrap();
        assert_ne!(exclusive, session.subscription_id);
        // With the exclusive subscription the only equal one open, a new request still does not
        // join it.
        drop(joined);
        drop(session.request);
        let third = session.relay.request(notes, Default::default());
        let listed = session.relay.subscriptions().snapshot();
        assert_eq!(
            listed.iter().find(|s| s.id == exclusive).map(|s| s.holders),
            Some(1)
        );
        drop((alone, third));
    }

    #[tokio::test]
    async fn a_request_that_is_not_groupable_is_not_merged_on_reconnect() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let filters = vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)];
        let shared = relay.request(filters.clone(), Default::default());
        let alone = relay.request(
            filters,
            ReqOptions {
                groupable: false,
                ..ReqOptions::default()
            },
        );
        let connect = requested.recv().await.unwrap();
        let (_writes, incoming, first_session) = session();
        assert!(connect.send(first_session).is_ok());
        drop(incoming);
        let reconnect = requested.recv().await.unwrap();
        let (mut writes, _incoming, second_session) = session();
        assert!(reconnect.send(second_session).is_ok());
        for _ in 0..2 {
            let written =
                tokio::time::timeout(std::time::Duration::from_secs(1), writes.recv()).await;
            assert!(
                matches!(written, Ok(Some(ClientMessage::Req { .. }))),
                "a REQ per request after the reconnect"
            );
        }
        let listed = relay.subscriptions().snapshot();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|s| s.holders == 1));
        drop((shared, alone));
    }

    #[tokio::test]
    async fn a_closed_request_is_not_joined() {
        let mut session = held_session().await;
        let id = session.subscription_id.clone();
        send_message(
            &session,
            RelayMessage::Closed {
                subscription_id: id.clone(),
                message: "auth-required".into(),
            },
        )
        .await;
        run_next(&session.held).await;
        let (heard, hooks) = listening();
        let second = session
            .relay
            .request(vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)], hooks);
        assert_eq!(second.progress().snapshot().state, ReqState::Pending);
        let ClientMessage::Req {
            subscription_id, ..
        } = session.writes.recv().await.unwrap()
        else {
            panic!("expected a REQ of its own");
        };
        assert_ne!(subscription_id, id);
        assert!(heard.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn closed_is_applied_only_after_the_events_before_it_settle() {
        let session = held_session().await;
        let progress = session.request.progress();
        let id = session.subscription_id.clone();
        session
            .incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: id.clone(),
                event: event("before closed").await,
            }))
            .await
            .unwrap();
        session
            .incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: id,
                message: "auth-required".into(),
            }))
            .await
            .unwrap();
        let task = held_task(&session.held).await;
        assert_eq!(*session.log.lock().unwrap(), ["event", "settle"]);
        assert_eq!(progress.snapshot().state, ReqState::Active);
        task();
        assert_eq!(
            progress.snapshot().state,
            ReqState::Closed("auth-required".into())
        );
    }

    #[tokio::test]
    async fn an_eose_that_settles_after_a_reconnect_is_dropped() {
        let session = held_session().await;
        session
            .incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: session.subscription_id.clone(),
            }))
            .await
            .unwrap();
        let task = held_task(&session.held).await;
        // The connection ends before the held task runs.
        let HeldSession {
            request,
            incoming,
            writes,
            ..
        } = session;
        drop(incoming);
        drop(writes);
        while request.progress().snapshot().state != ReqState::Pending {
            tokio::task::yield_now().await;
        }
        task();
        assert_eq!(*request.progress().snapshot(), ReqProgress::default());
    }

    #[tokio::test]
    async fn an_eose_that_settles_after_the_last_holder_left_does_not_reach_a_new_holder() {
        let mut session = held_session().await;
        session
            .incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: session.subscription_id.clone(),
            }))
            .await
            .unwrap();
        let task = held_task(&session.held).await;
        // The last holder leaves and an equal request joins before the relay writes anything.
        drop(session.request);
        let rejoined = session.relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let mut closed = false;
        let new_id = loop {
            match session.writes.recv().await.unwrap() {
                ClientMessage::Close { subscription_id } => {
                    assert_eq!(subscription_id, session.subscription_id);
                    closed = true;
                }
                ClientMessage::Req {
                    subscription_id, ..
                } => break subscription_id,
                message => panic!("unexpected {message:?}"),
            }
        };
        assert!(closed);
        // The new holder gets its own subscription id, so the old EOSE has nothing to mark.
        assert_ne!(new_id, session.subscription_id);
        task();
        assert_eq!(
            *rejoined.progress().snapshot(),
            ReqProgress {
                state: ReqState::Active,
                eose: false,
            }
        );
    }

    #[tokio::test]
    async fn refiltering_one_shared_request_keeps_the_other_on_its_old_wire_id() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let first = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let second = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let connect = requested.recv().await.unwrap();
        let (mut writes, _incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let old_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );

        first.set_filters(vec![FilterSnapshot::new().kind(Kind::METADATA)]);

        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![FilterSnapshot::new().kind(Kind::METADATA)])
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );
        drop(second);
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id)
        );
    }

    #[tokio::test]
    async fn closed_request_is_not_restarted_by_an_unrelated_send() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id,
                message: "closed".into(),
            }))
            .await
            .unwrap();
        tokio::task::yield_now().await;
        assert!(matches!(
            request.progress().snapshot().state,
            ReqState::Closed(_)
        ));

        let sent = relay.send(event("other work").await);
        assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );
        drop(sent);
    }

    #[tokio::test]
    async fn equal_requests_are_one_request_after_a_reconnect() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let filters = vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)];
        let a = relay.request(filters.clone(), Default::default());
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, first_session) = session();
        assert!(connect.send(first_session).is_ok());
        let closed_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: closed_id,
                message: "closed".into(),
            }))
            .await
            .unwrap();
        while !matches!(a.progress().snapshot().state, ReqState::Closed(_)) {
            tokio::task::yield_now().await;
        }
        // An equal request opens its own subscription: the closed one is never joined.
        let b = relay.request(filters, Default::default());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));
        assert_eq!(relay.subscriptions().snapshot().len(), 2);

        drop(incoming);
        let reconnect = requested.recv().await.unwrap();
        let (mut writes, _incoming, second_session) = session();
        assert!(reconnect.send(second_session).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), writes.recv())
                .await
                .is_err()
        );
        let listed = relay.subscriptions().snapshot();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].holders, 2);
        drop((a, b));
    }

    #[tokio::test]
    async fn dropping_the_last_request_writes_close_while_an_event_keeps_the_socket_open() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let connect = requested.recv().await.unwrap();
        let (mut writes, _incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        let send = relay.send(event("keeps socket open").await);
        assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
        drop(request);
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id: closed }) if closed == subscription_id)
        );
        drop(send);
    }

    #[tokio::test]
    async fn refilter_during_a_write_closes_the_written_old_request_then_sends_the_new_one() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let connect = requested.recv().await.unwrap();
        let (mut writes, permits, _incoming, session) = gated_session();
        assert!(connect.send(session).is_ok());
        let old_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        request.set_filters(vec![FilterSnapshot::new().kind(Kind::METADATA)]);
        permits.send(()).unwrap();
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id)
        );
        permits.send(()).unwrap();
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![FilterSnapshot::new().kind(Kind::METADATA)])
        );
        permits.send(()).unwrap();
    }

    #[tokio::test]
    async fn disconnect_resets_active_eose_to_pending() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected REQ, got {message:?}"),
        };
        incoming
            .send(Ok(RelayMessage::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::task::yield_now().await;
        assert!(request.progress().snapshot().eose);
        drop(incoming);
        requested.recv().await.unwrap();
        assert_eq!(*request.progress().snapshot(), ReqProgress::default());
    }

    #[tokio::test]
    async fn connection_stays_disconnected_while_merely_observed_with_no_demand() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );

        let connection = relay.connection();

        assert_eq!(*connection.snapshot(), Connection::Disconnected);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn connection_is_retrying_after_a_failed_attempt() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let mut connection = relay.connection();

        drop(requested.recv().await.unwrap());
        reaches(&mut connection, Connection::Retrying).await;

        let (_writes, _incoming, retry_session) = session();
        assert!(requested.recv().await.unwrap().send(retry_session).is_ok());
        reaches(&mut connection, Connection::Connected).await;

        drop(request);
        reaches(&mut connection, Connection::Disconnected).await;
    }

    #[tokio::test]
    async fn connection_goes_through_connecting_across_a_reconnect() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let mut connection = relay.connection();

        let first = requested.recv().await.unwrap();
        assert_eq!(*connection.snapshot(), Connection::Connecting);
        let (_writes, incoming, first_session) = session();
        assert!(first.send(first_session).is_ok());
        reaches(&mut connection, Connection::Connected).await;

        drop(incoming);
        reaches(&mut connection, Connection::Connecting).await;

        let second = requested.recv().await.unwrap();
        let (_writes, _incoming, second_session) = session();
        assert!(second.send(second_session).is_ok());
        reaches(&mut connection, Connection::Connected).await;

        drop(request);
    }

    #[tokio::test]
    async fn connect_error_holds_the_last_failure_until_a_connection_opens() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let mut connect_error = relay.connect_error();
        assert!(connect_error.snapshot().is_none());
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );

        // Dropping the session sender makes the test transport's connect fail.
        drop(requested.recv().await.unwrap());
        connect_error.changed().await.unwrap();
        assert_eq!(
            connect_error
                .snapshot()
                .as_ref()
                .as_ref()
                .unwrap()
                .to_string(),
            "test connection refused"
        );

        // The same error on the next attempt does not notify again.
        let first_failure = connect_error.snapshot();
        drop(requested.recv().await.unwrap());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(Arc::ptr_eq(&first_failure, &connect_error.snapshot()));

        let (_writes, incoming, session) = session();
        assert!(requested.recv().await.unwrap().send(session).is_ok());
        connect_error.changed().await.unwrap();
        assert!(connect_error.snapshot().is_none());
        reaches(&mut relay.connection(), Connection::Connected).await;

        // A session ending is not a connection attempt failing.
        drop(incoming);
        let second = requested.recv().await.unwrap();
        assert!(connect_error.snapshot().is_none());

        // A failed attempt after a session ended is recorded.
        drop(second);
        connect_error.changed().await.unwrap();
        assert!(connect_error.snapshot().is_some());

        drop(request);
    }

    #[test]
    fn failed_attempt_wait_doubles_from_200_ms_and_caps_at_5_min() {
        let ms = |failures| failed_attempt_wait(failures).as_millis();
        assert_eq!([ms(1), ms(2), ms(3), ms(4)], [200, 400, 800, 1600]);
        assert_eq!(ms(11), 204_800);
        assert_eq!(ms(12), 300_000);
        assert_eq!(ms(u32::MAX), 300_000);
    }

    #[tokio::test]
    async fn reconnect_waits_grow_after_failures_and_reset_after_a_success() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let request = relay.request(
            vec![FilterSnapshot::new().kind(Kind::TEXT_NOTE)],
            Default::default(),
        );
        let ms = std::time::Duration::from_millis;

        // Failed attempts: 200 ms, then 400 ms.
        let first = requested.recv().await.unwrap();
        let failed_at = std::time::Instant::now();
        drop(first);
        let second = requested.recv().await.unwrap();
        assert!(failed_at.elapsed() >= ms(200));
        let failed_at = std::time::Instant::now();
        drop(second);
        let third = requested.recv().await.unwrap();
        assert!(failed_at.elapsed() >= ms(400));

        // A success resets the count; a dropped connection waits 100 ms,
        // and a failure right after waits 200 ms again.
        let (_writes, incoming, session) = session();
        assert!(third.send(session).is_ok());
        reaches(&mut relay.connection(), Connection::Connected).await;
        let dropped_at = std::time::Instant::now();
        drop(incoming);
        let fourth = requested.recv().await.unwrap();
        let waited = dropped_at.elapsed();
        assert!(waited >= ms(100) && waited < ms(200), "{waited:?}");
        let failed_at = std::time::Instant::now();
        drop(fourth);
        let _fifth = requested.recv().await.unwrap();
        let waited = failed_at.elapsed();
        assert!(waited >= ms(200) && waited < ms(400), "{waited:?}");

        drop(request);
    }

    #[tokio::test]
    async fn idle_run_task_ends_after_the_last_relay_handle_drops() {
        let (connects, _requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        // A second, independently spawned `run()` over the same `Inner` and
        // `Wake`, so this test does not depend on observing the handle
        // `Relay::new` already spawned internally.
        let probe = tokio::spawn(run(Arc::downgrade(&relay.0), Arc::clone(&relay.0.wake)));
        drop(relay);
        tokio::time::timeout(std::time::Duration::from_secs(1), probe)
            .await
            .expect("idle run task did not end after the last Relay handle dropped")
            .unwrap();
    }
}
