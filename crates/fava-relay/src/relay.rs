use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use fava_event_model::{EventContinuation, EventInput, EventWithRelays};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, PublicKey, RelayUrl, Signature};
use fava_signer::SignerFuture;
use serde_json::Value as JsonValue;
use tokio::sync::{Notify, oneshot};

use crate::auth::{
    AuthIdentity, AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, build_auth_event, evaluate_policies, is_auth_required,
};
use crate::requests::{DEFAULT_REQ_DEBOUNCE, Late, Requests, parse_id, wire_id};
use crate::{
    ClientMessage, RelayMessage, Transport, TransportConnection, TransportError, TransportSession,
};

/// The relay's own answer to one published event, carried in its `OK`
/// message.
///
/// See [`Relay::builder`]'s example, which awaits a [`SendHandle`] to this value.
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
/// [`Relay::builder`]'s example, which reads `attempts` right after the event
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
    /// Acting identity for NIP-42 authentication if the relay challenges or refuses this request.
    pub auth: Option<AuthIdentity>,
}

/// Hears a verified event that arrived on a subscription.
pub type EventSeenHook = Arc<dyn Fn(&Arc<Event>) + Send + Sync>;

/// Hears the `CLOSED` message of a subscription.
pub type ClosedHook = Arc<dyn Fn(&str) + Send + Sync>;

impl ReqOptions {
    /// Attaches an acting identity for NIP-42 authentication.
    pub fn with_auth(mut self, auth: AuthIdentity) -> Self {
        self.auth = Some(auth);
        self
    }
}

impl Default for ReqOptions {
    fn default() -> Self {
        Self {
            groupable: true,
            on_event_seen: None,
            on_eose: None,
            on_closed: None,
            auth: None,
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

/// NIP-42 authentication state of a single [`Relay`] socket: [`Relay::authentication`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RelayAuthState {
    /// Default on creation and after any transport disconnect.
    #[default]
    Unauthenticated,
    /// The relay challenged this socket; awaiting policy decision.
    Requested,
    /// Signing or awaiting the relay's `OK` for `PublicKey`.
    Authenticating(PublicKey),
    /// This socket authenticated as `PublicKey`.
    Authenticated(PublicKey),
    /// Policy declined, signing failed, or the relay answered `OK false`.
    Rejected(String),
}

/// Whether a single [`Relay`] socket can serve work for an acting account:
/// [`Relay::account_match`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayAccountMatch {
    /// `account` is `Some(x)` and this socket is `Authenticating(x)` or `Authenticated(x)`.
    ExactAccount,
    /// This socket is not attributed to any account and can serve `account`.
    Unattributed,
    /// This socket is attributed to another account (or rejected for `account`).
    Incompatible,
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
/// See [`Relay::builder`]'s example, which sends an event through a real sink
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
    /// [`Relay::builder`]'s example, which reads this right after the event is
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
    /// let relay = Relay::builder(
    ///     url,
    ///     Arc::new(transport),
    ///     fava_event_model::EventInput {
    ///         record: Arc::new(|_, _| {}),
    ///         settled: Arc::new(|task| task()),
    ///     },
    /// )
    /// .build();
    ///
    /// // This `Req` is the *other* demand that keeps the connection open
    /// // long enough, after release below, for the in-flight answer to arrive.
    /// let _kept_open = relay.request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], Default::default());
    ///
    /// let send = relay.send(event.clone(), None);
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
    auth: Option<AuthIdentity>,
    waiting_auth: Option<String>,
}

struct PendingAnswer {
    demand: u64,
    sender: oneshot::Sender<SendOutcome>,
    progress: Value<SendProgress>,
    active: bool,
    reply_on: Option<u64>,
}

#[derive(Default)]
struct AuthTracker {
    challenge: Option<String>,
    phase: InternalAuthPhase,
    declined_anonymous: bool,
    declined_accounts: BTreeSet<PublicKey>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum InternalAuthPhase {
    #[default]
    Idle,
    Deciding {
        for_account: Option<PublicKey>,
    },
    Signing {
        account: PublicKey,
    },
    AwaitingOk {
        event_id: EventId,
        account: PublicKey,
    },
    Authenticated(PublicKey),
    RelayRejected {
        message: String,
    },
}

impl AuthTracker {
    fn reset(&mut self) {
        self.challenge = None;
        self.phase = InternalAuthPhase::Idle;
        self.declined_anonymous = false;
        self.declined_accounts.clear();
    }

    fn can_authenticate(&self, account: Option<PublicKey>) -> bool {
        if matches!(
            self.phase,
            InternalAuthPhase::Authenticated(_) | InternalAuthPhase::RelayRejected { .. }
        ) {
            return false;
        }
        match account {
            Some(pk) => !self.declined_accounts.contains(&pk),
            None => !self.declined_anonymous,
        }
    }
}

const NOT_WAITING: u8 = 0;
const WAITING: u8 = 1;
const FORCED: u8 = 2;

/// The demand-wake signal. Held strongly by `run()` so it can wait for new
/// demand without keeping the much larger `Inner` alive: `Drop for Inner`
/// calls `notify_one`, which stores a permit if `run()` isn't currently
/// waiting, so an idle `run()` exits promptly once the last `Relay` handle
/// is dropped. `run()` is `Wake`'s only consumer, so a single stored permit
/// is always enough.
struct Wake {
    notify: Notify,
    reconnect_now: Notify,
    reconnect_wait: AtomicU8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReconnectWait {
    Elapsed,
    Forced,
    Stopped,
}

struct Inner {
    relay: RelayUrl,
    transport: Arc<dyn Transport>,
    active_transport: Mutex<Option<Arc<dyn TransportConnection>>>,
    input: EventInput,
    auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>,
    auth: Mutex<AuthTracker>,
    pending: Mutex<BTreeMap<EventId, Pending>>,
    requests: Mutex<Requests>,
    next_demand: AtomicU64,
    document: Value<DocumentState>,
    document_requested: AtomicBool,
    document_fetch_order: Mutex<u64>,
    connection: Value<Connection>,
    authentication: Value<RelayAuthState>,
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
/// See [`Relay::builder`]'s example, which constructs one.
#[derive(Clone)]
pub struct Relay(Arc<Inner>);

/// Configuration for a [`Relay`], completed by [`build`](Self::build).
#[must_use = "a relay is not started until `.build()`"]
pub struct RelayBuilder {
    relay: RelayUrl,
    transport: Arc<dyn Transport>,
    input: EventInput,
    req_debounce: Duration,
    auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>,
}

impl RelayBuilder {
    /// Sets how long new relay subscriptions wait for others to join them before they are written,
    /// instead of [`DEFAULT_REQ_DEBOUNCE`]. The first waiting subscription sets the deadline;
    /// later ones do not move it. Zero writes at the next pass of the relay's task; a large value
    /// holds every new subscription that long.
    pub fn req_debounce(mut self, req_debounce: Duration) -> Self {
        self.req_debounce = req_debounce;
        self
    }

    /// Sets the ordered NIP-42 authentication policy chain. Policies evaluate sequentially:
    /// the first `Some(decision)` wins, `None` continues, and reaching the end (including
    /// the default empty chain) declines.
    pub fn auth_policies(
        mut self,
        policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>,
    ) -> Self {
        self.auth_policies = policies.into();
        self
    }

    /// Starts the relay runtime. Must be called from inside a Tokio runtime: it spawns one
    /// background task that drives the relay for as long as any strong handle to its shared state
    /// exists (a `Relay` clone, a retained `Req`, or an unreleased `SendHandle`), and ends on its
    /// own once the last one drops.
    pub fn build(self) -> Relay {
        let wake = Arc::new(Wake {
            notify: Notify::new(),
            reconnect_now: Notify::new(),
            reconnect_wait: AtomicU8::new(NOT_WAITING),
        });
        let relay = Relay(Arc::new(Inner {
            relay: self.relay,
            transport: self.transport,
            active_transport: Mutex::new(None),
            input: self.input,
            auth_policies: self.auth_policies,
            auth: Mutex::new(AuthTracker::default()),
            pending: Mutex::new(BTreeMap::new()),
            requests: Mutex::new(Requests::new(self.req_debounce)),
            next_demand: AtomicU64::new(1),
            document: Value::new(None),
            document_requested: AtomicBool::new(false),
            document_fetch_order: Mutex::new(0),
            connection: Value::new(Connection::Disconnected),
            authentication: Value::new(RelayAuthState::Unauthenticated),
            connect_error: Value::new(None),
            subscriptions: Value::new(Arc::from([])),
            wake: Arc::clone(&wake),
        }));
        tokio::spawn(run(Arc::downgrade(&relay.0), wake));
        relay
    }
}

impl Relay {
    /// Begins configuring a relay runtime for `relay`, talking over `transport`, and
    /// calling `input.record` for every event it accepts, and `input.settled` to apply `EOSE`/`CLOSED`
    /// after the events sent before them. Call [`RelayBuilder::build`] from inside a Tokio
    /// runtime to start it.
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
    /// let relay = Relay::builder(
    ///     url,
    ///     Arc::new(transport),
    ///     fava_event_model::EventInput { record: records, settled: Arc::new(|task| task()) },
    /// )
    /// .build();
    /// let mut connection = relay.connection();
    /// assert_eq!(*connection.snapshot(), fava_relay::Connection::Disconnected);
    ///
    /// let event = TestAccount::new("alice").note("hello", 1).await;
    /// let send = relay.send(event, None);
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
    pub fn builder(
        relay: RelayUrl,
        transport: Arc<dyn Transport>,
        input: EventInput,
    ) -> RelayBuilder {
        RelayBuilder {
            relay,
            transport,
            input,
            req_debounce: DEFAULT_REQ_DEBOUNCE,
            auth_policies: Arc::from([]),
        }
    }

    /// Retains a request to publish `event` (already signed), optionally carrying the acting
    /// `auth` identity for NIP-42 authentication. Returns a [`SendHandle`] at once; two
    /// `send()` calls for the same event share one tracked entry and one wire write, but each
    /// caller's own `SendHandle` keeps an independent [`SendProgress`]. See [`Relay::builder`]'s
    /// example, which sends an event through a real sink and awaits the answer, and
    /// [`SendHandle::release`]'s example, which releases one while another demand keeps the
    /// connection reachable.
    pub fn send(&self, event: Event, auth: Option<AuthIdentity>) -> SendHandle {
        let (answer, receiver) = oneshot::channel();
        let event_id = event.id;
        let demand = self.0.next_demand.fetch_add(1, Ordering::Relaxed);
        let progress = {
            let mut pending = self.0.pending.lock().expect("relay pending lock poisoned");
            let entry = pending.entry(event.id).or_insert_with(|| Pending {
                event,
                answers: Vec::new(),
                sent_on: 0,
                cancelled: false,
                auth: auth.clone(),
                waiting_auth: None,
            });
            entry.cancelled = false;
            if let Some(incoming_auth) = auth {
                match &mut entry.auth {
                    None => entry.auth = Some(incoming_auth),
                    Some(existing)
                        if existing.account == incoming_auth.account
                            && existing.signer.is_none()
                            && incoming_auth.signer.is_some() =>
                    {
                        existing.signer = incoming_auth.signer;
                    }
                    Some(_) => {}
                }
            }
            entry.answers.retain(|answer| !answer.sender.is_closed());
            let progress = Value::new(SendProgress::default());
            entry.answers.push(PendingAnswer {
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
    /// let relay = Relay::builder(
    ///     url,
    ///     Arc::new(transport),
    ///     fava_event_model::EventInput {
    ///         record: Arc::new(|_, _| {}),
    ///         settled: Arc::new(|task| task()),
    ///     },
    /// )
    /// .build();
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

    /// Checks this relay's connection immediately:
    /// - `Connected`: prompts the active transport to run a liveness probe
    ///   ([`TransportConnection::check_liveness`]).
    /// - `Retrying` or post-drop reconnect wait (with active demand): cancels the wait, resets
    ///   consecutive failures to `0`, and dials immediately.
    /// - `Connecting` with an in-flight dial: leaves the bounded dial running undisturbed.
    /// - `Disconnected`: no-op; creates no connection demand.
    pub fn check_connection(&self) {
        let active = self.0.active_transport.lock().unwrap().clone();
        if let Some(transport) = active {
            transport.check_liveness();
            return;
        }
        if self
            .0
            .wake
            .reconnect_wait
            .compare_exchange(WAITING, FORCED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.0.wake.reconnect_now.notify_one();
        }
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
    /// let relay = Relay::builder(
    ///     url.clone(),
    ///     Arc::new(MockTransport::new()),
    ///     fava_event_model::EventInput { record: Arc::new(|_, _| {}), settled: Arc::new(|task| task()) },
    /// )
    /// .build();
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
    /// it opens no connection. See [`Relay::builder`]'s example, which reads this before any demand
    /// exists and after the relay disconnects on its own.
    pub fn connection(&self) -> Live<Connection> {
        self.0.connection.live()
    }

    /// Live NIP-42 authentication state of this single socket.
    /// Starts [`RelayAuthState::Unauthenticated`] and resets to
    /// [`RelayAuthState::Unauthenticated`] on every disconnect. Observing it
    /// opens no connection.
    pub fn authentication(&self) -> Live<RelayAuthState> {
        self.0.authentication.live()
    }

    /// Reports whether this single socket can serve work for `account`.
    pub fn account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch {
        let auth = self.0.auth.lock().expect("relay auth lock poisoned");
        match &auth.phase {
            InternalAuthPhase::Signing { account: pk }
            | InternalAuthPhase::AwaitingOk { account: pk, .. }
            | InternalAuthPhase::Authenticated(pk) => {
                if account == Some(*pk) {
                    RelayAccountMatch::ExactAccount
                } else {
                    RelayAccountMatch::Incompatible
                }
            }
            InternalAuthPhase::RelayRejected { .. } => RelayAccountMatch::Incompatible,
            InternalAuthPhase::Idle | InternalAuthPhase::Deciding { .. } => match account {
                Some(pk) if auth.declined_accounts.contains(&pk) => RelayAccountMatch::Incompatible,
                _ => RelayAccountMatch::Unattributed,
            },
        }
    }

    /// Returns `true` when this relay has no active requests and no pending sends.
    pub fn is_idle(&self) -> bool {
        let no_pending_sends = self
            .0
            .pending
            .lock()
            .expect("relay pending lock poisoned")
            .values()
            .all(|pending| pending.cancelled);
        let no_requests = self
            .0
            .requests
            .lock()
            .expect("relay requests lock poisoned")
            .demands
            .is_empty();
        no_pending_sends && no_requests
    }

    /// Sets this socket's authentication state directly.
    ///
    /// Hidden helper for cross-crate pool tests before NIP-42 wire handling lands.
    #[doc(hidden)]
    pub fn set_authentication_for_test(&self, state: RelayAuthState) {
        {
            let mut auth = self.0.auth.lock().expect("relay auth lock poisoned");
            auth.phase = match &state {
                RelayAuthState::Unauthenticated => InternalAuthPhase::Idle,
                RelayAuthState::Requested => InternalAuthPhase::Deciding { for_account: None },
                RelayAuthState::Authenticating(pk) => InternalAuthPhase::Signing { account: *pk },
                RelayAuthState::Authenticated(pk) => InternalAuthPhase::Authenticated(*pk),
                RelayAuthState::Rejected(message) => InternalAuthPhase::RelayRejected {
                    message: message.clone(),
                },
            };
        }
        set_authentication(&self.0, state);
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
    /// let relay = Relay::builder(
    ///     url,
    ///     Arc::new(transport),
    ///     fava_event_model::EventInput {
    ///         record: Arc::new(|_, _| {}),
    ///         settled: Arc::new(|task| task()),
    ///     },
    /// )
    /// .build();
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
                wake.reconnect_wait.store(WAITING, Ordering::Release);
                set_connection(&strong, Connection::Retrying);
                drop(strong);
                let wait_result =
                    wait_to_reconnect(&inner, &wake, failed_attempt_wait(failures)).await;
                let forced = wake.reconnect_wait.swap(NOT_WAITING, Ordering::AcqRel) == FORCED;
                match wait_result {
                    ReconnectWait::Stopped => return,
                    ReconnectWait::Forced | ReconnectWait::Elapsed => {
                        if forced {
                            failures = 0;
                        }
                    }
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
            let mut in_flight_auth: Option<InFlightAuth> = None;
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
                    auth_step = next_auth_step(&mut in_flight_auth) => {
                        if handle_auth_step(&strong, &writer, auth_step, &mut in_flight_auth)
                            .await
                            .is_err()
                            || !has_session_work(&strong, connection)
                        {
                            break;
                        }
                    },
                    received = incoming.recv() => match received {
                        Some(Ok(message)) => match receive(&strong, message, connection, &mut in_flight_auth) {
                            ReceiveAction::Continue => {}
                            ReceiveAction::WritePending => {
                                if write_pending(&strong, &writer, connection).await.is_err()
                                    || !has_session_work(&strong, connection)
                                {
                                    break;
                                }
                            }
                            ReceiveAction::Disconnect => break,
                        },
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
        writer.close();
        *strong.active_transport.lock().unwrap() = None;
        disconnect_pending(&strong, connection);
        disconnect_requests(&strong);
        strong
            .auth
            .lock()
            .expect("relay auth lock poisoned")
            .reset();
        set_authentication(&strong, RelayAuthState::Unauthenticated);
        // Demand left after the session: the next attempt follows the short wait below.
        let demand = has_demand(&strong);
        if demand {
            wake.reconnect_wait.store(WAITING, Ordering::Release);
            set_connection(&strong, Connection::Connecting);
            drop(strong);
            let wait_result = wait_to_reconnect(&inner, &wake, RECONNECT_AFTER_DROP).await;
            let forced = wake.reconnect_wait.swap(NOT_WAITING, Ordering::AcqRel) == FORCED;
            match wait_result {
                ReconnectWait::Stopped => return,
                ReconnectWait::Forced | ReconnectWait::Elapsed => {
                    if forced {
                        failures = 0;
                    }
                }
            }
        } else {
            set_connection(&strong, Connection::Disconnected);
            drop(strong);
            if wait_to_reconnect(&inner, &wake, RECONNECT_AFTER_DROP).await
                == ReconnectWait::Stopped
            {
                return;
            }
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

/// Publishes `state` unless it is already current, so watchers see only real changes.
fn set_authentication(inner: &Inner, state: RelayAuthState) {
    if *inner.authentication.snapshot() != state {
        let _ = inner.authentication.set(state);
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

/// Sleeps for `wait` without keeping `Inner` alive. Returns [`ReconnectWait::Stopped`] when
/// the last `Relay` handle dropped meanwhile, [`ReconnectWait::Forced`] when
/// [`Relay::check_connection`] cancelled the wait, or [`ReconnectWait::Elapsed`] once `wait`
/// passes. Ordinary demand wake-ups do not cut the wait short.
async fn wait_to_reconnect(
    inner: &Weak<Inner>,
    wake: &Wake,
    wait: std::time::Duration,
) -> ReconnectWait {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        if wake.reconnect_wait.load(Ordering::Acquire) == FORCED {
            return if inner.strong_count() > 0 {
                ReconnectWait::Forced
            } else {
                ReconnectWait::Stopped
            };
        }
        let forced = wake.reconnect_now.notified();
        tokio::pin!(forced);
        forced.as_mut().enable();
        if wake.reconnect_wait.load(Ordering::Acquire) == FORCED {
            return if inner.strong_count() > 0 {
                ReconnectWait::Forced
            } else {
                ReconnectWait::Stopped
            };
        }
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => {
                return if inner.strong_count() > 0 {
                    ReconnectWait::Elapsed
                } else {
                    ReconnectWait::Stopped
                };
            }
            _ = forced => {
                if inner.strong_count() == 0 {
                    return ReconnectWait::Stopped;
                }
                if wake.reconnect_wait.load(Ordering::Acquire) == FORCED {
                    return ReconnectWait::Forced;
                }
            }
            _ = wake.notify.notified() => {
                if inner.strong_count() == 0 {
                    return ReconnectWait::Stopped;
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
            pending.waiting_auth = None;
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
        .filter(|(_, pending)| {
            !pending.cancelled && pending.sent_on != connection && pending.waiting_auth.is_none()
        })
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
                    && request.waiting_auth.is_none()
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

enum InFlightAuth {
    Deciding {
        for_account: Option<PublicKey>,
        challenge: String,
        future: AuthenticationDecisionFuture,
    },
    Signing {
        for_account: Option<PublicKey>,
        account: PublicKey,
        event: Box<Event>,
        future: SignerFuture<Signature>,
    },
}

enum AuthStepOutcome {
    Decided {
        for_account: Option<PublicKey>,
        challenge: String,
        decision: Option<AuthenticationDecision>,
    },
    Signed {
        for_account: Option<PublicKey>,
        account: PublicKey,
        event: Box<Event>,
        result: Result<Signature, fava_signer::SignerError>,
    },
}

async fn next_auth_step(in_flight: &mut Option<InFlightAuth>) -> AuthStepOutcome {
    match in_flight {
        None => std::future::pending().await,
        Some(InFlightAuth::Deciding { future, .. }) => {
            let decision = future.await;
            let Some(InFlightAuth::Deciding {
                for_account,
                challenge,
                ..
            }) = in_flight.take()
            else {
                unreachable!();
            };
            AuthStepOutcome::Decided {
                for_account,
                challenge,
                decision,
            }
        }
        Some(InFlightAuth::Signing { future, .. }) => {
            let result = future.await;
            let Some(InFlightAuth::Signing {
                for_account,
                account,
                event,
                ..
            }) = in_flight.take()
            else {
                unreachable!();
            };
            AuthStepOutcome::Signed {
                for_account,
                account,
                event,
                result,
            }
        }
    }
}

/// Picks the next candidate identity for NIP-42 authentication and starts policy evaluation
/// when this socket is idle and has a challenge.
fn maybe_start_deciding(inner: &Arc<Inner>, in_flight: &mut Option<InFlightAuth>, proactive: bool) {
    if in_flight.is_some() {
        return;
    }
    let (challenge, declined_anonymous, declined_accounts) = {
        let auth = inner.auth.lock().expect("relay auth lock poisoned");
        if auth.phase != InternalAuthPhase::Idle {
            return;
        }
        let Some(challenge) = auth.challenge.clone() else {
            return;
        };
        (
            challenge,
            auth.declined_anonymous,
            auth.declined_accounts.clone(),
        )
    };

    // Priority 1: waiting-auth work (sends or requests) whose account is not already declined.
    let mut waiting_named: Option<AuthIdentity> = None;
    let mut has_waiting_anonymous = false;

    let mut consider_waiting = |identity: Option<AuthIdentity>| match identity {
        Some(id) if !declined_accounts.contains(&id.account) => match &mut waiting_named {
            None => waiting_named = Some(id),
            Some(existing)
                if existing.account == id.account
                    && existing.signer.is_none()
                    && id.signer.is_some() =>
            {
                existing.signer = id.signer;
            }
            Some(_) => {}
        },
        None if !declined_anonymous => {
            has_waiting_anonymous = true;
        }
        _ => {}
    };

    {
        let pending = inner.pending.lock().expect("relay pending lock poisoned");
        for entry in pending.values() {
            if !entry.cancelled && entry.waiting_auth.is_some() {
                consider_waiting(entry.auth.clone());
            }
        }
    }
    {
        let requests = inner.requests.lock().expect("relay requests lock poisoned");
        for identity in requests.waiting_auth_identities() {
            consider_waiting(identity);
        }
    }

    let candidate: Option<Option<AuthIdentity>> = if let Some(named) = waiting_named {
        Some(Some(named))
    } else if has_waiting_anonymous {
        Some(None)
    } else if proactive {
        // Priority 2 (proactive AUTH): single unanimous active identity, else anonymous.
        let mut active_identities = Vec::new();
        {
            let pending = inner.pending.lock().expect("relay pending lock poisoned");
            for entry in pending.values() {
                if !entry.cancelled
                    && let Some(auth) = &entry.auth
                {
                    active_identities.push(auth.clone());
                }
            }
        }
        {
            let requests = inner.requests.lock().expect("relay requests lock poisoned");
            active_identities.extend(requests.active_identities());
        }

        let mut unanimous: Option<AuthIdentity> = None;
        let mut mixed = false;
        for identity in active_identities {
            match &mut unanimous {
                None => unanimous = Some(identity),
                Some(existing) if existing.account == identity.account => {
                    if existing.signer.is_none() && identity.signer.is_some() {
                        existing.signer = identity.signer;
                    }
                }
                Some(_) => {
                    mixed = true;
                    break;
                }
            }
        }
        if mixed {
            (!declined_anonymous).then_some(None)
        } else if let Some(id) = unanimous {
            (!declined_accounts.contains(&id.account)).then_some(Some(id))
        } else {
            (!declined_anonymous).then_some(None)
        }
    } else {
        None
    };

    let Some(chosen) = candidate else {
        return;
    };

    let (for_account, signer) = match chosen {
        Some(identity) => (Some(identity.account), identity.signer),
        None => (None, None),
    };

    {
        let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
        if auth.phase != InternalAuthPhase::Idle || auth.challenge.is_none() {
            return;
        }
        auth.phase = InternalAuthPhase::Deciding { for_account };
    }
    set_authentication(inner, RelayAuthState::Requested);

    let policies = Arc::clone(&inner.auth_policies);
    let auth_challenge = AuthenticationChallenge {
        relay: inner.relay.clone(),
        challenge: challenge.clone(),
        account: for_account,
        signer,
    };
    *in_flight = Some(InFlightAuth::Deciding {
        for_account,
        challenge,
        future: Box::pin(evaluate_policies(policies, auth_challenge)),
    });
}

/// Ends waiting-auth sends and requests matching `account_filter` (`None` matches all,
/// `Some(None)` matches anonymous/mixed, `Some(Some(pk))` matches `pk`).
fn fail_waiting_work(
    inner: &Arc<Inner>,
    account_filter: Option<Option<PublicKey>>,
    override_msg: Option<&str>,
) {
    let refused_sends: Vec<(Vec<PendingAnswer>, String)> = {
        let mut pending = inner.pending.lock().expect("relay pending lock poisoned");
        let matching_ids: Vec<EventId> = pending
            .iter()
            .filter(|(_, entry)| {
                if entry.waiting_auth.is_none() {
                    return false;
                }
                match account_filter {
                    None => true,
                    Some(expected) => entry.auth.as_ref().map(|a| a.account) == expected,
                }
            })
            .map(|(id, _)| *id)
            .collect();
        let mut refused = Vec::with_capacity(matching_ids.len());
        for id in matching_ids {
            if let Some(entry) = pending.remove(&id) {
                let stored = entry.waiting_auth.unwrap_or_default();
                let msg = override_msg.map(str::to_owned).unwrap_or(stored);
                refused.push((entry.answers, msg));
            }
        }
        refused
    };
    for (answers, message) in refused_sends {
        let outcome = SendOutcome::Refused { message };
        for waiter in answers {
            let _ = waiter.sender.send(outcome.clone());
        }
    }

    let closed_hooks = {
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        let (closed_hooks, folded) = requests.fail_waiting_auth(account_filter, override_msg);
        publish_subscriptions(inner, &requests);
        if folded {
            inner.wake.notify.notify_one();
        }
        closed_hooks
    };
    if !closed_hooks.is_empty() {
        (inner.input.settled)(Box::new(move || {
            for (message, hooks) in closed_hooks {
                for hook in hooks.iter().filter_map(|h| h.on_closed.as_ref()) {
                    hook(&message);
                }
            }
        }));
    }
}

async fn handle_auth_step(
    inner: &Arc<Inner>,
    writer: &Arc<dyn TransportConnection>,
    step: AuthStepOutcome,
    in_flight: &mut Option<InFlightAuth>,
) -> Result<(), ()> {
    match step {
        AuthStepOutcome::Decided {
            for_account,
            challenge,
            decision,
        } => match decision {
            Some(AuthenticationDecision::Authenticate { signer }) => {
                let account = signer.public_key();
                let challenge_text = {
                    let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
                    auth.phase = InternalAuthPhase::Signing { account };
                    auth.challenge.clone().unwrap_or(challenge)
                };
                set_authentication(inner, RelayAuthState::Authenticating(account));
                let event = Box::new(build_auth_event(&inner.relay, &challenge_text, account));
                let future = signer.signature(&event);
                *in_flight = Some(InFlightAuth::Signing {
                    for_account,
                    account,
                    event,
                    future,
                });
            }
            Some(AuthenticationDecision::Decline) | None => {
                {
                    let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
                    auth.phase = InternalAuthPhase::Idle;
                    match for_account {
                        Some(account) => {
                            auth.declined_accounts.insert(account);
                        }
                        None => {
                            auth.declined_anonymous = true;
                        }
                    }
                }
                set_authentication(
                    inner,
                    RelayAuthState::Rejected("authentication declined".into()),
                );
                fail_waiting_work(inner, Some(for_account), None);
                maybe_start_deciding(inner, in_flight, false);
            }
        },
        AuthStepOutcome::Signed {
            for_account,
            account,
            mut event,
            result,
        } => match result {
            Ok(signature) => {
                event.sig = Some(signature);
                let event_id = event.id;
                {
                    let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
                    auth.phase = InternalAuthPhase::AwaitingOk { event_id, account };
                }
                writer
                    .write(ClientMessage::Auth(*event))
                    .await
                    .map_err(|_| ())?;
            }
            Err(error) => {
                let reason = error.to_string();
                {
                    let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
                    auth.phase = InternalAuthPhase::Idle;
                    match for_account {
                        Some(acct) => {
                            auth.declined_accounts.insert(acct);
                        }
                        None => {
                            auth.declined_anonymous = true;
                        }
                    }
                    auth.declined_accounts.insert(account);
                }
                set_authentication(inner, RelayAuthState::Rejected(reason));
                fail_waiting_work(inner, Some(for_account), None);
                if for_account != Some(account) {
                    fail_waiting_work(inner, Some(Some(account)), None);
                }
                maybe_start_deciding(inner, in_flight, false);
            }
        },
    }
    Ok(())
}

enum ReceiveAction {
    Continue,
    WritePending,
    Disconnect,
}

fn receive(
    inner: &Arc<Inner>,
    received: RelayMessage,
    connection: u64,
    in_flight_auth: &mut Option<InFlightAuth>,
) -> ReceiveAction {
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
        } => {
            if is_auth_required(&message)
                && let Some(id) = parse_id(&subscription_id)
            {
                let sub_account = inner
                    .requests
                    .lock()
                    .expect("relay requests lock poisoned")
                    .subscription_identity(id)
                    .map(|auth| auth.account);
                let can_auth = inner
                    .auth
                    .lock()
                    .expect("relay auth lock poisoned")
                    .can_authenticate(sub_account);
                if can_auth {
                    let parked = inner
                        .requests
                        .lock()
                        .expect("relay requests lock poisoned")
                        .mark_waiting_auth(id, connection, message.clone());
                    if parked {
                        maybe_start_deciding(inner, in_flight_auth, false);
                        return if has_session_work(inner, connection) {
                            ReceiveAction::Continue
                        } else {
                            ReceiveAction::Disconnect
                        };
                    }
                }
            }
            receive_progress(
                inner,
                subscription_id,
                ReqProgress {
                    state: ReqState::Closed(message),
                    eose: false,
                },
                connection,
            );
        }
        RelayMessage::Ok {
            event_id,
            accepted,
            message,
        } => {
            let auth_match = {
                let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
                match &auth.phase {
                    InternalAuthPhase::AwaitingOk {
                        event_id: auth_id,
                        account,
                    } if *auth_id == event_id => {
                        let account = *account;
                        if accepted {
                            auth.phase = InternalAuthPhase::Authenticated(account);
                            Some(Ok(account))
                        } else {
                            let reason = message.clone().unwrap_or_default();
                            auth.phase = InternalAuthPhase::RelayRejected {
                                message: reason.clone(),
                            };
                            Some(Err(reason))
                        }
                    }
                    _ => None,
                }
            };
            if let Some(auth_result) = auth_match {
                match auth_result {
                    Ok(account) => {
                        set_authentication(inner, RelayAuthState::Authenticated(account));
                        {
                            let mut requests =
                                inner.requests.lock().expect("relay requests lock poisoned");
                            requests.rewrite_all_open();
                            publish_subscriptions(inner, &requests);
                        }
                        {
                            let mut pending =
                                inner.pending.lock().expect("relay pending lock poisoned");
                            for entry in pending.values_mut() {
                                if entry.waiting_auth.take().is_some() {
                                    entry.sent_on = 0;
                                }
                            }
                        }
                        return if has_session_work(inner, connection) {
                            ReceiveAction::WritePending
                        } else {
                            ReceiveAction::Disconnect
                        };
                    }
                    Err(reason) => {
                        set_authentication(inner, RelayAuthState::Rejected(reason.clone()));
                        fail_waiting_work(inner, None, Some(&reason));
                        return if has_session_work(inner, connection) {
                            ReceiveAction::Continue
                        } else {
                            ReceiveAction::Disconnect
                        };
                    }
                }
            }

            let msg = message.unwrap_or_default();
            if !accepted && is_auth_required(&msg) {
                let send_account = inner
                    .pending
                    .lock()
                    .expect("relay pending lock poisoned")
                    .get(&event_id)
                    .map(|pending| pending.auth.as_ref().map(|auth| auth.account));
                if let Some(account) = send_account {
                    let can_auth = inner
                        .auth
                        .lock()
                        .expect("relay auth lock poisoned")
                        .can_authenticate(account);
                    if can_auth {
                        if let Some(pending) = inner
                            .pending
                            .lock()
                            .expect("relay pending lock poisoned")
                            .get_mut(&event_id)
                        {
                            pending.waiting_auth = Some(msg);
                        }
                        maybe_start_deciding(inner, in_flight_auth, false);
                        return if has_session_work(inner, connection) {
                            ReceiveAction::Continue
                        } else {
                            ReceiveAction::Disconnect
                        };
                    }
                }
            }

            let pending = inner
                .pending
                .lock()
                .expect("relay pending lock poisoned")
                .remove(&event_id);
            if let Some(pending) = pending {
                let answer = if accepted {
                    SendOutcome::Accepted { message: msg }
                } else {
                    SendOutcome::Refused { message: msg }
                };
                for waiter in pending.answers {
                    let _ = waiter.sender.send(answer.clone());
                }
                if accepted {
                    emit(inner, pending.event, None);
                }
            }
        }
        RelayMessage::Auth { challenge } => {
            let is_idle = {
                let mut auth = inner.auth.lock().expect("relay auth lock poisoned");
                auth.challenge = Some(challenge);
                auth.phase == InternalAuthPhase::Idle
            };
            if is_idle {
                maybe_start_deciding(inner, in_flight_auth, true);
            }
        }
        RelayMessage::Notice { .. } => {}
    }
    if has_session_work(inner, connection) {
        ReceiveAction::Continue
    } else {
        ReceiveAction::Disconnect
    }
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

    #[test]
    fn failed_attempt_wait_doubles_from_200_ms_and_caps_at_5_min() {
        let ms = |failures| failed_attempt_wait(failures).as_millis();
        assert_eq!([ms(1), ms(2), ms(3), ms(4)], [200, 400, 800, 1600]);
        assert_eq!(ms(11), 204_800);
        assert_eq!(ms(12), 300_000);
        assert_eq!(ms(u32::MAX), 300_000);
    }
}
