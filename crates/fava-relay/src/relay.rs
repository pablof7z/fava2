//! One relay: its connections while something needs them, and what it said.
//!
//! A [`Relay`] handle is a stable, non-demanding identity. An explicit
//! [`RelayConnection`], or every REQ, count, send and notice stream made from
//! the relay, keeps it connected. A connection actor writes what the
//! relay should be told and routes what it answers. Each relay subscription
//! has an ordered pipeline that stores each event in the cache and hands on
//! `EOSE` only after the events before it. Readers are the `Req` streams;
//! several readers can hold one relay subscription.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use fava_events::{Events, Source};
use fava_live::{Live, Notification, Value};
use futures_util::Stream;
use nostr::prelude::{Event, EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_util::task::TaskTracker;

use crate::context::{
    Authentication, AuthenticationChallenge, AuthenticationDecision, AuthenticationPolicy,
    AuthenticationSigner, Decline, DocumentSlot, DocumentState, NoSigner, RelayDocument,
};
use crate::transport::{BoxFuture, DocumentResult, Transport, TransportSession};
use crate::wire::{InboundFrame, OutboundFrame};

const REQ_DEBOUNCE: Duration = Duration::from_millis(5);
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

/// The state a reader holding these relay subscriptions is in now, from the
/// weakest of its held relay subscriptions: `Pending` if any is not written
/// on the relay's current connection, else `Active`, with `eosed` set only
/// once every one of them has sent `EOSE`.
fn reader_state(
    subscriptions: &BTreeMap<u64, Subscription>,
    main_ready: bool,
    holds: &BTreeSet<u64>,
) -> ReqState {
    if !main_ready || holds.iter().any(|id| subscriptions[id].pipeline.is_none()) {
        return ReqState::new(ReqPhase::Pending);
    }
    ReqState {
        phase: ReqPhase::Active,
        eosed: holds.iter().all(|id| subscriptions[id].eosed),
    }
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
    reply_timeout: Duration,
    tasks: TaskTracker,
    stopped: AtomicBool,
    stop: watch::Sender<bool>,
    document: Arc<DocumentSlot>,
    state: Mutex<State>,
    connected: Value<bool>,
    demands: AtomicUsize,
    main_running: AtomicBool,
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

fn auth_required(message: &str) -> bool {
    message
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "auth-required")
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
            reply_timeout: Duration::from_secs(30),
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

    /// Replaces how long send and count operations wait for relay answers.
    /// This must be set before cloning or using the relay.
    pub fn with_reply_timeout(mut self, timeout: Duration) -> Self {
        Arc::get_mut(&mut self.inner)
            .unwrap_or_else(|| panic!("reply timeout must be set before the relay is shared"))
            .reply_timeout = timeout;
        self
    }

    fn shared(&self) -> &Arc<Shared> {
        &self.inner
    }

    pub fn url(&self) -> &RelayUrl {
        &self.shared().url
    }

    /// Whether two handles refer to the same stable relay identity.
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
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

/// A set field whose values can be shared between compatible filters.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Ids,
    Authors,
    Kinds,
    Tag(SingleLetterTag),
}

fn fields(filter: &Filter) -> Vec<Field> {
    let mut fields = Vec::new();
    if filter.ids.is_some() {
        fields.push(Field::Ids);
    }
    if filter.authors.is_some() {
        fields.push(Field::Authors);
    }
    if filter.kinds.is_some() {
        fields.push(Field::Kinds);
    }
    fields.extend(filter.generic_tags.keys().copied().map(Field::Tag));
    fields
}

fn all_fields(left: &Filter, right: &Filter) -> BTreeSet<Field> {
    fields(left).into_iter().chain(fields(right)).collect()
}

fn without(filter: &Filter, field: Field) -> Filter {
    let mut rest = filter.clone();
    match field {
        Field::Ids => rest.ids = None,
        Field::Authors => rest.authors = None,
        Field::Kinds => rest.kinds = None,
        Field::Tag(tag) => {
            rest.generic_tags.remove(&tag);
        }
    }
    rest
}

#[derive(Debug, PartialEq, Eq)]
enum Values {
    Ids(BTreeSet<EventId>),
    Authors(BTreeSet<PublicKey>),
    Kinds(BTreeSet<Kind>),
    Tag(SingleLetterTag, BTreeSet<String>),
}

#[derive(Debug, PartialEq, Eq)]
enum Cover {
    All,
    Values(Values),
    Nothing,
}

/// How much of one field's values in the new filter the open filter has.
#[derive(PartialEq, Eq)]
enum Overlap {
    /// Every new value is in the open filter.
    Whole,
    /// Some new values are in the open filter and some are not.
    Partial,
    /// None is.
    Disjoint,
}

fn intersect<T: Ord + Clone>(
    open: Option<&BTreeSet<T>>,
    new: Option<&BTreeSet<T>>,
) -> Option<(BTreeSet<T>, Overlap)> {
    let (open, new) = (open?, new?);
    let common: BTreeSet<T> = open.intersection(new).cloned().collect();
    let overlap = if common.len() == new.len() {
        Overlap::Whole
    } else if common.is_empty() {
        Overlap::Disjoint
    } else {
        Overlap::Partial
    };
    Some((common, overlap))
}

/// The values the two filters share on `field`, and how much of the new
/// filter's values they are. `None` when the new filter does not constrain a
/// field the open one does: it asks for every value there.
fn common_values(open: &Filter, new: &Filter, field: Field) -> Option<(Values, Overlap)> {
    match field {
        Field::Ids => intersect(open.ids.as_ref(), new.ids.as_ref())
            .map(|(values, overlap)| (Values::Ids(values), overlap)),
        Field::Authors => intersect(open.authors.as_ref(), new.authors.as_ref())
            .map(|(values, overlap)| (Values::Authors(values), overlap)),
        Field::Kinds => intersect(open.kinds.as_ref(), new.kinds.as_ref())
            .map(|(values, overlap)| (Values::Kinds(values), overlap)),
        Field::Tag(tag) => intersect(open.generic_tags.get(&tag), new.generic_tags.get(&tag))
            .map(|(values, overlap)| (Values::Tag(tag, values), overlap)),
    }
}

/// How much of `new` an open relay subscription's filter covers. The open
/// filter covers all of it when every field it constrains is constrained by
/// the new one to a subset of its values; `since` and `until` must be equal
/// and neither may have a `limit` unless the filters are equal. When exactly
/// one constrained field overlaps only partly, the shared values of that
/// field are covered and the rest is not.
fn covers(open: &Filter, new: &Filter) -> Cover {
    if open == new {
        return Cover::All;
    }
    if open.limit.is_some()
        || new.limit.is_some()
        || open.since != new.since
        || open.until != new.until
    {
        return Cover::Nothing;
    }
    let mut partial = None;
    for field in fields(open) {
        match common_values(open, new, field) {
            Some((_, Overlap::Whole)) => {}
            Some((values, Overlap::Partial)) if partial.is_none() => partial = Some(values),
            _ => return Cover::Nothing,
        }
    }
    partial.map_or(Cover::All, Cover::Values)
}

/// Removes covered values and returns whether the filter is now fully covered.
fn subtract(filter: &mut Filter, covered: &Values) -> bool {
    match covered {
        Values::Ids(covered) => {
            let values = filter.ids.as_mut().expect("covered ids");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
        Values::Authors(covered) => {
            let values = filter.authors.as_mut().expect("covered authors");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
        Values::Kinds(covered) => {
            let values = filter.kinds.as_mut().expect("covered kinds");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
        Values::Tag(tag, covered) => {
            let values = filter.generic_tags.get_mut(tag).expect("covered tag");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
    }
}

/// Absorbs `new` into an equal pending filter, or one differing in one set field.
fn absorb(pending: &mut Filter, new: &Filter) -> bool {
    if pending == new {
        return true;
    }
    if pending.limit.is_some() || new.limit.is_some() {
        return false;
    }
    for field in all_fields(pending, new) {
        if without(pending, field) != without(new, field) {
            continue;
        }
        let absorbed = match field {
            Field::Ids => pending
                .ids
                .as_mut()
                .zip(new.ids.as_ref())
                .is_some_and(|(old, added)| {
                    old.extend(added.iter().cloned());
                    true
                }),
            Field::Authors => pending
                .authors
                .as_mut()
                .zip(new.authors.as_ref())
                .is_some_and(|(old, added)| {
                    old.extend(added.iter().cloned());
                    true
                }),
            Field::Kinds => {
                pending
                    .kinds
                    .as_mut()
                    .zip(new.kinds.as_ref())
                    .is_some_and(|(old, added)| {
                        old.extend(added.iter().cloned());
                        true
                    })
            }
            Field::Tag(tag) => pending
                .generic_tags
                .get_mut(&tag)
                .zip(new.generic_tags.get(&tag))
                .is_some_and(|(old, added)| {
                    old.extend(added.iter().cloned());
                    true
                }),
        };
        if absorbed {
            return true;
        }
    }
    false
}

impl Shared {
    fn is_shutdown(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn ensure_main(self: &Arc<Self>) {
        if self.is_shutdown() || self.main_running.swap(true, Ordering::AcqRel) {
            return;
        }
        self.tasks.spawn(run_conn(Arc::clone(self), Conn::Main));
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
        let accepted = self.tasks.spawn_blocking(move || {
            let _ = owner.accept(events, source);
        });
        Box::pin(async move {
            let _ = accepted.await;
        })
    }

    async fn authenticate(
        &self,
        attempt: u64,
        challenge: String,
        required: Option<PublicKey>,
    ) -> Result<Event, String> {
        let request = AuthenticationChallenge {
            relay: self.url.clone(),
            text: challenge.clone(),
            attempt,
            required_account: required,
        };
        let Some(authentication) = self
            .authentication
            .lock()
            .expect("relay authentication poisoned")
            .clone()
        else {
            return Err("fava shut down".into());
        };
        let AuthenticationDecision::Authenticate { account } =
            authentication.policy.decide(request).await
        else {
            return Err("authentication declined".into());
        };
        if required.is_some_and(|required| required != account) {
            return Err("chosen account is not the event's author".into());
        }
        let event = authentication
            .signer
            .sign(account, self.url.clone(), challenge.clone())
            .await?;
        Ok(event)
    }

    fn document(self: &Arc<Self>) -> Live<DocumentState> {
        if !self.document.requested.swap(true, Ordering::AcqRel) {
            self.fetch_document();
        }
        self.document.value.live()
    }

    fn document_connected(self: &Arc<Self>) {
        let earlier = self.document.connections.fetch_add(1, Ordering::AcqRel);
        if earlier > 0 && self.document.requested.load(Ordering::Acquire) {
            self.fetch_document();
        }
    }

    fn fetch_document(self: &Arc<Self>) {
        if self.is_shutdown() {
            return;
        }
        let fetch = self.transport.document(self.url.clone());
        let slot = Arc::clone(&self.document);
        let mut stop = self.stop.subscribe();
        self.tasks.spawn(async move {
            let result = tokio::select! {
                _ = stop.wait_for(|stopped| *stopped) => return,
                result = fetch => result,
            };
            let state = match result {
                Ok(DocumentResult::Present(fields)) => {
                    let self_key = fields
                        .get("self")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|key| PublicKey::parse(key).ok());
                    Ok(RelayDocument { fields, self_key })
                }
                Ok(DocumentResult::Missing) => Err("relay serves no NIP-11 document".to_owned()),
                Err(_) if matches!(slot.value.snapshot().as_ref(), Some(Ok(_))) => return,
                Err(error) => Err(error.to_string()),
            };
            let _ = slot.value.set(Some(state));
        });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("relay state poisoned")
    }

    fn open_subscription(&self, state: &mut State, filters: Vec<Filter>) -> u64 {
        let id = state.id();
        state.subscriptions.insert(
            id,
            Subscription {
                filters,
                readers: BTreeSet::new(),
                eosed: false,
                awaiting_auth: None,
                pipeline: None,
            },
        );
        if state.flush_at.is_none() {
            state.flush_at = Some(Instant::now() + REQ_DEBOUNCE);
        }
        state.main().wake.notify_one();
        id
    }

    /// Attaches a reader to every relay subscription covering its filters and
    /// leaves only the uncovered parts pending. Returns the reader's id and
    /// its state value, already closed for a REQ made on a shut-down relay.
    fn add_reader(self: &Arc<Self>, filters: Vec<Filter>) -> (u64, Value<ReqState>) {
        let mut state = self.lock();
        let id = state.id();
        if self.is_shutdown() {
            let value = Value::new(ReqState::new(ReqPhase::Pending));
            value.close();
            return (id, value);
        }
        let empty_req = filters.is_empty();
        let mut holds = BTreeSet::new();
        for mut remaining in filters {
            let subscriptions: Vec<(u64, Vec<Filter>)> = state
                .subscriptions
                .iter()
                .map(|(id, subscription)| (*id, subscription.filters.clone()))
                .collect();
            let mut complete = false;
            'subscriptions: for (subscription, open_filters) in subscriptions {
                for open_filter in open_filters {
                    match covers(&open_filter, &remaining) {
                        Cover::All => {
                            holds.insert(subscription);
                            complete = true;
                            break 'subscriptions;
                        }
                        Cover::Values(values) => {
                            holds.insert(subscription);
                            if subtract(&mut remaining, &values) {
                                complete = true;
                                break 'subscriptions;
                            }
                        }
                        Cover::Nothing => {}
                    }
                }
            }
            if complete {
                continue;
            }

            let pending: Vec<(u64, usize)> = state
                .subscriptions
                .iter()
                .filter(|(_, subscription)| subscription.pipeline.is_none())
                .flat_map(|(id, subscription)| {
                    (0..subscription.filters.len()).map(move |filter| (*id, filter))
                })
                .collect();
            let mut absorbed = None;
            for (subscription, filter) in pending {
                if absorb(
                    &mut state
                        .subscriptions
                        .get_mut(&subscription)
                        .expect("pending subscription")
                        .filters[filter],
                    &remaining,
                ) {
                    absorbed = Some(subscription);
                    break;
                }
            }
            if let Some(subscription) = absorbed {
                holds.insert(subscription);
            } else {
                holds.insert(self.open_subscription(&mut state, vec![remaining]));
            }
        }
        if empty_req {
            holds.insert(self.open_subscription(&mut state, Vec::new()));
        }
        for subscription in &holds {
            state
                .subscriptions
                .get_mut(subscription)
                .expect("attached subscription")
                .readers
                .insert(id);
        }
        let main_ready = state.main().ready;
        let computed = reader_state(&state.subscriptions, main_ready, &holds);
        let value = Value::new(computed);
        state.readers.insert(
            id,
            Reader {
                holds,
                state: value.clone(),
            },
        );
        (id, value)
    }

    fn remove_reader(&self, reader: u64) {
        let mut state = self.lock();
        let Some(reader_state) = state.readers.remove(&reader) else {
            return;
        };
        reader_state.state.close();
        for subscription in reader_state.holds {
            Self::detach(&mut state, subscription, reader);
        }
    }

    /// Releases one reference, closing only a sent subscription's last one.
    fn detach(state: &mut State, subscription: u64, reader: u64) {
        let unread = state
            .subscriptions
            .get_mut(&subscription)
            .is_some_and(|open| {
                open.readers.remove(&reader);
                open.readers.is_empty()
            });
        if unread {
            let sent = state
                .subscriptions
                .remove(&subscription)
                .is_some_and(|subscription| subscription.pipeline.is_some());
            if sent {
                state.main().queue(OutboundFrame::Close {
                    subscription_id: sub_id(subscription),
                });
            } else if !state
                .subscriptions
                .values()
                .any(|subscription| subscription.pipeline.is_none())
            {
                state.flush_at = None;
            }
        }
    }

    fn eose(&self, subscription: u64, attempt: u64) {
        let mut state = self.lock();
        if !state
            .conns
            .get(&Conn::Main)
            .is_some_and(|conn| conn.ready && conn.attempt == attempt)
        {
            return;
        }
        let Some(open) = state.subscriptions.get_mut(&subscription) else {
            return;
        };
        open.eosed = true;
        let readers: Vec<u64> = open.readers.iter().copied().collect();
        let dispatch: Vec<_> = readers
            .into_iter()
            .filter_map(|id| Self::recompute(&mut state, true, id))
            .collect();
        drop(state);
        for notification in dispatch {
            notification.notify();
        }
    }

    /// Recomputes one reader's state against `main_ready`, publishing it
    /// under the lock and returning the notification to dispatch once the
    /// lock is released. `None` if the reader is gone or its state did not
    /// change.
    fn recompute(state: &mut State, main_ready: bool, id: u64) -> Option<Notification<ReqState>> {
        let State {
            readers,
            subscriptions,
            ..
        } = state;
        let reader = readers.get(&id)?;
        let computed = reader_state(subscriptions, main_ready, &reader.holds);
        if *reader.state.snapshot() == computed {
            return None;
        }
        reader.state.replace(computed).ok()
    }

    /// The relay closed a subscription: its readers become terminal. Returns
    /// each reader's value and its change notification so the caller can
    /// publish `Closed`, notify, and close it after releasing the state lock.
    fn close_subscription(
        state: &mut State,
        subscription: u64,
        message: &str,
    ) -> Vec<(Value<ReqState>, Notification<ReqState>)> {
        let Some(closed) = state.subscriptions.remove(&subscription) else {
            return Vec::new();
        };
        let mut ended = Vec::new();
        for id in closed.readers {
            let Some(reader) = state.readers.remove(&id) else {
                continue;
            };
            if let Ok(notification) = reader
                .state
                .replace(ReqState::new(ReqPhase::Closed(message.to_owned())))
            {
                ended.push((reader.state.clone(), notification));
            }
            for other in reader.holds {
                if other != subscription {
                    Self::detach(state, other, id);
                }
            }
        }
        ended
    }

    fn closed(&self, subscription: u64, attempt: u64, message: String) {
        let mut state = self.lock();
        if !state
            .conns
            .get(&Conn::Main)
            .is_some_and(|conn| conn.ready && conn.attempt == attempt)
        {
            return;
        }
        let ended = Self::close_subscription(&mut state, subscription, &message);
        drop(state);
        for (value, notification) in ended {
            notification.notify();
            value.close();
        }
    }

    fn add_count(
        &self,
        filters: Vec<Filter>,
        answer: oneshot::Sender<Result<Count, String>>,
    ) -> u64 {
        let mut state = self.lock();
        let id = state.id();
        if self.is_shutdown() {
            let _ = answer.send(Err("fava shut down".into()));
            return id;
        }
        state.main().queue(OutboundFrame::Count {
            subscription_id: count_id(id),
            filters: filters.clone(),
        });
        state.counts.insert(
            id,
            CountOp {
                filters,
                deadline: None,
                awaiting_auth: None,
                answer: Some(answer),
            },
        );
        id
    }

    fn add_send(&self, event: Event, answer: oneshot::Sender<Sent>) -> u64 {
        let mut state = self.lock();
        let id = state.id();
        if self.is_shutdown() {
            return id;
        }
        state.main().queue(OutboundFrame::Event {
            event: event.clone(),
        });
        state.sends.insert(
            id,
            SendOp {
                conn: Conn::Main,
                event,
                deadline: None,
                awaiting_auth: None,
                answer: Some(answer),
            },
        );
        id
    }
}

/// Stores each event, and handles `EOSE` or `CLOSED` only after the events
/// before it.
async fn run_pipeline(
    shared: Arc<Shared>,
    subscription: u64,
    mut items: mpsc::UnboundedReceiver<(u64, PipelineItem)>,
) {
    let mut pending = None;
    loop {
        let next = match pending.take() {
            Some(item) => Some(item),
            None => items.recv().await,
        };
        let Some((attempt, item)) = next else {
            break;
        };
        match item {
            PipelineItem::Event(event) => {
                let mut events = vec![event];
                while events.len() < MAX_BATCH {
                    match items.try_recv() {
                        Ok((_, PipelineItem::Event(event))) => {
                            events.push(event);
                        }
                        Ok(reply) => {
                            pending = Some(reply);
                            break;
                        }
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => break,
                    }
                }
                shared.accept(events).await;
            }
            PipelineItem::Eose => shared.eose(subscription, attempt),
            PipelineItem::Closed(message) => shared.closed(subscription, attempt, message),
        }
    }
}

enum Waiting {
    Subscription(u64, String),
    Count(u64),
    Send(u64),
}

impl Shared {
    fn needed(&self, conn: Conn) -> bool {
        if self.demands.load(Ordering::Acquire) == 0 || self.is_shutdown() {
            return false;
        }
        match conn {
            Conn::Main => true,
            Conn::Author(_) => self.lock().sends.values().any(|send| send.conn == conn),
        }
    }

    fn wake_of(&self, conn: Conn) -> Option<Arc<Notify>> {
        self.lock()
            .conns
            .get(&conn)
            .map(|state| Arc::clone(&state.wake))
    }

    /// A new connection: tell the relay everything that is still wanted.
    fn ready(self: &Arc<Self>, conn: Conn, sessions: u64) {
        {
            let mut state = self.lock();
            let State {
                subscriptions,
                sends,
                counts,
                conns,
                declined_authors,
                ..
            } = &mut *state;
            let Some(current) = conns.get_mut(&conn) else {
                return;
            };
            current.ready = true;
            current.attempt = sessions;
            current.challenge = None;
            current.auth = Auth::None;
            current.required = None;
            current.declined = false;
            current.outbound.clear();
            if conn == Conn::Main {
                declined_authors.clear();
                for (id, subscription) in subscriptions.iter_mut() {
                    if subscription.pipeline.is_some() {
                        subscription.awaiting_auth = None;
                        current.outbound.push_back(OutboundFrame::Req {
                            subscription_id: sub_id(*id),
                            filters: subscription.filters.clone(),
                        });
                    }
                }
                for (id, count) in counts.iter_mut() {
                    count.awaiting_auth = None;
                    count.deadline = None;
                    current.outbound.push_back(OutboundFrame::Count {
                        subscription_id: count_id(*id),
                        filters: count.filters.clone(),
                    });
                }
            }
            for send in sends.values_mut().filter(|send| send.conn == conn) {
                send.awaiting_auth = None;
                send.deadline = None;
                current.outbound.push_back(OutboundFrame::Event {
                    event: send.event.clone(),
                });
            }
        }
        if conn == Conn::Main {
            if self
                .next_flush(conn)
                .is_some_and(|deadline| deadline <= Instant::now())
            {
                self.flush();
            }
            self.republish_all();
            let _ = self.connected.set(true);
            self.document_connected();
        }
    }

    /// Recomputes and republishes every reader's state against the main
    /// connection's current readiness. Used where connecting or
    /// disconnecting changes the fact every REQ's state depends on.
    fn republish_all(&self) {
        let mut state = self.lock();
        let main_ready = state.main().ready;
        let ids: Vec<u64> = state.readers.keys().copied().collect();
        let dispatch: Vec<_> = ids
            .into_iter()
            .filter_map(|id| Self::recompute(&mut state, main_ready, id))
            .collect();
        drop(state);
        for notification in dispatch {
            notification.notify();
        }
    }

    /// Writes every pending subscription once the relay's deadline passes.
    fn flush(self: &Arc<Self>) {
        let mut state = self.lock();
        if !state.main().ready {
            return;
        }
        let pending: Vec<(u64, Vec<Filter>)> = state
            .subscriptions
            .iter()
            .filter(|(_, subscription)| subscription.pipeline.is_none())
            .map(|(id, subscription)| (*id, subscription.filters.clone()))
            .collect();
        let mut readers = BTreeSet::new();
        for (id, filters) in pending {
            let (pipeline, items) = mpsc::unbounded_channel();
            if !self.is_shutdown() {
                self.tasks.spawn(run_pipeline(Arc::clone(self), id, items));
            }
            let subscription = state
                .subscriptions
                .get_mut(&id)
                .expect("pending subscription");
            subscription.pipeline = Some(pipeline);
            readers.extend(subscription.readers.iter().copied());
            state.main().queue(OutboundFrame::Req {
                subscription_id: sub_id(id),
                filters,
            });
        }
        state.flush_at = None;
        let dispatch: Vec<_> = readers
            .into_iter()
            .filter_map(|id| Self::recompute(&mut state, true, id))
            .collect();
        drop(state);
        for notification in dispatch {
            notification.notify();
        }
    }

    fn disconnect(&self, conn: Conn) {
        {
            let mut state = self.lock();
            let State {
                subscriptions,
                sends,
                counts,
                conns,
                ..
            } = &mut *state;
            if let Some(current) = conns.get_mut(&conn) {
                current.ready = false;
                current.challenge = None;
                current.auth = Auth::None;
                current.required = None;
                current.outbound.clear();
            }
            if conn == Conn::Main {
                for subscription in subscriptions.values_mut() {
                    subscription.eosed = false;
                }
                for count in counts.values_mut() {
                    count.deadline = None;
                }
            }
            for send in sends.values_mut().filter(|send| send.conn == conn) {
                send.deadline = None;
            }
        }
        if conn == Conn::Main {
            self.republish_all();
            let _ = self.connected.set(false);
        }
    }

    /// The connection actor is ending: a relay nobody holds, fava shutting
    /// down, or an author connection with no sends left.
    fn retire(self: &Arc<Self>, conn: Conn) {
        let mut state = self.lock();
        let stopping = self.is_shutdown() || self.demands.load(Ordering::Acquire) == 0;
        if let Conn::Author(_) = conn {
            let sends_left = state.sends.values().any(|send| send.conn == conn);
            if sends_left && !stopping {
                self.tasks.spawn(run_conn(Arc::clone(self), conn));
                return;
            }
            state.conns.remove(&conn);
        }
        if stopping {
            state.subscriptions.clear();
            for (_, reader) in std::mem::take(&mut state.readers) {
                reader.state.close();
            }
            state
                .sends
                .retain(|_, send| send.conn != conn && conn != Conn::Main);
            if conn == Conn::Main {
                for (_, count) in std::mem::take(&mut state.counts) {
                    if let Some(answer) = count.answer {
                        let _ = answer.send(Err("fava shut down".into()));
                    }
                }
                state.notices.clear();
            }
        }
        drop(state);
        if conn == Conn::Main {
            let _ = self.connected.set(false);
        }
    }

    fn next_outbound(&self, conn: Conn) -> Option<OutboundFrame> {
        self.lock().conns.get_mut(&conn)?.outbound.pop_front()
    }

    /// Starts the reply clock of what was just written.
    fn written(&self, conn: Conn, frame: &OutboundFrame) {
        let deadline = Instant::now() + self.reply_timeout;
        let mut state = self.lock();
        match frame {
            OutboundFrame::Event { event } => {
                for send in state.sends.values_mut() {
                    if send.conn == conn && send.event.id == event.id {
                        send.deadline = Some(deadline);
                    }
                }
            }
            OutboundFrame::Count {
                subscription_id, ..
            } => {
                if let Some(Id::Count(id)) = parse_sub(subscription_id)
                    && let Some(count) = state.counts.get_mut(&id)
                {
                    count.deadline = Some(deadline);
                }
            }
            _ => {}
        }
    }

    fn next_deadline(&self, conn: Conn) -> Option<Instant> {
        let state = self.lock();
        let sends = state
            .sends
            .values()
            .filter(|send| send.conn == conn)
            .filter_map(|send| send.deadline);
        let counts = state
            .counts
            .values()
            .filter(|_| conn == Conn::Main)
            .filter_map(|count| count.deadline);
        sends.chain(counts).min()
    }

    fn next_flush(&self, conn: Conn) -> Option<Instant> {
        (conn == Conn::Main).then(|| self.lock().flush_at).flatten()
    }

    /// No answer in time: write an event again; give up on a count.
    fn expire(&self, conn: Conn) {
        let now = Instant::now();
        let mut state = self.lock();
        let State {
            sends,
            counts,
            conns,
            ..
        } = &mut *state;
        let Some(current) = conns.get_mut(&conn) else {
            return;
        };
        for send in sends.values_mut().filter(|send| send.conn == conn) {
            if send.deadline.is_some_and(|deadline| deadline <= now) {
                send.deadline = None;
                current.queue(OutboundFrame::Event {
                    event: send.event.clone(),
                });
            }
        }
        if conn == Conn::Main {
            let expired: Vec<u64> = counts
                .iter()
                .filter(|(_, count)| count.deadline.is_some_and(|deadline| deadline <= now))
                .map(|(id, _)| *id)
                .collect();
            for id in expired {
                if let Some(answer) = counts.remove(&id).and_then(|count| count.answer) {
                    let _ = answer.send(Err("no answer".into()));
                }
            }
        }
    }

    /// The challenge to answer and as whom. A relay's challenge is answered
    /// when the policy agrees, even before anything is refused: some relays
    /// quietly leave events out for unauthenticated connections. The main
    /// connection answers as its required account when it has one; otherwise
    /// a pending sender supplies ordinary send-only AUTH. REQs and counts
    /// matter only when neither supplies an identity, and the policy is asked
    /// only once per connection.
    fn auth_wanted(&self, conn: Conn) -> Option<(String, Option<PublicKey>)> {
        let mut state = self.lock();
        let sender = state
            .sends
            .values()
            .filter(|send| {
                send.conn == conn && !state.declined_authors.contains(&send.event.pubkey)
            })
            .min_by_key(|send| send.awaiting_auth.is_none())
            .map(|send| send.event.pubkey);
        // Without a required account or send to authenticate for, Main asks
        // only if it has REQs or counts whose answers could depend on it.
        let reads = !state.subscriptions.is_empty() || !state.counts.is_empty();
        let current = state.conns.get_mut(&conn)?;
        if !matches!(current.auth, Auth::None) {
            return None;
        }
        let required = match conn {
            Conn::Main => self.required_account.or(sender),
            Conn::Author(author) => Some(author),
        };
        if required.is_none() && (current.declined || !reads) {
            return None;
        }
        let challenge = current.challenge.clone()?;
        current.auth = Auth::Running;
        current.required = required;
        Some((challenge, required))
    }

    fn auth_result(&self, conn: Conn, result: Result<Event, String>) {
        let mut state = self.lock();
        let Some(current) = state.conns.get_mut(&conn) else {
            return;
        };
        match result {
            Ok(event) => {
                current.auth = Auth::Sent(event.id, event.pubkey);
                current.outbound.push_front(OutboundFrame::Auth { event });
                current.wake.notify_one();
            }
            // Declined or unsigned: what waited ends with the relay's own
            // `auth-required:` message. Declining to pick an account leaves
            // the connection open to AUTH as a send's author later.
            Err(_) => {
                let waiting = match current.required {
                    None => {
                        current.auth = Auth::None;
                        current.declined = true;
                        Self::take_waiting(&mut state, conn)
                    }
                    Some(author) if conn == Conn::Main && self.required_account == Some(author) => {
                        current.auth = Auth::Failed;
                        current.required = None;
                        Self::take_waiting(&mut state, conn)
                    }
                    Some(author) => {
                        // Only this author's sends end: the main connection
                        // can still authenticate for reads or another author,
                        // so REQs and counts keep waiting for that.
                        current.auth = match conn {
                            Conn::Main => Auth::None,
                            Conn::Author(_) => Auth::Failed,
                        };
                        current.required = None;
                        state.declined_authors.insert(author);
                        state
                            .sends
                            .iter()
                            .filter(|(_, send)| {
                                send.conn == conn
                                    && send.event.pubkey == author
                                    && send.awaiting_auth.is_some()
                            })
                            .map(|(id, _)| Waiting::Send(*id))
                            .collect()
                    }
                };
                if let Some(current) = state.conns.get(&conn) {
                    current.wake.notify_one();
                }
                drop(state);
                self.fail_waiting(waiting, None);
            }
        }
    }

    fn take_waiting(state: &mut State, conn: Conn) -> Vec<Waiting> {
        let mut waiting = Vec::new();
        if conn == Conn::Main {
            for (id, subscription) in &mut state.subscriptions {
                if let Some(message) = subscription.awaiting_auth.take() {
                    waiting.push(Waiting::Subscription(*id, message));
                }
            }
            for (id, count) in &state.counts {
                if count.awaiting_auth.is_some() {
                    waiting.push(Waiting::Count(*id));
                }
            }
        }
        for (id, send) in &state.sends {
            if send.conn == conn && send.awaiting_auth.is_some() {
                waiting.push(Waiting::Send(*id));
            }
        }
        waiting
    }

    /// Ends what waited for an AUTH that did not happen, each with the
    /// relay's message: its own `auth-required:` text, or the AUTH refusal.
    fn fail_waiting(&self, waiting: Vec<Waiting>, refusal: Option<String>) {
        for item in waiting {
            match item {
                Waiting::Subscription(id, message) => {
                    let mut state = self.lock();
                    let message = refusal.clone().unwrap_or(message);
                    let ended = Self::close_subscription(&mut state, id, &message);
                    drop(state);
                    for (value, notification) in ended {
                        notification.notify();
                        value.close();
                    }
                }
                Waiting::Count(id) => {
                    let count = self.lock().counts.remove(&id);
                    if let Some(count) = count {
                        let message = refusal.clone().or(count.awaiting_auth).unwrap_or_default();
                        if let Some(answer) = count.answer {
                            let _ = answer.send(Err(message));
                        }
                    }
                }
                Waiting::Send(id) => {
                    let send = self.lock().sends.remove(&id);
                    if let Some(send) = send {
                        let message = refusal.clone().or(send.awaiting_auth).unwrap_or_default();
                        if let Some(answer) = send.answer {
                            let _ = answer.send(Sent::Refused { message });
                        }
                    }
                }
            }
        }
    }

    fn on_frame(self: &Arc<Self>, conn: Conn, frame: InboundFrame) {
        match frame {
            InboundFrame::Event {
                subscription_id,
                event,
            } => self.to_pipeline(conn, &subscription_id, PipelineItem::Event(event)),
            InboundFrame::Eose { subscription_id } => {
                self.to_pipeline(conn, &subscription_id, PipelineItem::Eose)
            }
            InboundFrame::Closed {
                subscription_id,
                message,
            } => self.on_closed(conn, &subscription_id, message),
            InboundFrame::Ok {
                event_id,
                accepted,
                message,
            } => self.on_ok(conn, event_id, accepted, message.unwrap_or_default()),
            InboundFrame::Auth { challenge } => {
                if let Some(current) = self.lock().conns.get_mut(&conn) {
                    // A new challenge only replaces the stored text; an AUTH
                    // in flight completes.
                    current.challenge = Some(challenge);
                    current.wake.notify_one();
                }
            }
            InboundFrame::Notice { message } => {
                self.lock()
                    .notices
                    .retain(|notices| notices.send(message.clone()).is_ok());
            }
            InboundFrame::Count {
                subscription_id,
                count,
                approximate,
            } => {
                if conn != Conn::Main {
                    return;
                }
                if let Some(Id::Count(id)) = parse_sub(&subscription_id) {
                    let answer = self
                        .lock()
                        .counts
                        .remove(&id)
                        .and_then(|count| count.answer);
                    if let Some(answer) = answer {
                        let _ = answer.send(Ok(Count { count, approximate }));
                    }
                }
            }
        }
    }

    fn to_pipeline(&self, conn: Conn, subscription: &str, item: PipelineItem) {
        if conn != Conn::Main {
            return;
        }
        let state = self.lock();
        if let Some(Id::Subscription(id)) = parse_sub(subscription)
            && let Some(subscription) = state.subscriptions.get(&id)
            && let Some(attempt) = state.conns.get(&Conn::Main).map(|conn| conn.attempt)
            && let Some(pipeline) = &subscription.pipeline
        {
            let _ = pipeline.send((attempt, item));
        }
    }

    fn on_closed(&self, conn: Conn, subscription: &str, message: String) {
        if conn != Conn::Main {
            return;
        }
        let mut state = self.lock();
        let can_authenticate = auth_required(&message) && state.main().can_authenticate();
        let attempt = state.main().attempt;
        match parse_sub(subscription) {
            Some(Id::Subscription(id)) => {
                let Some(subscription) = state.subscriptions.get_mut(&id) else {
                    return;
                };
                if can_authenticate {
                    subscription.awaiting_auth = Some(message);
                    state.main().wake.notify_one();
                } else if let Some(pipeline) = &subscription.pipeline {
                    let _ = pipeline.send((attempt, PipelineItem::Closed(message)));
                }
            }
            Some(Id::Count(id)) => {
                if can_authenticate {
                    if let Some(count) = state.counts.get_mut(&id) {
                        count.awaiting_auth = Some(message);
                        count.deadline = None;
                        state.main().wake.notify_one();
                    }
                } else if let Some(answer) = state.counts.remove(&id).and_then(|count| count.answer)
                {
                    let _ = answer.send(Err(message));
                }
            }
            None => {}
        }
    }

    fn on_ok(self: &Arc<Self>, conn: Conn, event_id: EventId, accepted: bool, message: String) {
        let mut state = self.lock();
        let Some(current) = state.conns.get_mut(&conn) else {
            return;
        };
        if let Auth::Sent(pending, account) = current.auth
            && pending == event_id
        {
            if accepted {
                current.auth = Auth::Done(account);
                Self::resume_waiting(&mut state, conn);
            } else {
                current.auth = Auth::Failed;
                let waiting = Self::take_waiting(&mut state, conn);
                drop(state);
                self.fail_waiting(waiting, Some(message));
            }
            return;
        }
        let main = state.main();
        let (main_auth, main_required, main_challenge) = (
            match main.auth {
                Auth::None => 0,
                Auth::Running | Auth::Sent(..) => 1,
                Auth::Done(_) => 2,
                Auth::Failed => 3,
            },
            main.required,
            main.challenge.is_some(),
        );
        let main_account = match main.auth {
            Auth::Done(account) => Some(account),
            _ => None,
        };
        let can_authenticate = state
            .conns
            .get(&conn)
            .is_some_and(ConnState::can_authenticate);
        let matching: Vec<u64> = state
            .sends
            .iter()
            .filter(|(_, send)| send.conn == conn && send.event.id == event_id)
            .map(|(id, _)| *id)
            .collect();
        for id in matching {
            let author = state.sends[&id].event.pubkey;
            if !accepted && auth_required(&message) && !state.declined_authors.contains(&author) {
                // The main connection authenticates as this author if it has
                // no identity yet, or is already authenticating as them; a
                // second author gets a connection of their own.
                let on_main = match main_auth {
                    0 => main_challenge,
                    1 => main_required == Some(author),
                    _ => false,
                };
                match conn {
                    Conn::Main if on_main => {
                        let send = state.sends.get_mut(&id).expect("matching send");
                        send.awaiting_auth = Some(message.clone());
                        send.deadline = None;
                        continue;
                    }
                    Conn::Main if main_account != Some(author) => {
                        let send = state.sends.get_mut(&id).expect("matching send");
                        send.conn = Conn::Author(author);
                        send.deadline = None;
                        self.author_connection(&mut state, author);
                        continue;
                    }
                    Conn::Author(_) if can_authenticate => {
                        let send = state.sends.get_mut(&id).expect("matching send");
                        send.awaiting_auth = Some(message.clone());
                        send.deadline = None;
                        continue;
                    }
                    _ => {}
                }
            }
            let answer = state.sends.remove(&id).and_then(|send| send.answer);
            if let Some(answer) = answer {
                let message = message.clone();
                let _ = answer.send(if accepted {
                    Sent::Accepted { message }
                } else {
                    Sent::Refused { message }
                });
            }
        }
        if let Some(current) = state.conns.get(&conn) {
            current.wake.notify_one();
        }
    }

    /// AUTH succeeded: ask again for everything that waited for it.
    fn resume_waiting(state: &mut State, conn: Conn) {
        let State {
            subscriptions,
            counts,
            sends,
            conns,
            ..
        } = state;
        let current = conns.get_mut(&conn).expect("authenticated connection");
        if conn == Conn::Main {
            // Every open REQ is asked again: its answer before AUTH may have
            // left out what only an authenticated connection may see.
            for (id, subscription) in subscriptions.iter_mut() {
                if subscription.pipeline.is_some() {
                    subscription.awaiting_auth = None;
                    current.queue(OutboundFrame::Req {
                        subscription_id: sub_id(*id),
                        filters: subscription.filters.clone(),
                    });
                }
            }
            for (id, count) in counts.iter_mut() {
                if count.awaiting_auth.take().is_some() {
                    current.queue(OutboundFrame::Count {
                        subscription_id: count_id(*id),
                        filters: count.filters.clone(),
                    });
                }
            }
        }
        for send in sends.values_mut().filter(|send| send.conn == conn) {
            if send.awaiting_auth.take().is_some() {
                current.queue(OutboundFrame::Event {
                    event: send.event.clone(),
                });
            }
        }
    }

    fn author_connection(self: &Arc<Self>, state: &mut State, author: PublicKey) {
        let conn = Conn::Author(author);
        if let Some(existing) = state.conns.get(&conn) {
            existing.wake.notify_one();
            return;
        }
        state.conns.insert(conn, ConnState::new());
        if !self.is_shutdown() {
            self.tasks.spawn(run_conn(Arc::clone(self), conn));
        }
    }
}

enum SessionEnd {
    Exit,
    Lost,
}

async fn run_conn(shared: Arc<Shared>, conn: Conn) {
    let Some(wake) = shared.wake_of(conn) else {
        return;
    };
    let mut stop = shared.stop.subscribe();
    let mut failures = 0_u32;
    let mut sessions = 0_u64;
    'connections: loop {
        if !shared.needed(conn) {
            break;
        }
        let connect = shared.transport.connect(shared.url.clone());
        tokio::pin!(connect);
        let connected = loop {
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => break 'connections,
                _ = wake.notified() => if !shared.needed(conn) { break 'connections },
                result = &mut connect => break result,
            }
        };
        match connected {
            Ok(session) => {
                failures = 0;
                sessions += 1;
                shared.ready(conn, sessions);
                let end = run_session(&shared, conn, &wake, &mut stop, session, sessions).await;
                shared.disconnect(conn);
                if let SessionEnd::Exit = end {
                    break;
                }
            }
            Err(_) => failures += 1,
        }
        let backoff = tokio::time::sleep(Duration::from_millis(
            (100_u64 << failures.min(6)).min(5_000),
        ));
        tokio::pin!(backoff);
        loop {
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => break 'connections,
                _ = wake.notified() => if !shared.needed(conn) { break 'connections },
                _ = &mut backoff => break,
            }
        }
    }
    shared.retire(conn);
    if conn == Conn::Main {
        shared.main_running.store(false, Ordering::Release);
        if shared.demands.load(Ordering::Acquire) > 0 {
            shared.ensure_main();
        }
    }
}

async fn run_session(
    shared: &Arc<Shared>,
    conn: Conn,
    wake: &Notify,
    stop: &mut watch::Receiver<bool>,
    session: TransportSession,
    attempt: u64,
) -> SessionEnd {
    let TransportSession {
        writer,
        mut incoming,
    } = session;
    let mut authenticating: Option<BoxFuture<Result<Event, String>>> = None;
    let end = 'session: loop {
        while let Some(frame) = shared.next_outbound(conn) {
            let written = writer.write(frame.clone());
            tokio::pin!(written);
            let written = loop {
                tokio::select! {
                    biased;
                    _ = stop.wait_for(|stopped| *stopped) => break 'session SessionEnd::Exit,
                    _ = wake.notified() => {
                        if !shared.needed(conn) {
                            break 'session SessionEnd::Exit;
                        }
                    }
                    written = &mut written => break written,
                }
            };
            if written.is_err() {
                break 'session SessionEnd::Lost;
            }
            shared.written(conn, &frame);
        }
        if authenticating.is_none()
            && let Some((challenge, required)) = shared.auth_wanted(conn)
        {
            let relay = Arc::clone(shared);
            authenticating = Some(Box::pin(async move {
                relay.authenticate(attempt, challenge, required).await
            }));
        }
        let deadline = shared.next_deadline(conn);
        let flush_at = shared.next_flush(conn);
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => break SessionEnd::Exit,
            _ = wake.notified() => if !shared.needed(conn) { break SessionEnd::Exit },
            result = async { authenticating.as_mut().expect("guarded AUTH").as_mut().await }, if authenticating.is_some() => {
                authenticating = None;
                shared.auth_result(conn, result);
            }
            _ = async { tokio::time::sleep_until(deadline.expect("guarded deadline")).await }, if deadline.is_some() => {
                shared.expire(conn);
            }
            _ = async { tokio::time::sleep_until(flush_at.expect("guarded flush")).await }, if flush_at.is_some() => {
                shared.flush();
            }
            frame = incoming.recv() => match frame {
                Some(Ok(frame)) => shared.on_frame(conn, frame),
                Some(Err(_)) | None => break SessionEnd::Lost,
            }
        }
    };
    writer.close().await;
    end
}

#[cfg(test)]
mod cover_tests {
    use nostr::prelude::{Keys, Timestamp};

    use super::*;

    fn ids() -> (EventId, EventId, EventId) {
        (
            EventId::from_byte_array([1; 32]),
            EventId::from_byte_array([2; 32]),
            EventId::from_byte_array([3; 32]),
        )
    }

    fn authors() -> (PublicKey, PublicKey, PublicKey) {
        (
            Keys::generate().public_key(),
            Keys::generate().public_key(),
            Keys::generate().public_key(),
        )
    }

    #[test]
    fn covers_equal_filters_with_limit() {
        let filter = Filter::new().kind(Kind::TextNote).limit(20);
        assert_eq!(covers(&filter, &filter), Cover::All);
    }

    #[test]
    fn covers_nothing_with_unequal_limits() {
        let open = Filter::new().kind(Kind::TextNote).limit(20);
        let new = Filter::new().kind(Kind::TextNote).limit(21);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_when_equal_limits_have_differing_values() {
        let (alice, bob, _) = authors();
        let open = Filter::new()
            .kind(Kind::TextNote)
            .authors([alice, bob])
            .limit(20);
        let new = Filter::new().kind(Kind::TextNote).author(bob).limit(20);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_ids_for_superset_and_partial_overlap() {
        let (a, b, c) = ids();
        let open = Filter::new().ids([a, b]);
        assert_eq!(covers(&open, &Filter::new().id(b)), Cover::All);
        assert_eq!(
            covers(&open, &Filter::new().ids([b, c])),
            Cover::Values(Values::Ids(BTreeSet::from([b])))
        );
    }

    #[test]
    fn covers_authors_for_superset_and_partial_overlap() {
        let (alice, bob, carol) = authors();
        let open = Filter::new().authors([alice, bob]);
        assert_eq!(covers(&open, &Filter::new().author(bob)), Cover::All);
        assert_eq!(
            covers(&open, &Filter::new().authors([bob, carol])),
            Cover::Values(Values::Authors(BTreeSet::from([bob])))
        );
    }

    #[test]
    fn covers_kinds_for_superset_and_partial_overlap() {
        let open = Filter::new().kinds([Kind::Metadata, Kind::TextNote]);
        assert_eq!(
            covers(&open, &Filter::new().kind(Kind::TextNote)),
            Cover::All
        );
        assert_eq!(
            covers(
                &open,
                &Filter::new().kinds([Kind::TextNote, Kind::Reaction])
            ),
            Cover::Values(Values::Kinds(BTreeSet::from([Kind::TextNote])))
        );
    }

    #[test]
    fn covers_tag_values_for_superset_and_partial_overlap() {
        let tag = SingleLetterTag::LOWERCASE_E;
        let open = Filter::new().custom_tags(tag, ["a", "b"]);
        assert_eq!(
            covers(&open, &Filter::new().custom_tag(tag, "b")),
            Cover::All
        );
        assert_eq!(
            covers(&open, &Filter::new().custom_tags(tag, ["b", "c"])),
            Cover::Values(Values::Tag(tag, BTreeSet::from(["b".into()])))
        );
    }

    #[test]
    fn covers_nothing_when_another_set_constraint_is_missing() {
        let (alice, bob, _) = authors();
        let open = Filter::new().kind(Kind::TextNote).authors([alice, bob]);
        let new = Filter::new().kind(Kind::TextNote);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_with_different_since() {
        let (alice, _, _) = authors();
        let open = Filter::new().author(alice);
        let new = Filter::new().author(alice).since(Timestamp::from_secs(1));
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_with_different_until() {
        let (alice, _, _) = authors();
        let open = Filter::new().author(alice);
        let new = Filter::new().author(alice).until(Timestamp::from_secs(1));
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_when_two_set_fields_differ() {
        let (alice, bob, _) = authors();
        let open = Filter::new().kind(Kind::TextNote).author(alice);
        let new = Filter::new()
            .kinds([Kind::TextNote, Kind::Reaction])
            .authors([alice, bob]);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_a_narrower_filter_that_adds_a_constraint() {
        let (alice, _, _) = authors();
        let open = Filter::new().kind(Kind::TextNote);
        let new = Filter::new().kind(Kind::TextNote).author(alice);
        assert_eq!(covers(&open, &new), Cover::All);
    }

    #[test]
    fn covers_a_subset_on_every_constrained_field() {
        let (alice, bob, _) = authors();
        let open = Filter::new()
            .kinds([Kind::Metadata, Kind::TextNote])
            .authors([alice, bob]);
        let new = Filter::new().kind(Kind::TextNote).author(alice);
        assert_eq!(covers(&open, &new), Cover::All);
    }

    #[test]
    fn covers_the_shared_part_of_one_field_when_others_are_contained() {
        let (alice, bob, carol) = authors();
        let open = Filter::new()
            .kinds([Kind::Metadata, Kind::TextNote])
            .authors([alice, bob]);
        let new = Filter::new()
            .kind(Kind::TextNote)
            .authors([bob, carol])
            .hashtag("fava");
        assert_eq!(
            covers(&open, &new),
            Cover::Values(Values::Authors(BTreeSet::from([bob])))
        );
    }

    #[test]
    fn covers_nothing_when_a_field_is_disjoint_beside_a_contained_one() {
        let (alice, bob, _) = authors();
        let open = Filter::new().kind(Kind::TextNote).author(alice);
        let new = Filter::new().kind(Kind::TextNote).author(bob);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_with_equal_limits_only_when_filters_differ() {
        let open = Filter::new().kind(Kind::TextNote).limit(20);
        let new = Filter::new().kind(Kind::TextNote).hashtag("fava").limit(20);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_when_since_or_until_differ_on_a_superset() {
        let (alice, _, _) = authors();
        let open = Filter::new()
            .kind(Kind::TextNote)
            .since(Timestamp::from_secs(1));
        let new = Filter::new().kind(Kind::TextNote).author(alice);
        assert_eq!(covers(&open, &new), Cover::Nothing);
        let open = Filter::new().kind(Kind::TextNote);
        let new = Filter::new()
            .kind(Kind::TextNote)
            .author(alice)
            .until(Timestamp::from_secs(9));
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_a_superset_with_equal_since_and_until() {
        let (alice, _, _) = authors();
        let window = |filter: Filter| {
            filter
                .since(Timestamp::from_secs(1))
                .until(Timestamp::from_secs(9))
        };
        let open = window(Filter::new().kind(Kind::TextNote));
        let new = window(Filter::new().kind(Kind::TextNote).author(alice));
        assert_eq!(covers(&open, &new), Cover::All);
    }

    #[test]
    fn covers_nothing_for_an_empty_intersection() {
        let (a, b, _) = ids();
        assert_eq!(
            covers(&Filter::new().id(a), &Filter::new().id(b)),
            Cover::Nothing
        );
    }
}
