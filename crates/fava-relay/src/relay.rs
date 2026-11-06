use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use fava_event_model::{EventContinuation, EventInput, EventWithRelays};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, PublicKey, RelayUrl};
use serde_json::Value as JsonValue;
use tokio::sync::{Notify, oneshot};

use crate::requests::{DEFAULT_REQ_DEBOUNCE, Late, Requests, parse_id, wire_id};
use crate::{
    ClientMessage, RelayMessage, Transport, TransportConnection, TransportError, TransportSession,
};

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
/// [`Req`]. A `Req` hears the frames of every wire subscription it references, and only those that
/// arrive after it referenced it. See [`Relay::request`].
#[derive(Clone)]
pub struct ReqOptions {
    /// `true` (the default) lets this `Req` reference wire subscriptions already on the relay
    /// that cover its filters, and lets later `Req`s reference what it opens. `false` gives it a
    /// `REQ` of its own: it references no other subscription and no other `Req` references its.
    /// Holds through [`Req::set_filters`].
    pub groupable: bool,
    /// An `EVENT` frame arrived on a subscription this `Req` references and `fava-events` handled
    /// its event: the verified event, new or already held (the held copy), repeats included. A
    /// subscription that covers this `Req` carries events outside its own filters, and an event
    /// can arrive on two of the subscriptions it references, so this hears those too: check the
    /// event against the filters when only matches matter. Never runs for an event that is
    /// invalid, deleted or expired.
    pub on_event_seen: Option<EventSeenHook>,
    /// Every subscription this `Req` references has sent its `EOSE` on the current connection:
    /// the last of them arrived, or this `Req` came to reference only subscriptions that already
    /// had it. Can run again after a reconnect.
    pub on_eose: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The relay closed a subscription this `Req` references with this `CLOSED` message on the
    /// current connection. Can run again after a reconnect, which rewrites the `REQ`.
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

/// One REQ on the wire, which every [`Req`] it covers references. Read
/// through [`Relay::subscriptions`].
#[derive(Clone, Debug, PartialEq)]
pub struct RelaySubscription {
    /// The subscription id written in the `REQ` message.
    pub id: String,
    /// The filters this REQ asks for: what grouping compares. A REQ opened by a fold was written
    /// with them plus `limit: 1`. A [`Req`] referencing it may ask for less, or for more
    /// with another REQ beside this one.
    pub filters: Vec<FilterSnapshot>,
    /// How many retained [`Req`]s reference this REQ. It is 0 while the `CLOSE`
    /// is not yet written, and for a REQ opened by a fold until its `EOSE`.
    pub holders: usize,
    /// This REQ's wire progress, which goes into every holder's [`Req::progress`].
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

    /// Plans this demand again for `filters`, regardless of the current state: what the
    /// relay subscriptions already on the relay cover is referenced, and only the rest is
    /// written. It references what the new filters need before it lets go of what they no longer
    /// need, so a relay subscription it still shares is not closed. A relay
    /// subscription already written is never narrowed: a smaller filter that is still covered
    /// writes nothing. The only no-op is calling this with filters that already equal what this
    /// `Req` currently has. See [`Relay::request`]'s example, which refilters one shared
    /// subscription without closing a sibling `Req`.
    pub fn set_filters(&self, filters: Vec<FilterSnapshot>) {
        place_demand(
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
    /// use fava_relay::{BoxFuture, Relay, SendOutcome, Transport, TransportConnection, TransportError, TransportSession};
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};
    /// use tokio::sync::{mpsc, oneshot};
    ///
    /// # #[derive(Clone)]
    /// struct TestTransport {
    ///     connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    /// }
    /// struct RecordingWriter(mpsc::UnboundedSender<fava_relay::ClientMessage>);
    /// impl TransportConnection for RecordingWriter {
    ///     fn close(&self) {}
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
    /// let _kept_open = relay.request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], Default::default());
    ///
    /// let send = relay.send(event.clone());
    ///
    /// let first = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(first.send(TransportSession { connection: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
    /// assert!(matches!(written.recv().await, Some(fava_relay::ClientMessage::Event(written)) if written.id == event.id));
    /// assert_eq!(send.progress().snapshot().attempts, 1);
    ///
    /// // Ending this connection leaves the `Req`'s demand in place, so the
    /// // relay reconnects and rewrites the still unanswered event.
    /// drop(incoming_tx);
    /// let second = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(second.send(TransportSession { connection: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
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
    active_transport: Mutex<Option<Arc<dyn TransportConnection>>>,
    input: EventInput,
    pending: Mutex<BTreeMap<EventId, Pending>>,
    requests: Mutex<Requests>,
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
    /// use fava_relay::{BoxFuture, Relay, SendOutcome, Transport, TransportConnection, TransportError, TransportSession};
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
    /// impl TransportConnection for RecordingWriter {
    ///     fn close(&self) {}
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
    /// assert!(accept.send(TransportSession { connection: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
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
        Self::with_req_debounce(relay, transport, input, DEFAULT_REQ_DEBOUNCE)
    }

    /// [`Relay::new`] with `req_debounce` as how long new relay subscriptions wait for others to
    /// join them before they are written, instead of [`DEFAULT_REQ_DEBOUNCE`]. The first waiting
    /// subscription sets the deadline; later ones do not move it. Zero writes at the next pass of
    /// the relay's task; a large value holds every new subscription that long.
    pub fn with_req_debounce(
        relay: RelayUrl,
        transport: Arc<dyn Transport>,
        input: EventInput,
        req_debounce: Duration,
    ) -> Self {
        let wake = Arc::new(Wake {
            notify: Notify::new(),
        });
        let relay = Self(Arc::new(Inner {
            relay,
            transport,
            active_transport: Mutex::new(None),
            input,
            pending: Mutex::new(BTreeMap::new()),
            requests: Mutex::new(Requests::new(req_debounce)),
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
    /// this demand.
    ///
    /// Wire subscriptions that wait to be written (about 5 ms from the first one) are combined
    /// when their filters are equal or differ in the values of one field. Nothing joins a
    /// subscription already written, and none is narrowed or written again under its id; once
    /// two of the same `Req` that differ in the values of one field both have their `EOSE`, a new
    /// subscription for their union is written with `limit: 1`, and both are closed once that has
    /// its `EOSE`. A new filter is compared with every wire
    /// subscription on the relay: this `Req` references the ones that cover all or part of it,
    /// and only what none of them covers is written. Nothing is written when the open
    /// subscriptions cover everything. A wire subscription is closed when its last `Req` lets go
    /// of it. [`Req::progress`] combines the subscriptions the `Req` references, and the `Req`
    /// hears `on_eose` at once when every one of them already has its `EOSE` on the current
    /// connection; it hears only the frames that arrive after it referenced them. A subscription
    /// the relay closed is never referenced by a new `Req`, as are those of a request with
    /// `groupable: false`, which references no other subscription and none references its.
    ///
    /// `hooks` are the demand's own and follow it through [`Req::set_filters`].
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// use std::sync::Arc;
    /// use fava_relay::{BoxFuture, ClientMessage, Relay, ReqState, Transport, TransportConnection, TransportError, TransportSession};
    /// use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
    /// use tokio::sync::{mpsc, oneshot};
    ///
    /// #[derive(Clone)]
    /// struct TestTransport {
    ///     connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    /// }
    /// struct RecordingWriter(mpsc::UnboundedSender<ClientMessage>);
    /// impl TransportConnection for RecordingWriter {
    ///     fn close(&self) {}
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
    /// let notes = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    /// let first = relay.request(notes.clone(), Default::default());
    /// assert_eq!(first.progress().snapshot().state, ReqState::Pending);
    ///
    /// let accept = connection_requests.recv().await.unwrap();
    /// let (writes, mut written) = mpsc::unbounded_channel();
    /// let (incoming_tx, incoming_rx) = mpsc::channel(8);
    /// assert!(accept.send(TransportSession { connection: Arc::new(RecordingWriter(writes)), incoming: incoming_rx }).is_ok());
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
    /// first.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
    /// let new_subscription_id = match written.recv().await.unwrap() {
    ///     ClientMessage::Req { subscription_id, filters } => {
    ///         assert_eq!(filters, vec![FilterSnapshot::new().kind(KIND_METADATA)]);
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
        place_demand(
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

    /// The active transport connection, or `None` while disconnected or connecting.
    /// Retaining this handle creates no demand and does not keep an idle connection open.
    /// A reconnect creates a different handle; callbacks belong to the handle they attach to.
    pub fn transport(&self) -> Option<Arc<dyn TransportConnection>> {
        self.0.active_transport.lock().unwrap().clone()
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
    requests.release(demand);
    publish_subscriptions(inner, &requests);
    // Letting go can start a fold or `CLOSE` a REQ (A61).
    inner.wake.notify.notify_one();
}

/// Republishes [`Relay::subscriptions`] from `requests` when it differs from
/// what is published. Callers hold the `requests` lock, so publications
/// arrive in mutation order.
fn publish_subscriptions(inner: &Inner, requests: &Requests) {
    let subscriptions: Arc<[RelaySubscription]> = requests
        .subscriptions
        .iter()
        .map(|(id, request)| RelaySubscription {
            id: wire_id(*id),
            filters: request.filters.clone(),
            holders: request.holders.len(),
            progress: request.progress.clone(),
        })
        .collect();
    if *inner.subscriptions.snapshot() != subscriptions {
        let _ = inner.subscriptions.set(subscriptions);
    }
}

/// Plans `demand` again for `filters` (A8): it references the relay subscriptions that cover them
/// and any it opens for the rest, then lets go of the ones it no longer needs.
///
/// A demand whose subscriptions all have their `EOSE` on the current connection after this hears
/// `on_eose` through `settled`, so the call is ordered after the events handled so far. The task
/// rechecks, on that connection, that each of them still has its `EOSE` and the demand.
fn place_demand(
    inner: &Arc<Inner>,
    demand: u64,
    progress: Value<ReqProgress>,
    hooks: Arc<ReqOptions>,
    filters: Vec<FilterSnapshot>,
) {
    let late: Option<Late> = {
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        let late = requests.place(demand, progress, Arc::clone(&hooks), filters);
        publish_subscriptions(inner, &requests);
        late
    };
    if let Some(connection) = late {
        let inner_for_task = Arc::clone(inner);
        (inner.input.settled)(Box::new(move || {
            let still_held = inner_for_task
                .requests
                .lock()
                .expect("relay requests lock poisoned")
                .take_late(demand, connection);
            if still_held && let Some(on_eose) = &hooks.on_eose {
                on_eose();
            }
        }));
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
            connection: writer,
            mut incoming,
        } = session;
        connection += 1;
        *strong.active_transport.lock().unwrap() = Some(Arc::clone(&writer));
        set_connection(&strong, Connection::Connected);
        note_connection_opened(&strong);
        if write_pending(&strong, &writer, connection).await.is_ok()
            && has_session_work(&strong, connection)
        {
            loop {
                let flush_at = strong
                    .requests
                    .lock()
                    .expect("relay requests lock poisoned")
                    .flush_at;
                tokio::select! {
                    _ = until(flush_at) => {
                        if write_pending(&strong, &writer, connection).await.is_err()
                            || !has_session_work(&strong, connection)
                        {
                            break;
                        }
                    },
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
        writer.close();
        *strong.active_transport.lock().unwrap() = None;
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

/// Completes at `deadline`, or never when there is none.
async fn until(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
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
            .subscriptions
            .values()
            .any(|request| {
                !request.holders.is_empty()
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
            .subscriptions
            .values()
            .any(|request| {
                !request.holders.is_empty()
                    || (request.holders.is_empty() && request.sent_on == connection)
            })
}

/// The connection ended: every relay subscription still referenced is to be written again, and
/// those that closed beside an equal one merge with it (A48).
fn disconnect_requests(inner: &Inner) {
    let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
    requests.reset();
    publish_subscriptions(inner, &requests);
}

async fn write_pending(
    inner: &Inner,
    writer: &Arc<dyn crate::TransportConnection>,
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
        requests.subscriptions.retain(|_, request| {
            !request.holders.is_empty()
                || request.sent_on == connection
                || !request.replaces.is_empty()
        });
        // A relay subscription never written waits for its deadline (A6); one written on an
        // earlier connection is written again at once (A5).
        let due = requests
            .flush_at
            .is_none_or(|deadline| tokio::time::Instant::now() >= deadline);
        // A subscription about to be written counts as written from here, so that a demand that
        // lets go of it while the write is awaited still finds it to `CLOSE`. A `CLOSE` waits for
        // the deadline too, and goes out after the `REQ`s of the same pass, so a `Req` that moves
        // to a new subscription never leaves the relay without one (A9, A53).
        let mut writes = requests
            .subscriptions
            .iter_mut()
            .filter_map(|(id, request)| {
                let folding = !request.replaces.is_empty();
                if request.holders.is_empty() && !folding {
                    due.then_some((*id, None))
                } else if request.sent_on != connection
                    && !matches!(request.progress.state, ReqState::Closed(_))
                    && (request.written || due)
                {
                    request.sent_on = connection;
                    request.written = true;
                    // A fold's new subscription asks for one stored event, since the relays read
                    // all answer `EOSE` to that (A58). The logical filter stays as it is (A59).
                    let filters = if folding {
                        vec![request.filters[0].clone().limit(1)]
                    } else {
                        request.filters.clone()
                    };
                    Some((*id, Some(filters)))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        writes.sort_by_key(|(id, filters)| (filters.is_none(), *id));
        if due {
            requests.flush_at = None;
        }
        publish_subscriptions(inner, &requests);
        writes
    };
    for (id, filters) in requests {
        let closing = filters.is_none();
        let subscription_id = wire_id(id);
        let message = match filters {
            Some(filters) => ClientMessage::Req {
                subscription_id,
                filters,
            },
            None => ClientMessage::Close { subscription_id },
        };
        writer.write(message).await.map_err(|_| ())?;
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        let Some(request) = requests.subscriptions.get_mut(&id) else {
            continue;
        };
        if closing {
            // Nothing can reference a subscription between its snapshot and its `CLOSE`: it was
            // written already, so no demand joins it.
            requests.subscriptions.remove(&id);
        } else if (!request.holders.is_empty() || !request.replaces.is_empty())
            && !matches!(request.progress.state, ReqState::Closed(_))
        {
            requests.set_wire_progress(
                id,
                ReqProgress {
                    state: ReqState::Active,
                    eose: false,
                },
            );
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
    let Some(id) = parse_id(&subscription_id) else {
        return;
    };
    let apply = {
        let inner = Arc::clone(inner);
        move || {
            let hooks: Vec<Arc<ReqOptions>> = {
                let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
                let Some(request) = requests.subscriptions.get(&id) else {
                    return;
                };
                if request.sent_on != connection {
                    return;
                }
                let holders: Vec<u64> = request.holders.iter().copied().collect();
                let turned = requests.set_wire_progress(id, progress.clone());
                let closed = matches!(progress.state, ReqState::Closed(_));
                let folded = (progress.eose || closed) && requests.fold(id, closed);
                // `CLOSED` tells every holder of the relay subscription; `EOSE` tells the
                // demands that now have it from all the relay subscriptions they hold (A55).
                let told = if matches!(progress.state, ReqState::Closed(_)) {
                    holders
                } else {
                    turned
                };
                let hooks = told
                    .iter()
                    .filter_map(|demand| requests.demands.get(demand))
                    .map(|demand| Arc::clone(&demand.hooks))
                    .collect();
                publish_subscriptions(&inner, &requests);
                if folded {
                    inner.wake.notify.notify_one();
                }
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
        let request = requests.subscriptions.get(&parse_id(subscription_id)?)?;
        if request.sent_on != connection {
            return None;
        }
        request
            .holders
            .iter()
            .filter_map(|demand| requests.demands.get(demand)?.hooks.on_event_seen.clone())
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
    use crate::{BoxFuture, TransportConnection, TransportSession};
    use fava_event_model::EventRecorder;
    use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE};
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

    impl TransportConnection for TestWriter {
        fn close(&self) {}
        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(message);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    impl TransportConnection for GateWriter {
        fn close(&self) {}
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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

        let notes = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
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
        let metadata = vec![FilterSnapshot::new().kind(KIND_METADATA)];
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

    /// How long after `request` the first `REQ` is written on an open connection, on the paused
    /// clock, so the answer is the debounce itself.
    async fn req_delay(req_debounce: Option<Duration>) -> Duration {
        let (connects, mut connection_requests) = mpsc::unbounded_channel();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let transport = Arc::new(TestTransport { connects });
        let relay = match req_debounce {
            Some(req_debounce) => {
                Relay::with_req_debounce(url, transport, discarded_records(), req_debounce)
            }
            None => Relay::new(url, transport, discarded_records()),
        };
        let started = tokio::time::Instant::now();
        let _first = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            Default::default(),
        );
        let (mut written, _incoming, connection) = session();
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
            Some(ClientMessage::Req { .. })
        ));
        started.elapsed()
    }

    #[tokio::test(start_paused = true)]
    async fn a_req_waits_the_relays_debounce_before_it_is_written() {
        assert_eq!(req_delay(None).await, DEFAULT_REQ_DEBOUNCE);
        assert_eq!(DEFAULT_REQ_DEBOUNCE, Duration::from_millis(5));
        assert_eq!(req_delay(Some(Duration::ZERO)).await, Duration::ZERO);
        assert_eq!(
            req_delay(Some(Duration::from_secs(60))).await,
            Duration::from_secs(60)
        );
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
                connection: Arc::new(TestWriter(writes)),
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
                connection: Arc::new(GateWriter {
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
        let request = relay.request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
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
                vec![FilterSnapshot::new().kind(KIND_METADATA)],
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
            .request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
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
            .request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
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
    /// `tools/bazelw test -c opt //crates/fava-relay:tests --test_arg=event_seen_cost --test_arg=--ignored --test_arg=--nocapture`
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
                    vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
                            connection: Arc::new(TestWriter(writes)),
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
        let notes = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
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
        alone.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
        alone.set_filters(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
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
        let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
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
            .request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            Default::default(),
        );
        let ClientMessage::Req {
            subscription_id: new_id,
            ..
        } = session.writes.recv().await.unwrap()
        else {
            panic!("the replacement REQ goes out first");
        };
        assert!(matches!(
            session.writes.recv().await,
            Some(ClientMessage::Close { subscription_id }) if subscription_id == session.subscription_id
        ));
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            Default::default(),
        );
        let second = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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

        first.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);

        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![FilterSnapshot::new().kind(KIND_METADATA)])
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
        let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
        request.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
        permits.send(()).unwrap();
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![FilterSnapshot::new().kind(KIND_METADATA)])
        );
        permits.send(()).unwrap();
        assert!(
            matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id)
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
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

    fn key(n: u8) -> PublicKey {
        PublicKey::from_byte_array([n; 32])
    }

    fn notes_by(authors: &[u8]) -> Vec<FilterSnapshot> {
        vec![
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors(authors.iter().map(|n| key(*n))),
        ]
    }

    /// A relay with a connection already open, a `Req` that keeps it open, and what it writes.
    async fn open_relay() -> (
        Relay,
        Req,
        mpsc::UnboundedReceiver<ClientMessage>,
        mpsc::Sender<Result<RelayMessage, TransportError>>,
    ) {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        // Demand that keeps the connection open without being a note request.
        let keeper = relay.request(
            vec![FilterSnapshot::new().kind(KIND_METADATA)],
            Default::default(),
        );
        let (mut writes, incoming, connection) = session();
        assert!(requested.recv().await.unwrap().send(connection).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));
        (relay, keeper, writes, incoming)
    }

    async fn next_req(
        writes: &mut mpsc::UnboundedReceiver<ClientMessage>,
    ) -> (String, Vec<FilterSnapshot>) {
        let written = tokio::time::timeout(std::time::Duration::from_secs(5), writes.recv())
            .await
            .expect("no message was written");
        match written {
            Some(ClientMessage::Req {
                subscription_id,
                filters,
            }) => (subscription_id, filters),
            other => panic!("expected REQ, got {other:?}"),
        }
    }

    /// The next message written, which must be a `CLOSE`: its subscription id.
    async fn next_close(writes: &mut mpsc::UnboundedReceiver<ClientMessage>) -> String {
        let written = tokio::time::timeout(std::time::Duration::from_secs(5), writes.recv())
            .await
            .expect("no message was written");
        match written {
            Some(ClientMessage::Close { subscription_id }) => subscription_id,
            other => panic!("expected CLOSE, got {other:?}"),
        }
    }

    async fn nothing_written(writes: &mut mpsc::UnboundedReceiver<ClientMessage>) {
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(60), writes.recv())
                .await
                .is_err(),
            "nothing should have been written"
        );
    }

    fn held_by(relay: &Relay, id: &str) -> Option<usize> {
        relay
            .subscriptions()
            .snapshot()
            .iter()
            .find(|one| one.id == id)
            .map(|one| one.holders)
    }

    /// Lets the relay task run until it waits again.
    async fn let_the_relay_task_run() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn requests_inside_the_debounce_on_an_open_connection_become_one() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let _a = relay.request(notes_by(&[1]), Default::default());
        let_the_relay_task_run().await;
        // With a debounce of 0 ms the relay task writes `a` alone at this point.
        let _b = relay.request(notes_by(&[2]), Default::default());
        let _c = relay.request(notes_by(&[3]), Default::default());
        let (_, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[1, 2, 3]));
        nothing_written(&mut writes).await;
    }

    #[tokio::test]
    async fn requests_made_before_the_connection_opens_become_one() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let first = relay.request(notes_by(&[1]), Default::default());
        let second = relay.request(notes_by(&[1, 2]), Default::default());
        let third = relay.request(notes_by(&[3]), Default::default());
        let (mut writes, _incoming, connection) = session();
        assert!(requested.recv().await.unwrap().send(connection).is_ok());
        let (id, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[1, 2, 3]), "a,b + a,b,c = a,b,c");
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &id), Some(3));
        drop((first, second, third));
    }

    // The debounce is on the tokio test clock: yielding does not advance it, however slow the
    // machine is.
    #[tokio::test(start_paused = true)]
    async fn a_new_subscription_waits_for_its_deadline_before_it_is_written() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let _a = relay.request(notes_by(&[1]), Default::default());
        let_the_relay_task_run().await;
        assert!(writes.try_recv().is_err(), "still inside the debounce");
        let (_, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[1]));
    }

    #[tokio::test]
    async fn a_new_request_sends_only_what_open_ones_do_not_cover() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let x = relay.request(notes_by(&[1, 2]), Default::default());
        let (one, _) = next_req(&mut writes).await;

        // b,c - a,b = [c]; the covering REQ is referenced, not replaced.
        let y = relay.request(notes_by(&[2, 3]), Default::default());
        let (two, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[3]));
        assert_eq!(held_by(&relay, &one), Some(2));
        assert_eq!(held_by(&relay, &two), Some(1));

        // Fully covered: nothing is written, the refcount goes up.
        let z = relay.request(notes_by(&[1]), Default::default());
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(3));
        assert_eq!(held_by(&relay, &two), Some(1));

        drop(x);
        nothing_written(&mut writes).await;
        drop(y);
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Close { subscription_id }) if subscription_id == two
        ));
        assert_eq!(held_by(&relay, &one), Some(1));
        drop(z);
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Close { subscription_id }) if subscription_id == one
        ));
    }

    #[tokio::test]
    async fn a_request_compares_only_with_compatible_open_ones() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let _open = relay.request(notes_by(&[1]), Default::default());
        let (open_id, _) = next_req(&mut writes).await;
        // A narrower window, a limit and an unconstrained author are not covered.
        let windowed = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(key(1))
            .since(fava_primitives::Timestamp::from_secs(5));
        let _since = relay.request(vec![windowed.clone()], Default::default());
        assert_eq!(next_req(&mut writes).await.1, vec![windowed]);
        let limited = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(key(1))
            .limit(20);
        let _limit = relay.request(vec![limited.clone()], Default::default());
        assert_eq!(next_req(&mut writes).await.1, vec![limited]);
        let all_authors = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
        let _any = relay.request(all_authors.clone(), Default::default());
        assert_eq!(next_req(&mut writes).await.1, all_authors);
        assert_eq!(held_by(&relay, &open_id), Some(1));
    }

    #[tokio::test]
    async fn an_exclusive_request_does_not_cover_a_narrower_one() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let _alone = relay.request(
            notes_by(&[1, 2]),
            ReqOptions {
                groupable: false,
                ..ReqOptions::default()
            },
        );
        let (alone_id, _) = next_req(&mut writes).await;
        let _narrower = relay.request(notes_by(&[1]), Default::default());
        let (own_id, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[1]));
        assert_eq!(held_by(&relay, &alone_id), Some(1));
        assert_eq!(held_by(&relay, &own_id), Some(1));
    }

    #[tokio::test]
    async fn a_closed_request_does_not_cover_a_narrower_one() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let wide = relay.request(notes_by(&[1, 2]), Default::default());
        let (wide_id, _) = next_req(&mut writes).await;
        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: wide_id.clone(),
                message: "auth-required".into(),
            }))
            .await
            .unwrap();
        while !matches!(wide.progress().snapshot().state, ReqState::Closed(_)) {
            tokio::task::yield_now().await;
        }
        let _narrower = relay.request(notes_by(&[1]), Default::default());
        let (own_id, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[1]));
        assert_ne!(own_id, wide_id);
        assert_eq!(held_by(&relay, &wide_id), Some(1));
    }

    #[tokio::test]
    async fn the_old_close_goes_out_after_the_replacement_req() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let x = relay.request(notes_by(&[1]), Default::default());
        let (old_id, _) = next_req(&mut writes).await;
        // A window nothing covers: x needs a new subscription and the old one has no holder.
        let windowed = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(key(1))
            .since(fava_primitives::Timestamp::from_secs(5));
        x.set_filters(vec![windowed.clone()]);
        let_the_relay_task_run().await;
        assert!(
            writes.try_recv().is_err(),
            "the CLOSE waits for the replacement REQ"
        );
        let (new_id, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![windowed]);
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id
        ));
        assert_ne!(new_id, old_id);
    }

    #[tokio::test]
    async fn a_late_joiner_that_gains_an_uncovered_value_is_not_told_eose_early() {
        let mut session = held_session().await;
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: session.subscription_id.clone(),
            },
        )
        .await;
        run_next(&session.held).await;
        let (heard, hooks) = listening();
        let notes = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        let metadata = FilterSnapshot::new().kind(KIND_METADATA);
        let late = session.relay.request(vec![notes.clone()], hooks);
        assert!(late.progress().snapshot().eose);
        // Before its settle task runs, the joiner asks for something no open subscription has.
        late.set_filters(vec![notes, metadata]);
        assert!(!late.progress().snapshot().eose);
        run_next(&session.held).await;
        assert!(
            heard.lock().unwrap().is_empty(),
            "eose is false: the new subscription has not answered"
        );
        let ClientMessage::Req {
            subscription_id, ..
        } = session.writes.recv().await.unwrap()
        else {
            panic!("expected the REQ for the new value");
        };
        send_message(&session, RelayMessage::Eose { subscription_id }).await;
        run_next(&session.held).await;
        assert_eq!(*heard.lock().unwrap(), ["eose"]);
    }

    #[tokio::test]
    async fn a_late_joiner_that_narrows_before_it_settles_is_told_eose() {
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
        let late = session.relay.request(notes_by(&[1, 2]), hooks);
        assert!(late.progress().snapshot().eose);
        // Before its settle task runs, the joiner narrows to what the same subscription covers.
        late.set_filters(notes_by(&[1]));
        assert!(late.progress().snapshot().eose);
        run_next(&session.held).await;
        assert_eq!(*heard.lock().unwrap(), ["eose"]);
        assert!(session.held.lock().unwrap().is_empty(), "told once");
    }

    #[tokio::test]
    async fn a_late_joiner_that_joins_another_answered_subscription_is_told_eose_once() {
        let mut session = held_session().await;
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: session.subscription_id.clone(),
            },
        )
        .await;
        run_next(&session.held).await;
        let metadata = FilterSnapshot::new().kind(KIND_METADATA);
        let other = session
            .relay
            .request(vec![metadata.clone()], Default::default());
        let (other_id, _) = next_req(&mut session.writes).await;
        send_message(
            &session,
            RelayMessage::Eose {
                subscription_id: other_id,
            },
        )
        .await;
        run_next(&session.held).await;
        let (heard, hooks) = listening();
        let notes = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        let late = session.relay.request(vec![notes.clone()], hooks);
        // Before its settle task runs, the joiner also takes the other answered subscription.
        late.set_filters(vec![notes, metadata]);
        assert!(late.progress().snapshot().eose);
        run_next(&session.held).await;
        run_next(&session.held).await;
        assert_eq!(*heard.lock().unwrap(), ["eose"]);
        drop(other);
    }

    #[tokio::test]
    async fn a_sent_request_is_never_widened_or_narrowed() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let x = relay.request(notes_by(&[1, 2]), Default::default());
        let (one, _) = next_req(&mut writes).await;
        // A shrinking filter is still covered: nothing is written, nothing is closed.
        x.set_filters(notes_by(&[1]));
        nothing_written(&mut writes).await;
        let listed = relay.subscriptions().snapshot();
        let sent = listed.iter().find(|one_| one_.id == one).unwrap();
        assert_eq!(sent.filters, notes_by(&[1, 2]));
        assert_eq!(sent.holders, 1);
    }

    #[tokio::test]
    async fn set_filters_acquires_before_it_releases() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let x = relay.request(notes_by(&[1, 2]), Default::default());
        let (one, _) = next_req(&mut writes).await;
        x.set_filters(notes_by(&[1, 2, 3]));
        // Only the key nothing covers is written, and the old REQ is not closed.
        let (two, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[3]));
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &two), Some(1));
        drop(x);
        let mut closed = [writes.recv().await, writes.recv().await]
            .into_iter()
            .map(|message| match message {
                Some(ClientMessage::Close { subscription_id }) => subscription_id,
                other => panic!("expected CLOSE, got {other:?}"),
            })
            .collect::<Vec<_>>();
        closed.sort();
        assert_eq!(closed, [one, two]);
    }

    #[tokio::test]
    async fn removing_a_key_writes_nothing_and_a_covering_request_closes_when_it_contributes_nothing()
     {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let keys: Vec<u8> = (1..=5).collect();
        let x = relay.request(notes_by(&keys), Default::default());
        let (one, _) = next_req(&mut writes).await;
        // add c2
        let with_new: Vec<u8> = keys.iter().copied().chain([6]).collect();
        x.set_filters(notes_by(&with_new));
        let (two, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[6]));
        // remove m: fava-1 takes the rest of the list and fava-7 covers [c2] whole (Cover::All
        // after a subtraction), so nothing is written and nothing is closed.
        let without_m: Vec<u8> = with_new.iter().copied().filter(|n| *n != 3).collect();
        x.set_filters(notes_by(&without_m));
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &two), Some(1));
        // remove c2: fava-7 contributes nothing any more.
        let without_new: Vec<u8> = without_m.iter().copied().filter(|n| *n != 6).collect();
        x.set_filters(notes_by(&without_new));
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Close { subscription_id }) if subscription_id == two
        ));
        assert_eq!(held_by(&relay, &one), Some(1));
        nothing_written(&mut writes).await;
    }

    #[tokio::test]
    async fn disjoint_pieces_cover_a_filter_together() {
        let (relay, _keeper, mut writes, _incoming) = open_relay().await;
        let _a = relay.request(notes_by(&[1, 2]), Default::default());
        let (one, _) = next_req(&mut writes).await;
        let _b = relay.request(notes_by(&[3, 4, 5]), Default::default());
        let (two, _) = next_req(&mut writes).await;
        // [1..5] loses [1,2] to the first by values and the second covers the rest whole.
        let c = relay.request(notes_by(&[1, 2, 3, 4, 5]), Default::default());
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(2));
        assert_eq!(held_by(&relay, &two), Some(2));
        drop(c);
        nothing_written(&mut writes).await;
    }

    #[tokio::test]
    async fn a_request_with_two_pieces_has_the_weakest_progress_of_them() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let eoses = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&eoses);
        let _a = relay.request(notes_by(&[1, 2]), Default::default());
        let (one, _) = next_req(&mut writes).await;
        let x = relay.request(
            notes_by(&[2, 3]),
            ReqOptions {
                on_eose: Some(Arc::new(move || {
                    counted.fetch_add(1, Ordering::SeqCst);
                })),
                ..Default::default()
            },
        );
        let (two, _) = next_req(&mut writes).await;
        assert_eq!(x.progress().snapshot().state, ReqState::Active);
        incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: one,
            }))
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert!(!x.progress().snapshot().eose, "one piece has not answered");
        assert_eq!(eoses.load(Ordering::SeqCst), 0);
        incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: two,
            }))
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert!(x.progress().snapshot().eose);
        assert_eq!(eoses.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_covered_request_hears_every_frame_of_the_request_that_covers_it() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let input = EventInput {
            record: Arc::new(|record, then| {
                if let Some(then) = then {
                    then(Some(record.event));
                }
            }),
            settled: Arc::new(|task| task()),
        };
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            input,
        );
        let heard = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&heard);
        let _wide = relay.request(notes_by(&[1, 2]), Default::default());
        let narrow = relay.request(
            notes_by(&[1]),
            ReqOptions {
                on_event_seen: Some(Arc::new(move |_| *counted.lock().unwrap() += 1)),
                ..Default::default()
            },
        );
        let (mut writes, incoming, connection) = session();
        assert!(requested.recv().await.unwrap().send(connection).is_ok());
        let (id, filters) = next_req(&mut writes).await;
        assert_eq!(filters, notes_by(&[1, 2]));
        // An event by the other author arrives on the shared REQ; the narrow one hears it too.
        let other = TestAccount::new("someone-else").note("not yours", 1).await;
        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: id,
                event: other,
            }))
            .await
            .unwrap();
        while *heard.lock().unwrap() == 0 {
            tokio::task::yield_now().await;
        }
        assert_eq!(*heard.lock().unwrap(), 1);
        drop(narrow);
    }

    fn id(n: u8) -> fava_primitives::EventId {
        fava_primitives::EventId::from_byte_array([n; 32])
    }

    /// Notes that tag any of the events numbered `tagged` (`#e`).
    fn notes_tagging(tagged: &[u8]) -> FilterSnapshot {
        FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .events(tagged.iter().map(|n| id(*n)))
    }

    async fn answer_eose(incoming: &mpsc::Sender<Result<RelayMessage, TransportError>>, id: &str) {
        incoming
            .send(Ok(RelayMessage::Eose {
                subscription_id: id.to_owned(),
            }))
            .await
            .unwrap();
    }

    /// Nothing is written once the relay task has run as far as it can.
    async fn idle_without_writes(writes: &mut mpsc::UnboundedReceiver<ClientMessage>) {
        let_the_relay_task_run().await;
        assert!(writes.try_recv().is_err(), "nothing should be written yet");
    }

    /// The next two messages written, which must be `CLOSE`s: their subscription ids, sorted.
    async fn next_two_closes(writes: &mut mpsc::UnboundedReceiver<ClientMessage>) -> Vec<String> {
        let mut closed = vec![next_close(writes).await, next_close(writes).await];
        closed.sort_by_key(|id| parse_id(id));
        closed
    }

    fn subscription(relay: &Relay, id: &str) -> RelaySubscription {
        relay
            .subscriptions()
            .snapshot()
            .iter()
            .find(|one| one.id == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not listed"))
    }

    #[tokio::test]
    async fn values_added_while_open_fold_into_a_new_req_that_closes_the_old_ones() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;

        // d is backfilled by its own REQ, as before.
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[4])]);
        idle_without_writes(&mut writes).await;
        answer_eose(&incoming, &two).await;

        // Its EOSE opens a REQ under a new id for the whole filter, asking for one stored event.
        let (three, filters) = next_req(&mut writes).await;
        assert!(three != one && three != two, "a new id");
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);
        idle_without_writes(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &two), Some(1));
        assert_eq!(held_by(&relay, &three), Some(0));

        // Its EOSE moves the holders to it and closes both old REQs.
        answer_eose(&incoming, &three).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![one, two]);
        let left = subscription(&relay, &three);
        assert_eq!(
            left.filters,
            vec![notes_tagging(&[1, 2, 3, 4])],
            "the kept filter has no wire limit"
        );
        assert_eq!(left.holders, 1);
        assert!(left.progress.eose);
        assert!(list.progress().snapshot().eose);
    }

    #[tokio::test]
    async fn nothing_closes_before_the_new_reqs_eose() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (three, _) = next_req(&mut writes).await;
        // Well past the debounce that every CLOSE waits for.
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &two), Some(1));
        // A Req placed meanwhile is covered by the old REQs, not by the unanswered one.
        let part = relay.request(vec![notes_tagging(&[2, 3])], Default::default());
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(2));
        assert_eq!(held_by(&relay, &three), Some(0));
        // The fold is for `list` alone: `part` stays on the old REQ, which is not closed (A61).
        answer_eose(&incoming, &three).await;
        assert_eq!(next_close(&mut writes).await, two);
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &three), Some(1));
        drop(part);
    }

    #[tokio::test]
    async fn a_fold_never_takes_in_a_req_another_req_holds() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let req1 = relay.request(vec![notes_tagging(&[1])], Default::default());
        let (a, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &a).await;
        // Req2 is covered by `a`.
        let req2 = relay.request(vec![notes_tagging(&[1])], Default::default());
        idle_without_writes(&mut writes).await;
        assert_eq!(held_by(&relay, &a), Some(2));
        // Req1 grows: its backfill `b` is covered for Req3.
        req1.set_filters(vec![notes_tagging(&[1, 2])]);
        let (b, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[2])]);
        let req3 = relay.request(vec![notes_tagging(&[2])], Default::default());
        idle_without_writes(&mut writes).await;
        assert_eq!(held_by(&relay, &b), Some(2));
        answer_eose(&incoming, &b).await;

        // Both of Req1's REQs are shared, so nothing folds: no new REQ, nothing closed.
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &a), Some(2));
        assert_eq!(held_by(&relay, &b), Some(2));
        drop((req1, req2, req3));
    }

    #[tokio::test]
    async fn a_req_batched_with_another_stays_on_their_req_when_the_other_grows() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        // Two Reqs in one debounce window are written as one REQ.
        let req1 = relay.request(vec![notes_tagging(&[1])], Default::default());
        let req2 = relay.request(vec![notes_tagging(&[2])], Default::default());
        let (a, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2])]);
        answer_eose(&incoming, &a).await;
        assert_eq!(held_by(&relay, &a), Some(2));

        req1.set_filters(vec![notes_tagging(&[1, 3])]);
        let (b, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[3])]);
        answer_eose(&incoming, &b).await;
        // `b` stays apart from the shared `a`: no fold, Req2 untouched.
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &a), Some(2));
        assert_eq!(held_by(&relay, &b), Some(1));

        // A later backfill folds with `b`, Req1's own REQ, and never with `a`. The new REQ is
        // Req1's whole filter, 1 included, so nothing it asks for depends on `a` staying open.
        req1.set_filters(vec![notes_tagging(&[1, 3, 5])]);
        let (e, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[5])]);
        answer_eose(&incoming, &e).await;
        let (f, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 3, 5]).limit(1)]);
        answer_eose(&incoming, &f).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![b, e]);
        nothing_written(&mut writes).await;
        assert_eq!(held_by(&relay, &a), Some(2));
        assert_eq!(held_by(&relay, &f), Some(1));
        assert!(req2.progress().snapshot().eose);
        drop((req1, req2));
    }

    #[tokio::test]
    async fn a_fold_writes_what_the_req_asks_for_now_not_the_union_of_its_reqs() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let req = relay.request(vec![notes_tagging(&[1, 2])], Default::default());
        let (a, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &a).await;
        req.set_filters(vec![notes_tagging(&[1, 2, 3])]);
        let (b, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[3])]);
        // 2 is no longer asked for before the backfill answers.
        req.set_filters(vec![notes_tagging(&[1, 3])]);
        answer_eose(&incoming, &b).await;
        let (c, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 3]).limit(1)]);
        answer_eose(&incoming, &c).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
    }

    #[tokio::test]
    async fn a_value_asked_for_again_during_a_fold_keeps_its_req() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let req = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (a, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &a).await;
        // 3 is dropped; `a` still carries it.
        req.set_filters(vec![notes_tagging(&[1, 2])]);
        req.set_filters(vec![notes_tagging(&[1, 2, 4])]);
        let (b, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &b).await;
        let (c, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 4]).limit(1)]);
        // 3 is asked for again before `c` answers: `a` covers it, so nothing is written.
        req.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        idle_without_writes(&mut writes).await;

        // `c` lacks 3: closing `a` on its EOSE would leave 3 on no REQ. The fold is dropped and
        // tried again with what the Req asks for now.
        answer_eose(&incoming, &c).await;
        let (d, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);
        assert_eq!(next_close(&mut writes).await, c);
        assert_eq!(held_by(&relay, &a), Some(1));
        answer_eose(&incoming, &d).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
        assert_eq!(held_by(&relay, &d), Some(1));
    }

    #[tokio::test]
    async fn a_req_whose_filters_join_into_one_folds() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        // A routed Req: one filter per routing pass, each a subset of the next.
        let req = relay.request(vec![notes_tagging(&[1, 2])], Default::default());
        let (a, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &a).await;
        req.set_filters(vec![notes_tagging(&[1, 2]), notes_tagging(&[1, 2, 3])]);
        let (b, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &b).await;
        let (c, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3]).limit(1)]);
        answer_eose(&incoming, &c).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
    }

    #[tokio::test]
    async fn a_req_that_becomes_the_sole_holder_folds_its_reqs() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let req1 = relay.request(vec![notes_tagging(&[1, 2])], Default::default());
        let (a, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &a).await;
        let req2 = relay.request(vec![notes_tagging(&[1])], Default::default());
        req1.set_filters(vec![notes_tagging(&[1, 2, 3])]);
        let (b, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &b).await;
        // `a` is shared with req2: no fold.
        nothing_written(&mut writes).await;
        // req2 lets go: req1 holds two REQs alone, so they fold.
        drop(req2);
        let (c, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3]).limit(1)]);
        answer_eose(&incoming, &c).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
        drop(req1);
    }

    #[tokio::test]
    async fn a_later_addition_still_folds_because_grouping_ignores_the_wire_limit() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (three, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &three).await;
        next_two_closes(&mut writes).await;

        // The folded REQ was written with limit 1, and the next addition folds with it again.
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
        let (four, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[5])]);
        answer_eose(&incoming, &four).await;
        let (five, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4, 5]).limit(1)]);
        answer_eose(&incoming, &five).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![three, four]);
        assert_eq!(held_by(&relay, &five), Some(1));
    }

    #[tokio::test]
    async fn a_closed_new_req_leaves_the_old_ones_serving_and_a_later_addition_tries_again() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (three, _) = next_req(&mut writes).await;
        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: three.clone(),
                message: "error: too many values".to_owned(),
            }))
            .await
            .unwrap();
        // Only the refused REQ is closed; the old ones are neither closed nor folded again now.
        assert_eq!(next_close(&mut writes).await, three);
        idle_without_writes(&mut writes).await;
        let old = subscription(&relay, &one);
        assert_eq!(old.filters, vec![notes_tagging(&[1, 2, 3])]);
        assert_eq!(old.holders, 1);
        assert_eq!(old.progress.state, ReqState::Active);
        assert_eq!(held_by(&relay, &two), Some(1));
        assert!(list.progress().snapshot().eose);

        // The next addition's backfill gets its EOSE and the old ones fold, with it, again.
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
        let (four, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[5])]);
        answer_eose(&incoming, &four).await;
        let (five, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4, 5]).limit(1)]);
        answer_eose(&incoming, &five).await;
        let mut closed = vec![
            next_close(&mut writes).await,
            next_close(&mut writes).await,
            next_close(&mut writes).await,
        ];
        closed.sort_by_key(|id| parse_id(id));
        assert_eq!(closed, vec![one, two, four]);
    }

    #[tokio::test]
    async fn a_refused_fold_is_not_tried_again_on_another_reqs_eose() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (three, _) = next_req(&mut writes).await;
        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: three.clone(),
                message: "error: too many values".to_owned(),
            }))
            .await
            .unwrap();
        assert_eq!(next_close(&mut writes).await, three);

        // Another Req's EOSE does not send `list`'s refused filter again (A60.4).
        let other = relay.request(vec![notes_tagging(&[9])], Default::default());
        let (four, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &four).await;
        idle_without_writes(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &two), Some(1));
        drop((list, other));
    }

    #[tokio::test]
    async fn a_fold_waits_for_every_backfill_of_its_req() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        // A second backfill, written before the first has its EOSE.
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
        let (three, _) = next_req(&mut writes).await;
        // two has no EOSE yet: folding one and three now would write the whole list twice.
        answer_eose(&incoming, &three).await;
        idle_without_writes(&mut writes).await;
        // The last EOSE folds all three into one new REQ.
        answer_eose(&incoming, &two).await;
        let (four, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4, 5]).limit(1)]);
        answer_eose(&incoming, &four).await;
        let mut closed = vec![
            next_close(&mut writes).await,
            next_close(&mut writes).await,
            next_close(&mut writes).await,
        ];
        closed.sort_by_key(|id| parse_id(id));
        assert_eq!(closed, vec![one, two, three]);
        assert_eq!(held_by(&relay, &four), Some(1));
    }

    #[tokio::test]
    async fn a_fold_whose_old_reqs_all_lost_their_holders_is_closed() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (three, _) = next_req(&mut writes).await;
        drop(list);
        let mut closed = vec![
            next_close(&mut writes).await,
            next_close(&mut writes).await,
            next_close(&mut writes).await,
        ];
        closed.sort_by_key(|id| parse_id(id));
        assert_eq!(closed, vec![one, two, three]);
    }

    #[tokio::test]
    async fn no_frame_reuses_the_id_of_an_open_req() {
        let (relay, _keeper, mut writes, incoming) = open_relay().await;
        let mut open = std::collections::BTreeSet::new();
        let mut opened = |id: &str| assert!(open.insert(id.to_owned()), "{id} was written twice");
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (one, _) = next_req(&mut writes).await;
        opened(&one);
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        opened(&two);
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
        let (three, _) = next_req(&mut writes).await;
        opened(&three);
        answer_eose(&incoming, &three).await;
        answer_eose(&incoming, &two).await;
        let (four, _) = next_req(&mut writes).await;
        opened(&four);
        answer_eose(&incoming, &four).await;
        for _ in 0..3 {
            next_close(&mut writes).await;
        }
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5, 6])]);
        let (five, _) = next_req(&mut writes).await;
        opened(&five);
        answer_eose(&incoming, &five).await;
        let (six, _) = next_req(&mut writes).await;
        opened(&six);
        answer_eose(&incoming, &six).await;
        next_two_closes(&mut writes).await;
        // Six distinct ids for six REQs: every fold was a new one.
        assert_eq!(parse_id(&six), Some(parse_id(&one).unwrap() + 5));
    }

    #[tokio::test]
    async fn a_reconnect_drops_an_unfinished_fold_and_folds_again() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
        let (mut writes, incoming, connection) = session();
        assert!(requested.recv().await.unwrap().send(connection).is_ok());
        let (one, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &one).await;
        list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
        let (two, _) = next_req(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (three, filters) = next_req(&mut writes).await;
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);

        // The connection ends before the new REQ's EOSE.
        drop(incoming);
        let (mut writes, incoming, connection) = session();
        assert!(requested.recv().await.unwrap().send(connection).is_ok());
        // Each old REQ is written again with its own filter and no limit; the unfinished fold's
        // REQ is gone, and nothing is closed.
        let mut rewritten = vec![next_req(&mut writes).await, next_req(&mut writes).await];
        rewritten.sort_by_key(|(id, _)| parse_id(id));
        assert_eq!(
            rewritten,
            vec![
                (one.clone(), vec![notes_tagging(&[1, 2, 3])]),
                (two.clone(), vec![notes_tagging(&[4])]),
            ]
        );
        idle_without_writes(&mut writes).await;
        assert_eq!(held_by(&relay, &one), Some(1));
        assert_eq!(held_by(&relay, &two), Some(1));
        assert_eq!(held_by(&relay, &three), None);

        // Once both have their EOSE on the new connection, they fold again, under a new id.
        answer_eose(&incoming, &one).await;
        idle_without_writes(&mut writes).await;
        answer_eose(&incoming, &two).await;
        let (four, filters) = next_req(&mut writes).await;
        assert!(four != three);
        assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);
        answer_eose(&incoming, &four).await;
        assert_eq!(next_two_closes(&mut writes).await, vec![one, two]);
        assert_eq!(held_by(&relay, &four), Some(1));
        assert!(list.progress().snapshot().eose);
    }

    /// The `#e` filters as the relay sees them, with event `n` written as `n`.
    fn show(filters: &[FilterSnapshot]) -> String {
        let text = crate::encode(&ClientMessage::Req {
            subscription_id: "x".to_owned(),
            filters: filters.to_vec(),
        })
        .unwrap();
        let mut text = text
            .strip_prefix("[\"REQ\",\"x\",")
            .and_then(|text| text.strip_suffix(']'))
            .unwrap()
            .to_owned();
        for n in 1..=10u8 {
            text = text.replace(
                &format!("\"{}\"", format!("{n:02x}").repeat(32)),
                &n.to_string(),
            );
        }
        text
    }

    /// The relays are called r1, r2 and r3 in the tables.
    const RELAYS: usize = 3;
    /// What the scenario relays do with the `EOSE` of a `REQ`.
    const ANSWER_ALL: u8 = 0;
    const WITHHOLD_ALL: u8 = 1;
    const WITHHOLD_RELAY3_BACKFILL_4: u8 = 2;

    /// A filter as the table prints it: `"#e":[1,10]`.
    fn filter_text(filters: &[FilterSnapshot]) -> String {
        show(filters)
            .replace(",\"kinds\":[1]", "")
            .replace(['{', '}'], "")
    }

    /// What happened outside `Requests`: the app's actions and the frames on the wire, each with
    /// its place in the order shared with `Requests`' decisions.
    enum Step {
        App {
            sub: &'static str,
            what: String,
            filter: String,
            relays: Vec<usize>,
        },
        Req {
            relay: usize,
            id: String,
            filter: String,
        },
        Close {
            relay: usize,
            id: String,
        },
        Eose {
            relay: usize,
            id: String,
        },
    }

    /// Three relays on the tokio test clock that log every frame written, with the `EOSE` answered
    /// at once unless `mode` says to withhold it.
    struct Scenario {
        start: tokio::time::Instant,
        log: Arc<Mutex<Vec<(u64, u128, Step)>>>,
        /// The subscription each relay's demand stands for.
        names: Mutex<BTreeMap<(usize, u64), &'static str>>,
        /// What each subscription asked for last, to say what an app change added or removed.
        asked: Mutex<BTreeMap<&'static str, Vec<u8>>>,
        mode: Arc<std::sync::atomic::AtomicU8>,
        held: Arc<Mutex<Vec<(usize, String)>>>,
        relays: Vec<Relay>,
        answers: Vec<mpsc::Sender<Result<RelayMessage, TransportError>>>,
        _keepers: Vec<Req>,
    }

    impl Scenario {
        async fn new() -> Self {
            let mut open = Vec::new();
            for _ in 0..RELAYS {
                open.push(open_relay().await);
            }
            // Opening the connections took the keepers' debounce; the clock starts here.
            let start = tokio::time::Instant::now();
            let log: Arc<Mutex<Vec<(u64, u128, Step)>>> = Arc::default();
            let mode = Arc::new(std::sync::atomic::AtomicU8::new(ANSWER_ALL));
            let held: Arc<Mutex<Vec<(usize, String)>>> = Arc::default();
            let (mut relays, mut answers, mut keepers) = (Vec::new(), Vec::new(), Vec::new());
            for (index, (relay, keeper, mut writes, incoming)) in open.into_iter().enumerate() {
                let (log, mode, held) = (Arc::clone(&log), Arc::clone(&mode), Arc::clone(&held));
                let answer = incoming.clone();
                tokio::spawn(async move {
                    while let Some(message) = writes.recv().await {
                        let at = start.elapsed().as_millis();
                        let sequence = crate::requests::trace::next_sequence();
                        match message {
                            ClientMessage::Req {
                                subscription_id,
                                filters,
                            } => {
                                log.lock().unwrap().push((
                                    sequence,
                                    at,
                                    Step::Req {
                                        relay: index,
                                        id: subscription_id.clone(),
                                        filter: filter_text(&filters),
                                    },
                                ));
                                let withheld = match mode.load(Ordering::Relaxed) {
                                    WITHHOLD_ALL => true,
                                    WITHHOLD_RELAY3_BACKFILL_4 => {
                                        index == 2 && filters == vec![notes_tagging(&[4])]
                                    }
                                    _ => false,
                                };
                                if withheld {
                                    held.lock().unwrap().push((index, subscription_id));
                                } else {
                                    log.lock().unwrap().push((
                                        crate::requests::trace::next_sequence(),
                                        at,
                                        Step::Eose {
                                            relay: index,
                                            id: subscription_id.clone(),
                                        },
                                    ));
                                    answer_eose(&answer, &subscription_id).await;
                                }
                            }
                            ClientMessage::Close { subscription_id } => log.lock().unwrap().push((
                                sequence,
                                at,
                                Step::Close {
                                    relay: index,
                                    id: subscription_id,
                                },
                            )),
                            _ => {}
                        }
                    }
                });
                keepers.push(keeper);
                answers.push(incoming);
                relays.push(relay);
            }
            // The keepers' own decisions are not part of the scenario.
            for relay in &relays {
                relay.0.requests.lock().unwrap().trace.clear();
            }
            Self {
                start,
                log,
                names: Mutex::default(),
                asked: Mutex::default(),
                mode,
                held,
                relays,
                answers,
                _keepers: keepers,
            }
        }

        async fn at(&self, ms: u64) {
            tokio::time::sleep_until(self.start + tokio::time::Duration::from_millis(ms)).await;
        }

        /// Answers every withheld `EOSE` now and stops withholding.
        async fn release(&self) {
            self.mode.store(ANSWER_ALL, Ordering::Relaxed);
            let held: Vec<(usize, String)> = self.held.lock().unwrap().drain(..).collect();
            for (index, id) in held {
                self.log.lock().unwrap().push((
                    crate::requests::trace::next_sequence(),
                    self.start.elapsed().as_millis(),
                    Step::Eose {
                        relay: index,
                        id: id.clone(),
                    },
                ));
                answer_eose(&self.answers[index], &id).await;
            }
        }

        /// Records what the app just did to `sub` on `relays`.
        fn app(&self, sub: &'static str, what: String, filter: String, relays: &[usize]) {
            self.log.lock().unwrap().push((
                crate::requests::trace::next_sequence(),
                self.start.elapsed().as_millis(),
                Step::App {
                    sub,
                    what,
                    filter,
                    relays: relays.to_vec(),
                },
            ));
        }

        /// The app starts `sub` on `on`, asking for events tagging `tagged`.
        fn place(&self, reqs: &mut Reqs, sub: &'static str, on: &[usize], tagged: &[u8]) {
            self.app(
                sub,
                "starts a new demand".to_owned(),
                filter_text(&[notes_tagging(tagged)]),
                on,
            );
            self.asked.lock().unwrap().insert(sub, tagged.to_vec());
            for index in on {
                let req =
                    self.relays[*index].request(vec![notes_tagging(tagged)], Default::default());
                self.names.lock().unwrap().insert((*index, req.demand), sub);
                reqs.insert((sub, *index), req);
            }
        }

        /// The app changes `sub` on `on` to ask for events tagging `tagged`.
        fn change(&self, reqs: &Reqs, sub: &'static str, on: &[usize], tagged: &[u8]) {
            let before = self.asked.lock().unwrap().insert(sub, tagged.to_vec());
            let before = before.expect("a placed subscription");
            let list = |values: Vec<&u8>| {
                values
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let added = list(tagged.iter().filter(|v| !before.contains(v)).collect());
            let removed = list(before.iter().filter(|v| !tagged.contains(v)).collect());
            let what = match (added.is_empty(), removed.is_empty()) {
                (false, true) => format!("expands: adds {added}"),
                (true, false) => format!("narrows: removes {removed}"),
                _ => format!("changes: adds {added}, removes {removed}"),
            };
            self.app(sub, what, filter_text(&[notes_tagging(tagged)]), on);
            for index in on {
                reqs[&(sub, *index)].set_filters(vec![notes_tagging(tagged)]);
            }
        }

        /// The app drops `sub`.
        fn drop_sub(&self, reqs: &mut Reqs, sub: &'static str) {
            let on: Vec<usize> = reqs
                .keys()
                .filter(|(name, _)| *name == sub)
                .map(|(_, index)| *index)
                .collect();
            self.app(sub, "drops the demand".to_owned(), String::new(), &on);
            reqs.retain(|(name, _), _| *name != sub);
        }

        /// Every step in the order it happened, as a table: the app's actions, the decisions
        /// `Requests` recorded as it made them, and the frames on the wire. The holders of a
        /// REQ come from the holder changes `Requests` recorded.
        fn report(&self) -> String {
            use crate::requests::trace::{Decision, Why};
            use std::collections::BTreeSet;

            enum Item<'a> {
                Step(&'a Step),
                Decision(usize, &'a Decision),
            }
            let log = self.log.lock().unwrap();
            let names = self.names.lock().unwrap();
            let requests: Vec<_> = self
                .relays
                .iter()
                .map(|relay| relay.0.requests.lock().unwrap())
                .collect();
            let mut items: Vec<(u64, u128, Item)> = log
                .iter()
                .map(|(sequence, ms, step)| (*sequence, *ms, Item::Step(step)))
                .collect();
            for (relay, requests) in requests.iter().enumerate() {
                for entry in &requests.trace {
                    let ms = entry.at.duration_since(self.start).as_millis();
                    items.push((entry.sequence, ms, Item::Decision(relay, &entry.decision)));
                }
            }
            items.sort_by_key(|(sequence, _, _)| *sequence);
            let folds: BTreeSet<(usize, u64)> = items
                .iter()
                .filter_map(|(_, _, item)| match item {
                    Item::Decision(relay, Decision::FoldStarted { id, .. }) => Some((*relay, *id)),
                    _ => None,
                })
                .collect();

            let sub = |relay: usize, demand: u64| names.get(&(relay, demand)).copied();
            let ids = |list: &mut dyn Iterator<Item = u64>| {
                list.map(wire_id).collect::<Vec<_>>().join(", ")
            };
            let relay_names = |relays: &[usize]| {
                relays
                    .iter()
                    .map(|relay| format!("r{}", relay + 1))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let mut holders: BTreeMap<(usize, u64), BTreeSet<&str>> = BTreeMap::new();
            let held_by =
                |holders: &BTreeMap<(usize, u64), BTreeSet<&str>>, relay, id| match holders
                    .get(&(relay, id))
                    .filter(|holders| !holders.is_empty())
                {
                    Some(holders) => format!(
                        "held by {}",
                        holders.iter().copied().collect::<Vec<_>>().join(", ")
                    ),
                    None => "held by nobody".to_owned(),
                };
            let req = |relay: usize, id: u64| format!("r{}: {}", relay + 1, wire_id(id));

            let mut rows: Vec<[String; 6]> = Vec::new();
            for (_, ms, item) in &items {
                let time = format!("t+{ms}");
                let mut row =
                    |actor: &str, id: String, what: String, filter: String, last: String| {
                        rows.push([time.clone(), actor.to_owned(), id, what, filter, last]);
                    };
                match item {
                    Item::Step(Step::App {
                        sub,
                        what,
                        filter,
                        relays,
                    }) => row(
                        "APP",
                        (*sub).to_owned(),
                        what.clone(),
                        filter.clone(),
                        relay_names(relays),
                    ),
                    Item::Step(Step::Req { relay, id, filter }) => {
                        let number = parse_id(id).expect("a minted id");
                        let what = if folds.contains(&(*relay, number)) {
                            "sends REQ (fold)"
                        } else {
                            "sends REQ"
                        };
                        row(
                            "fava-relay",
                            format!("r{}: {id}", relay + 1),
                            what.to_owned(),
                            filter.clone(),
                            held_by(&holders, *relay, number),
                        );
                    }
                    Item::Step(Step::Close { relay, id }) => {
                        let number = parse_id(id).expect("a minted id");
                        row(
                            "fava-relay",
                            format!("r{}: {id}", relay + 1),
                            "sends CLOSE".to_owned(),
                            String::new(),
                            held_by(&holders, *relay, number),
                        );
                    }
                    Item::Step(Step::Eose { relay, id }) => row(
                        &format!("r{}", relay + 1),
                        format!("r{}: {id}", relay + 1),
                        "answers EOSE".to_owned(),
                        String::new(),
                        String::new(),
                    ),
                    Item::Decision(relay, decision) => {
                        let relay = *relay;
                        let at = |id: u64| req(relay, id);
                        match decision {
                            Decision::Opened { demand, id, filter } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        format!("opens {} for {sub}", wire_id(*id)),
                                        filter_text(filter),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::Joined { demand, id, merged } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        format!(
                                            "merges {sub} into {}, which is not written yet",
                                            wire_id(*id)
                                        ),
                                        filter_text(std::slice::from_ref(merged)),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::Covered {
                                demand,
                                id,
                                filter,
                                all,
                            } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    let what = if *all {
                                        format!(
                                            "{} already covers {sub}: nothing sent",
                                            wire_id(*id)
                                        )
                                    } else {
                                        format!(
                                            "{} covers part of {sub}, the rest is still needed",
                                            wire_id(*id)
                                        )
                                    };
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        what,
                                        filter_text(std::slice::from_ref(filter)),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::Held {
                                id,
                                gained,
                                lost,
                                holders: now,
                            } => {
                                let named = |set: &BTreeSet<u64>| -> Vec<&str> {
                                    set.iter().filter_map(|d| sub(relay, *d)).collect()
                                };
                                let (gained, lost) = (named(gained), named(lost));
                                holders.insert((relay, *id), named(now).into_iter().collect());
                                if gained.is_empty() && lost.is_empty() {
                                    continue;
                                }
                                let mut what = Vec::new();
                                if !gained.is_empty() {
                                    what.push(format!("{} gains it", gained.join(", ")));
                                }
                                if !lost.is_empty() {
                                    what.push(format!("{} lets go", lost.join(", ")));
                                }
                                row(
                                    "fava-relay",
                                    at(*id),
                                    what.join("; "),
                                    String::new(),
                                    held_by(&holders, relay, *id),
                                );
                            }
                            Decision::FoldStarted {
                                demand,
                                id,
                                members,
                                filter,
                            } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        format!(
                                            "starts a fold for {sub}: {} is to replace {}",
                                            wire_id(*id),
                                            ids(&mut members.iter().copied())
                                        ),
                                        filter_text(std::slice::from_ref(filter)),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::FoldKept {
                                demand,
                                survivor,
                                dropped,
                            } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    row(
                                        "fava-relay",
                                        at(*survivor),
                                        format!(
                                            "fold for {sub} needs no new REQ: {} is the whole filter, {sub} lets go of {}",
                                            wire_id(*survivor),
                                            ids(&mut dropped.iter().copied())
                                        ),
                                        String::new(),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::FoldCompleted {
                                demand,
                                id,
                                sources,
                            } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        format!(
                                            "fold for {sub} completes: {sub} moves from {} to {}",
                                            ids(&mut sources.iter().copied()),
                                            wire_id(*id)
                                        ),
                                        String::new(),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::FoldAbandoned { demand, id } => {
                                if let Some(sub) = sub(relay, *demand) {
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        format!(
                                            "fold for {sub} moves nothing: {sub} changed meanwhile"
                                        ),
                                        String::new(),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::FoldPutOff { demand, id, why } => {
                                if let Some(name) = sub(relay, *demand) {
                                    let reasons: Vec<String> = why
                                        .iter()
                                        .map(|why| match why {
                                            Why::Backfill(id) => format!(
                                                "{} waits for its EOSE (backfill pending)",
                                                wire_id(*id)
                                            ),
                                            Why::Shared { id, with } => format!(
                                                "{} is shared with {}",
                                                wire_id(*id),
                                                with.iter()
                                                    .filter_map(|other| sub(relay, *other))
                                                    .collect::<Vec<_>>()
                                                    .join(", ")
                                            ),
                                            Why::Running(id) => format!(
                                                "{} is already being replaced by a fold",
                                                wire_id(*id)
                                            ),
                                            Why::Refused(id) => format!(
                                                "the fold REQ for {} was refused: waits for another EOSE",
                                                wire_id(*id)
                                            ),
                                            Why::SeveralFilters(id) => {
                                                format!("{} has several filters", wire_id(*id))
                                            }
                                            Why::Unjoinable => {
                                                "its filters cannot be joined into one".to_owned()
                                            }
                                            Why::Served => {
                                                "its other REQs already serve all it asks for"
                                                    .to_owned()
                                            }
                                        })
                                        .collect();
                                    row(
                                        "fava-relay",
                                        at(*id),
                                        format!("no fold for {name}: {}", reasons.join("; ")),
                                        String::new(),
                                        String::new(),
                                    );
                                }
                            }
                            Decision::FoldRefused { id, sources } => row(
                                "fava-relay",
                                at(*id),
                                format!(
                                    "fold REQ refused: {} keep serving",
                                    ids(&mut sources.iter().copied())
                                ),
                                String::new(),
                                String::new(),
                            ),
                        }
                    }
                }
            }
            let widths: Vec<usize> = (0..5)
                .map(|column| rows.iter().map(|row| row[column].len()).max().unwrap_or(0))
                .collect();
            let mut report = String::new();
            for row in &rows {
                let mut cells: Vec<String> = row
                    .iter()
                    .enumerate()
                    .map(|(column, cell)| match widths.get(column) {
                        Some(width) => format!("{cell:<width$}"),
                        None => cell.clone(),
                    })
                    .collect();
                while cells.last().is_some_and(|cell| cell.trim().is_empty()) {
                    cells.pop();
                }
                report.push_str(cells.join(" | ").trim_end());
                report.push('\n');
            }
            println!("{report}");
            report
        }
    }

    /// Each Req is named by its subscription and the relay index.
    type Reqs = BTreeMap<(&'static str, usize), Req>;

    /// Scenario B: three subscriptions placed, grown, changed and dropped over half a second, with
    /// relay3 answering one backfill late. Time is the tokio test clock, so the milliseconds are
    /// exact.
    #[tokio::test(start_paused = true)]
    async fn three_subscriptions_on_three_relays_over_half_a_second() {
        let scenario = Scenario::new().await;
        let mut reqs: Reqs = BTreeMap::new();

        scenario.at(0).await;
        scenario.place(&mut reqs, "sub1", &[0, 1], &[1, 10]);
        // Inside relay2's debounce window for sub1.
        scenario.at(2).await;
        scenario.place(&mut reqs, "sub2", &[1, 2], &[1, 2]);

        scenario.at(100).await;
        scenario.place(&mut reqs, "sub3", &[0, 1, 2], &[1, 3]);

        // sub3 grows; relay3 answers the [4] backfill late.
        scenario.at(200).await;
        scenario
            .mode
            .store(WITHHOLD_RELAY3_BACKFILL_4, Ordering::Relaxed);
        scenario.change(&reqs, "sub3", &[0, 1, 2], &[1, 3, 4]);

        // sub2 moves to [2,4] while relay3's fold is pending.
        scenario.at(300).await;
        scenario.change(&reqs, "sub2", &[1, 2], &[2, 4]);

        scenario.at(350).await;
        scenario.release().await;

        scenario.at(400).await;
        scenario.change(&reqs, "sub1", &[0, 1], &[10]);

        scenario.at(500).await;
        scenario.drop_sub(&mut reqs, "sub1");
        scenario.at(550).await;

        let report = scenario.report();
        assert_eq!(report, include_str!("../scenarios/b_delayed_backfill.txt"));
    }

    /// Scenario A: close changes on overlapping relay sets, with every `EOSE` answered at once.
    #[tokio::test(start_paused = true)]
    async fn close_changes_on_overlapping_relays_with_instant_eose() {
        let report = scenario_a(ANSWER_ALL).await;
        assert_eq!(report, include_str!("../scenarios/a_instant_eose.txt"));
    }

    /// Scenario A with no `EOSE` until t+100.
    #[tokio::test(start_paused = true)]
    async fn close_changes_on_overlapping_relays_with_no_eose_before_t100() {
        let report = scenario_a(WITHHOLD_ALL).await;
        assert_eq!(report, include_str!("../scenarios/a_late_eose.txt"));
    }

    async fn scenario_a(mode: u8) -> String {
        let scenario = Scenario::new().await;
        scenario.mode.store(mode, Ordering::Relaxed);
        let mut reqs: Reqs = BTreeMap::new();
        scenario.at(0).await;
        scenario.place(&mut reqs, "sub1", &[0, 1], &[1, 10]);
        scenario.at(1).await;
        scenario.place(&mut reqs, "sub2", &[1, 2], &[1, 2]);
        scenario.at(2).await;
        scenario.place(&mut reqs, "sub3", &[0, 1, 2], &[3]);
        scenario.at(10).await;
        scenario.change(&reqs, "sub3", &[0, 1, 2], &[3, 4]);
        scenario.at(11).await;
        scenario.change(&reqs, "sub2", &[1, 2], &[2, 4]);
        scenario.at(15).await;
        scenario.change(&reqs, "sub1", &[0, 1], &[10]);
        scenario.at(20).await;
        scenario.drop_sub(&mut reqs, "sub1");
        scenario.at(30).await;
        if mode == WITHHOLD_ALL {
            scenario.at(100).await;
            scenario.release().await;
            scenario.at(110).await;
        }
        scenario.report()
    }
}
