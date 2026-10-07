//! One relay: its connections while something needs them, and what it said.
//!
//! A [`Relay`] handle is a stable, non-demanding identity. An explicit
//! [`RelayConnection`], or every REQ, count, send and notice stream made from
//! the relay, keeps it connected. A connection actor writes what the
//! relay should be told and routes what it answers. Each relay subscription
//! has an ordered pipeline that hands each event to `Events::accept` and hands
//! on `EOSE` only after the events before it. Readers are the `Req` streams,
//! which yield no events; several readers can hold one relay subscription.
//!
//! This module holds the public handles and the state every part shares.
//! The parts are submodules, each an `impl Shared` for its concern:
//! `connection` (the actor, backoff, readiness, frame routing), `sharing`
//! (readers, relay subscriptions and their pipelines), `cover` (filter
//! coverage rules), `sends` (counts and sends), `auth` (NIP-42) and
//! `document` (NIP-11).

mod auth;
mod connection;
mod cover;
mod document;
mod sends;
mod sharing;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use fava_events::{AcceptError, Events, Source};
use fava_live::{Live, Value};
use futures_util::Stream;
use nostr::prelude::{Event, EventId, Filter, PublicKey, RelayUrl};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_util::task::TaskTracker;

use crate::context::{
    Authentication, AuthenticationPolicy, AuthenticationSigner, Decline, DocumentSlot,
    DocumentState, NoSigner,
};
use crate::transport::{BoxFuture, Transport};
use crate::wire::OutboundFrame;

const REQ_DEBOUNCE: Duration = Duration::from_millis(5);
/// How long a send or count waits for the relay's answer before it is written again.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const MAX_BATCH: usize = 30;

/// Where a REQ is: not yet sent, sent, or closed by the relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReqPhase {
    /// A held relay subscription is not written on the relay's current open
    /// connection: the relay is not connected, the pending deadline has not
    /// passed, or the connection dropped and the REQ has not been written
    /// again.
    Pending,
    /// Every held relay subscription is written on the relay's current open
    /// connection.
    Active,
    /// The relay closed a held relay subscription with this message.
    /// Terminal: the state never changes again and the REQ holds nothing
    /// further.
    Closed(String),
}

/// A REQ's current execution state, computed and owned by the relay from the
/// relay subscriptions it holds and the connection they are written on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReqState {
    pub phase: ReqPhase,
    /// Every held relay subscription has sent `EOSE` on the relay's current
    /// open connection. False when the phase is not `Active`.
    pub eosed: bool,
}

impl ReqState {
    fn new(phase: ReqPhase) -> Self {
        Self {
            phase,
            eosed: false,
        }
    }
}

/// A relay's NIP-45 answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub count: u64,
    pub approximate: bool,
}

/// A relay's `OK` answer to an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    Accepted { message: String },
    Refused { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Conn {
    /// The relay's connection: REQs, counts, notices and sends.
    Main,
    /// A connection that authenticates as one author, for that author's sends
    /// the relay would not take on the main connection.
    Author(PublicKey),
}

enum Auth {
    None,
    Running,
    Sent(EventId, PublicKey),
    Done(PublicKey),
    Failed,
}

struct ConnState {
    wake: Arc<Notify>,
    ready: bool,
    attempt: u64,
    challenge: Option<String>,
    auth: Auth,
    /// The account a running or sent AUTH must be, if one was required.
    required: Option<PublicKey>,
    /// The policy declined to authenticate without a required account on
    /// this connection; it is not asked that again until a new connection.
    declined: bool,
    outbound: VecDeque<OutboundFrame>,
}

impl ConnState {
    fn new() -> Self {
        Self {
            wake: Arc::new(Notify::new()),
            ready: false,
            attempt: 0,
            challenge: None,
            auth: Auth::None,
            required: None,
            declined: false,
            outbound: VecDeque::new(),
        }
    }

    fn queue(&mut self, frame: OutboundFrame) {
        if self.ready {
            self.outbound.push_back(frame);
            self.wake.notify_one();
        }
    }

    /// Whether an `auth-required:` answer can be met by authenticating.
    fn can_authenticate(&self) -> bool {
        match self.auth {
            Auth::Running | Auth::Sent(..) => true,
            Auth::None => self.challenge.is_some() && !self.declined,
            Auth::Done(_) | Auth::Failed => false,
        }
    }
}

enum PipelineItem {
    Event(Event),
    Eose,
    Closed(String),
}

struct Subscription {
    /// The filters are mutable only while the subscription is pending.
    filters: Vec<Filter>,
    readers: BTreeSet<u64>,
    eosed: bool,
    awaiting_auth: Option<String>,
    /// `None` until the REQ has been written.
    pipeline: Option<mpsc::UnboundedSender<(u64, PipelineItem)>>,
}

struct Reader {
    holds: BTreeSet<u64>,
    state: Value<ReqState>,
}

struct SendOp {
    conn: Conn,
    event: Event,
    deadline: Option<Instant>,
    awaiting_auth: Option<String>,
    answer: Option<oneshot::Sender<Sent>>,
}

struct CountOp {
    filters: Vec<Filter>,
    deadline: Option<Instant>,
    awaiting_auth: Option<String>,
    answer: Option<oneshot::Sender<Result<Count, String>>>,
}

#[derive(Default)]
struct State {
    next: u64,
    subscriptions: BTreeMap<u64, Subscription>,
    readers: BTreeMap<u64, Reader>,
    sends: BTreeMap<u64, SendOp>,
    counts: BTreeMap<u64, CountOp>,
    notices: Vec<mpsc::UnboundedSender<String>>,
    conns: BTreeMap<Conn, ConnState>,
    /// Authors whose AUTH the policy declined or that could not be signed on
    /// the relay's current connection: their sends are refused, not retried
    /// on another connection.
    declined_authors: BTreeSet<PublicKey>,
    flush_at: Option<Instant>,
}

impl State {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn main(&mut self) -> &mut ConnState {
        self.conns
            .get_mut(&Conn::Main)
            .expect("main connection state")
    }
}

struct Shared {
    url: RelayUrl,
    required_account: Option<PublicKey>,
    transport: Arc<dyn Transport>,
    events: Mutex<Option<Events>>,
    authentication: Mutex<Option<Arc<Authentication>>>,
    tasks: TaskTracker,
    stopped: AtomicBool,
    stop: watch::Sender<bool>,
    document: Arc<DocumentSlot>,
    state: Mutex<State>,
    connected: Value<bool>,
    /// Events this relay sent whose id or signature failed verification.
    /// The mutex serializes increments and publication of the live total.
    invalid_events: Value<u64>,
    invalid_events_total: Mutex<u64>,
    demands: AtomicUsize,
    main_running: AtomicBool,
}

impl Shared {
    fn is_shutdown(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn shutdown(self: &Arc<Self>) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.stopped.store(true, Ordering::Release);
        self.stop.send_replace(true);
        self.events.lock().expect("relay events poisoned").take();
        self.authentication
            .lock()
            .expect("relay authentication poisoned")
            .take();
        self.connected.close();
        self.invalid_events.close();
        self.document.value.close();
        self.tasks.close();
        let tasks = self.tasks.clone();
        async move { tasks.wait().await }
    }

    fn accept(self: &Arc<Self>, events: Vec<Event>) -> BoxFuture<()> {
        let owner = self.events.lock().expect("relay events poisoned").clone();
        if self.is_shutdown() || owner.is_none() {
            return Box::pin(async {});
        }
        let owner = owner.expect("checked event owner");
        let source = Source::Relay(self.url.clone());
        let shared = Arc::clone(self);
        let accepted = self.tasks.spawn_blocking(move || {
            let invalid_events = owner
                .accept(events, source)
                .iter()
                .filter(|result| {
                    matches!(result, Err(AcceptError::BadId | AcceptError::BadSignature))
                })
                .count() as u64;
            if invalid_events > 0 {
                let mut total = shared
                    .invalid_events_total
                    .lock()
                    .expect("relay invalid events poisoned");
                *total += invalid_events;
                let _ = shared.invalid_events.set(*total);
            }
        });
        Box::pin(async move {
            let _ = accepted.await;
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("relay state poisoned")
    }
}

/// One stable relay identity. Holding or observing it creates no connection
/// demand; use [`Relay::connect`] or start an operation to demand a connection.
#[derive(Clone)]
pub struct Relay {
    inner: Arc<Shared>,
}

struct Demand {
    shared: Arc<Shared>,
}

impl Demand {
    fn new(shared: Arc<Shared>) -> Self {
        if shared.demands.fetch_add(1, Ordering::AcqRel) == 0 {
            shared.ensure_main();
        }
        Self { shared }
    }
}

impl Drop for Demand {
    fn drop(&mut self) {
        if self.shared.demands.fetch_sub(1, Ordering::AcqRel) == 1 {
            let state = self.shared.lock();
            for conn in state.conns.values() {
                conn.wake.notify_one();
            }
        }
    }
}

/// Explicit demand for this relay's WebSocket connection.
pub struct RelayConnection {
    _demand: Demand,
}

fn sub_id(id: u64) -> String {
    format!("fava-{id}")
}

fn count_id(id: u64) -> String {
    format!("fava-count-{id}")
}

enum Id {
    Subscription(u64),
    Count(u64),
}

fn parse_sub(subscription: &str) -> Option<Id> {
    if let Some(id) = subscription.strip_prefix("fava-count-") {
        id.parse().ok().map(Id::Count)
    } else {
        subscription
            .strip_prefix("fava-")?
            .parse()
            .ok()
            .map(Id::Subscription)
    }
}

impl Relay {
    /// Creates a stable relay identity with no initial WebSocket demand.
    pub fn new(url: RelayUrl, transport: Arc<dyn Transport>, events: Events) -> Relay {
        Self::build(
            url,
            transport,
            events,
            Arc::new(Decline),
            Arc::new(NoSigner),
        )
    }

    /// Creates a stable relay identity with NIP-42 authentication support and
    /// no initial WebSocket demand.
    pub fn with_authentication(
        url: RelayUrl,
        transport: Arc<dyn Transport>,
        events: Events,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
    ) -> Relay {
        Self::build(url, transport, events, policy, signer)
    }

    fn build(
        url: RelayUrl,
        transport: Arc<dyn Transport>,
        events: Events,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
    ) -> Relay {
        let mut state = State::default();
        state.conns.insert(Conn::Main, ConnState::new());
        let shared = Arc::new(Shared {
            url,
            required_account: None,
            transport,
            events: Mutex::new(Some(events)),
            authentication: Mutex::new(Some(Arc::new(Authentication { policy, signer }))),
            tasks: TaskTracker::new(),
            stopped: AtomicBool::new(false),
            stop: watch::channel(false).0,
            document: Arc::new(DocumentSlot {
                value: Value::new(None),
                requested: AtomicBool::new(false),
                connections: std::sync::atomic::AtomicU64::new(0),
            }),
            state: Mutex::new(state),
            connected: Value::new(false),
            invalid_events: Value::new(0),
            invalid_events_total: Mutex::new(0),
            demands: AtomicUsize::new(0),
            main_running: AtomicBool::new(false),
        });
        Relay { inner: shared }
    }

    /// Fixes the account required by read authentication on this relay handle.
    pub fn requiring_account(mut self, account: PublicKey) -> Self {
        Arc::get_mut(&mut self.inner)
            .expect("required account must be set before a Relay is shared")
            .required_account = Some(account);
        self
    }

    fn shared(&self) -> &Arc<Shared> {
        &self.inner
    }

    pub fn url(&self) -> &RelayUrl {
        &self.shared().url
    }

    /// Events this relay sent whose id or signature failed verification.
    /// The relay stays connected; the app decides how to respond.
    pub fn invalid_events(&self) -> Live<u64> {
        self.shared().invalid_events.live()
    }

    /// Demands this relay's WebSocket connection until the returned handle is
    /// dropped. The stable [`Relay`] itself remains non-demanding.
    pub fn connect(&self) -> RelayConnection {
        RelayConnection {
            _demand: Demand::new(Arc::clone(self.shared())),
        }
    }

    /// True while the relay's connection is open.
    pub fn connected(&self) -> Live<bool> {
        self.shared().connected.live()
    }

    /// Makes a REQ for these filters. Its current execution state is
    /// readable from [`Req::state`].
    pub fn req(&self, filters: impl IntoIterator<Item = Filter>) -> Req {
        let demand = Demand::new(Arc::clone(self.shared()));
        let filters: Vec<Filter> = filters.into_iter().collect();
        let shared = self.shared();
        let (reader, state) = shared.add_reader(filters);
        Req {
            shared: Arc::clone(self.shared()),
            demand: Some(demand),
            reader,
            state,
        }
    }

    /// Asks the relay for a NIP-45 count.
    pub fn count(
        &self,
        filters: impl IntoIterator<Item = Filter>,
    ) -> impl Future<Output = Result<Count, String>> + Send + 'static {
        let demand = Demand::new(Arc::clone(self.shared()));
        let (answer, receiver) = oneshot::channel();
        let id = self
            .shared()
            .add_count(filters.into_iter().collect(), answer);
        let guard = Operation {
            shared: Arc::clone(self.shared()),
            _demand: demand,
            id,
            count: true,
        };
        async move {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("fava shut down".into()));
            drop(guard);
            result
        }
    }

    /// Sends an event; settles only when the relay answers `OK`. Gives `None`
    /// only if fava shuts down first.
    pub fn send(&self, event: Event) -> impl Future<Output = Option<Sent>> + Send + 'static {
        let demand = Demand::new(Arc::clone(self.shared()));
        let (answer, receiver) = oneshot::channel();
        let id = self.shared().add_send(event, answer);
        let guard = Operation {
            shared: Arc::clone(self.shared()),
            _demand: demand,
            id,
            count: false,
        };
        async move {
            let result = receiver.await.ok();
            drop(guard);
            result
        }
    }

    /// The relay's NIP-11 document: nothing while first fetched, then the
    /// document or why it could not be fetched. Fetched again when the relay
    /// connects anew. Holding it does not keep the relay connected.
    pub fn nip11(&self) -> Live<DocumentState> {
        self.shared().document()
    }

    /// Streams the text of each `NOTICE` the relay sends from now on.
    pub fn notices(&self) -> Notices {
        let demand = Demand::new(Arc::clone(self.shared()));
        let (sender, items) = mpsc::unbounded_channel();
        self.shared().lock().notices.push(sender);
        Notices {
            _demand: demand,
            items,
        }
    }

    /// Stops this relay and waits for its connection, document, and pipeline
    /// tasks to finish.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.shared().shutdown()
    }

    pub fn is_shutdown(&self) -> bool {
        self.shared().is_shutdown()
    }
}

/// Removes an unfinished send or count when its future is dropped.
struct Operation {
    shared: Arc<Shared>,
    _demand: Demand,
    id: u64,
    count: bool,
}

impl Drop for Operation {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        if self.count {
            state.counts.remove(&self.id);
        } else {
            state.sends.remove(&self.id);
        }
    }
}

/// One REQ: the relay's answer readable as [`Req::state`], events handed to
/// the app's event owner directly.
pub struct Req {
    shared: Arc<Shared>,
    demand: Option<Demand>,
    reader: u64,
    state: Value<ReqState>,
}

impl Req {
    /// This REQ's current execution state: a live value, readable at any
    /// moment, that wakes its readers on every change. Closes when the `Req`
    /// is dropped or the relay shuts down.
    pub fn state(&self) -> Live<ReqState> {
        self.state.live()
    }
}

impl Drop for Req {
    fn drop(&mut self) {
        // Release connection demand before queuing a best-effort CLOSE. If
        // this was the final demand, teardown must not wait for that write.
        drop(self.demand.take());
        self.shared.remove_reader(self.reader);
    }
}

/// The relay's `NOTICE` messages.
pub struct Notices {
    _demand: Demand,
    items: mpsc::UnboundedReceiver<String>,
}

impl Notices {
    pub async fn next(&mut self) -> Option<String> {
        self.items.recv().await
    }
}

impl Stream for Notices {
    type Item = String;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut TaskContext<'_>) -> Poll<Option<String>> {
        self.items.poll_recv(context)
    }
}
