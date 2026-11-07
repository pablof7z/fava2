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
/// See [`Relay::nip11`]'s example, which reads one a relay serves.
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
    /// use fava_relay::{ClientMessage, Relay, RelayMessage, SendOutcome};
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};
    /// use fava_transport_mock::MockTransport;
    ///
    /// let event = TestAccount::new("alice").note("progress across a reconnect", 1).await;
    /// let url = "wss://relay.example".parse::<RelayUrl>().unwrap();
    /// let transport = MockTransport::new();
    /// let mock = transport.relay(&url);
    /// mock.stepped(true);
    /// let relay = Relay::new(
    ///     url,
    ///     Arc::new(transport),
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
    /// mock.next_connect().await.accept();
    /// // The `REQ` and the `EVENT` are written in either order.
    /// let written = [mock.next_write().await.finish(), mock.next_write().await.finish()];
    /// assert!(written.iter().any(|message| matches!(message, ClientMessage::Event(written) if written.id == event.id)));
    /// assert_eq!(send.progress().snapshot().attempts, 1);
    ///
    /// // Ending this connection leaves the `Req`'s demand in place, so the
    /// // relay reconnects and rewrites the still unanswered event.
    /// mock.disconnect();
    /// mock.next_connect().await.accept();
    /// let written = [mock.next_write().await.finish(), mock.next_write().await.finish()];
    /// assert!(written.iter().any(|message| matches!(message, ClientMessage::Event(written) if written.id == event.id)));
    /// assert_eq!(send.progress().snapshot().attempts, 2);
    /// // The event counts as written once the relay has run on from its write.
    /// for _ in 0..10 {
    ///     tokio::task::yield_now().await;
    /// }
    ///
    /// // Releasing stops further rewrites of this handle's demand, but
    /// // `_kept_open` keeps this connection alive, so the in-flight answer
    /// // still arrives.
    /// let reply = send.release();
    /// mock.reply(RelayMessage::Ok {
    ///     event_id: event.id,
    ///     accepted: true,
    ///     message: Some("stored".into()),
    /// }).await;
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
    /// use fava_relay::{Relay, SendOutcome};
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::RelayUrl;
    /// use fava_transport_mock::MockTransport;
    /// use tokio::sync::mpsc;
    ///
    /// // A stepped relay answers nothing itself: the example accepts each
    /// // connection, takes each message written and plays the relay's replies.
    /// let url = "wss://relay.example".parse::<RelayUrl>().unwrap();
    /// let transport = MockTransport::new();
    /// let mock = transport.relay(&url);
    /// mock.stepped(true);
    ///
    /// // A real sink: forward every accepted record instead of discarding it,
    /// // the way `fava`'s own assembly does.
    /// let (sunk, mut arrived) = mpsc::unbounded_channel::<fava_event_model::EventWithRelays>();
    /// let records: fava_event_model::EventRecorder = Arc::new(move |record, _| {
    ///     let _ = sunk.send(record);
    /// });
    /// let relay = Relay::new(
    ///     url,
    ///     Arc::new(transport),
    ///     fava_event_model::EventInput { record: records, settled: Arc::new(|task| task()) },
    /// );
    /// let mut connection = relay.connection();
    /// assert_eq!(*connection.snapshot(), fava_relay::Connection::Disconnected);
    ///
    /// let event = TestAccount::new("alice").note("hello", 1).await;
    /// let send = relay.send(event);
    ///
    /// // Accept the connection the relay opened because `send` gave it demand.
    /// mock.next_connect().await.accept();
    ///
    /// let sent_id = match mock.next_write().await.finish() {
    ///     fava_relay::ClientMessage::Event(written) => written.id,
    ///     other => panic!("expected EVENT, got {other:?}"),
    /// };
    /// while *connection.snapshot() != fava_relay::Connection::Connected {
    ///     connection.changed().await.unwrap();
    /// }
    /// assert_eq!(send.progress().snapshot().attempts, 1);
    ///
    /// // The transport decodes the relay's answer and hands it to the relay;
    /// // here the example plays the relay's part directly.
    /// mock.reply(fava_relay::RelayMessage::Ok {
    ///     event_id: sent_id,
    ///     accepted: true,
    ///     message: Some("stored".into()),
    /// }).await;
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
    /// use fava_relay::{ClientMessage, Relay, ReqState};
    /// use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
    /// use fava_transport_mock::MockTransport;
    ///
    /// let url = "wss://relay.example".parse::<RelayUrl>().unwrap();
    /// let transport = MockTransport::new();
    /// let mock = transport.relay(&url);
    /// mock.stepped(true);
    /// let relay = Relay::new(
    ///     url,
    ///     Arc::new(transport),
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
    /// mock.next_connect().await.accept();
    /// let subscription_id = match mock.next_write().await.finish() {
    ///     ClientMessage::Req { subscription_id, .. } => subscription_id,
    ///     other => panic!("expected REQ, got {other:?}"),
    /// };
    /// // The REQ counts as written once the relay has run on from its write.
    /// for _ in 0..10 {
    ///     tokio::task::yield_now().await;
    /// }
    /// assert_eq!(first.progress().snapshot().state, ReqState::Active);
    ///
    /// // A second `Req` with the *same* filters joins the subscription
    /// // already on the wire: no new REQ is written for it.
    /// let second = relay.request(notes.clone(), Default::default());
    /// assert_eq!(second.progress().snapshot().state, ReqState::Active);
    ///
    /// mock.reply(fava_relay::RelayMessage::Eose { subscription_id: subscription_id.clone() }).await;
    /// let mut first_progress = first.progress();
    /// while !first_progress.snapshot().eose {
    ///     first_progress.changed().await.unwrap();
    /// }
    ///
    /// // Refiltering `first` moves its demand to a new subscription;
    /// // `second` alone still holds the old one, so it is not closed by this.
    /// first.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
    /// let new_subscription_id = match mock.next_write().await.finish() {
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
    ///     mock.next_write().await.finish(),
    ///     ClientMessage::Close { subscription_id: closed } if closed == subscription_id
    /// ));
    /// // `first` was the refiltered subscription's only holder: dropping it closes that one.
    /// drop(first);
    /// assert!(matches!(
    ///     mock.next_write().await.finish(),
    ///     ClientMessage::Close { subscription_id: closed } if closed == new_subscription_id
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
    /// # use fava_relay::Relay;
    /// # use fava_primitives::RelayUrl;
    /// # use fava_transport_mock::MockTransport;
    /// # use std::sync::Arc;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// let url = "wss://relay.example".parse::<RelayUrl>().unwrap();
    /// let relay = Relay::new(
    /// url.clone(),
    /// Arc::new(MockTransport::new()),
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
    /// use fava_relay::Relay;
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::RelayUrl;
    /// use fava_transport_mock::MockTransport;
    ///
    /// let self_key = TestAccount::new("relay").public_key();
    /// let url = "wss://relay.example".parse::<RelayUrl>().unwrap();
    /// let transport = MockTransport::new();
    /// transport
    ///     .relay(&url)
    ///     .document(serde_json::json!({ "name": "fixture relay", "self": self_key.to_hex() }));
    ///
    /// let relay = Relay::new(
    ///     url,
    ///     Arc::new(transport),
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
    use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE};
    use tokio::sync::mpsc;

    // These tests reach into `Relay`'s private state (`run`, `failed_attempt_wait`, the request
    // trace), so they cannot live in `tests/relay.rs`, which drives `fava-relay` through
    // `fava-transport-mock`. A unit test cannot use the mock: it depends on the library built
    // without `cfg(test)`, whose `Transport` is another type. They keep this one stand-in.
    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    struct TestWriter(mpsc::UnboundedSender<ClientMessage>);

    impl TransportConnection for TestWriter {
        fn close(&self) {}
        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(message);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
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

    fn discarded_records() -> EventInput {
        EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        }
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

    #[test]
    fn failed_attempt_wait_doubles_from_200_ms_and_caps_at_5_min() {
        let ms = |failures| failed_attempt_wait(failures).as_millis();
        assert_eq!([ms(1), ms(2), ms(3), ms(4)], [200, 400, 800, 1600]);
        assert_eq!(ms(11), 204_800);
        assert_eq!(ms(12), 300_000);
        assert_eq!(ms(u32::MAX), 300_000);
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
