//! One relay: its connections while something needs them, and what it said.
//!
//! Every [`Relay`] handle, and every REQ, count, send and notice stream made
//! from one, keeps the relay connected. A connection actor writes what the
//! relay should be told and routes what it answers. Each REQ on the wire
//! (a "wire") has an ordered pipeline that stores each event in the cache
//! before handing it to readers, and hands on `EOSE` only after the events
//! before it. Readers are the `Req` streams; several readers can share wires.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use fava_events::RelayUrl;
use fava_live::{Live, Value};
use futures_util::Stream;
use nostr::prelude::{
    Event, EventId, Filter, MatchEventOptions, PublicKey, SingleLetterTag, Timestamp,
};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::context::{ContextInner, DocumentState, EventAcceptance, RelayContext};
use crate::transport::{BoxFuture, TransportSession};
use crate::wire::{InboundFrame, OutboundFrame};

/// What a relay sent for a REQ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReqItem {
    /// An event, already offered to the event cache.
    Event(Arc<Event>),
    /// The relay has sent everything it had stored.
    Eose,
    /// The relay closed the REQ with this message; nothing follows.
    Closed(String),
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
    /// Bumped when a new challenge replaces the one being answered, so an
    /// answer to the old challenge is dropped.
    generation: u64,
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
            generation: 0,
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

struct Wire {
    /// What is on the wire: `asked`, plus the `since` of a merge.
    filters: Vec<Filter>,
    /// What its readers asked for. The events before a merge's `since` were
    /// received before the merge, so a new reader matches against this.
    asked: Vec<Filter>,
    readers: BTreeSet<u64>,
    eosed: bool,
    awaiting_auth: Option<String>,
    pipeline: mpsc::UnboundedSender<PipelineItem>,
}

struct Reader {
    filters: Vec<Filter>,
    wires: BTreeSet<u64>,
    items: mpsc::UnboundedSender<ReqItem>,
    eose_sent: bool,
    /// Events yielded on the current connection, so none is yielded twice.
    seen: HashSet<EventId>,
    /// Set while the events already received are read back from the cache;
    /// live events wait in `held` meanwhile.
    replaying: bool,
    held: Vec<Arc<Event>>,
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
    wires: BTreeMap<u64, Wire>,
    readers: BTreeMap<u64, Reader>,
    sends: BTreeMap<u64, SendOp>,
    counts: BTreeMap<u64, CountOp>,
    notices: Vec<mpsc::UnboundedSender<String>>,
    conns: BTreeMap<Conn, ConnState>,
    /// Authors whose AUTH the policy declined or that could not be signed on
    /// the relay's current connection: their sends are refused, not retried
    /// on another connection.
    declined_authors: BTreeSet<PublicKey>,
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
    context: Arc<ContextInner>,
    state: Mutex<State>,
    connected: Value<bool>,
    demanded: AtomicBool,
}

struct RelayInner {
    shared: Arc<Shared>,
}

impl Drop for RelayInner {
    fn drop(&mut self) {
        self.shared.demanded.store(false, Ordering::Release);
        let state = self.shared.lock();
        for conn in state.conns.values() {
            conn.wake.notify_one();
        }
    }
}

/// One relay. Holding it, or anything made from it, keeps the relay
/// connected: connecting if needed and reconnecting after a drop.
#[derive(Clone)]
pub struct Relay {
    inner: Arc<RelayInner>,
}

/// A relay handle that does not keep the relay connected.
#[derive(Clone)]
pub struct WeakRelay(Weak<RelayInner>);

impl WeakRelay {
    pub fn upgrade(&self) -> Option<Relay> {
        self.0.upgrade().map(|inner| Relay { inner })
    }
}

fn sub_id(id: u64) -> String {
    format!("fava-{id}")
}

fn count_id(id: u64) -> String {
    format!("fava-count-{id}")
}

enum Subscription {
    Wire(u64),
    Count(u64),
}

fn parse_sub(subscription: &str) -> Option<Subscription> {
    if let Some(id) = subscription.strip_prefix("fava-count-") {
        id.parse().ok().map(Subscription::Count)
    } else {
        subscription
            .strip_prefix("fava-")?
            .parse()
            .ok()
            .map(Subscription::Wire)
    }
}

fn auth_required(message: &str) -> bool {
    message
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "auth-required")
}

/// Matching without NIP-50: which events answer a search is the relay's call.
fn matches_any(filters: &[Filter], event: &Event) -> bool {
    let options = MatchEventOptions {
        nip50: false,
        ..MatchEventOptions::new()
    };
    filters
        .iter()
        .any(|filter| filter.match_event(event, options))
}

impl Relay {
    /// A relay with its own connection. Apps get relays from a pool, which
    /// shares one per URL.
    pub fn connect(context: &RelayContext, url: RelayUrl) -> Relay {
        let mut state = State::default();
        state.conns.insert(Conn::Main, ConnState::new());
        let shared = Arc::new(Shared {
            url,
            context: Arc::clone(&context.inner),
            state: Mutex::new(state),
            connected: Value::new(false),
            demanded: AtomicBool::new(true),
        });
        if !context.inner.is_shutdown() {
            context
                .inner
                .tasks
                .spawn(run_conn(Arc::clone(&shared), Conn::Main));
        }
        Relay {
            inner: Arc::new(RelayInner { shared }),
        }
    }

    fn shared(&self) -> &Arc<Shared> {
        &self.inner.shared
    }

    pub fn url(&self) -> &RelayUrl {
        &self.shared().url
    }

    pub fn downgrade(&self) -> WeakRelay {
        WeakRelay(Arc::downgrade(&self.inner))
    }

    /// True while the relay's connection is open.
    pub fn connected(&self) -> Live<bool> {
        self.shared().connected.live()
    }

    /// Streams what the relay sends for these filters.
    pub fn req(&self, filters: impl IntoIterator<Item = Filter>) -> Req {
        let filters: Vec<Filter> = filters.into_iter().collect();
        let (items, receiver) = mpsc::unbounded_channel();
        let shared = self.shared();
        let (reader, replay) = shared.add_reader(filters.clone(), items);
        if replay {
            let stored = shared.context.seen_on(&shared.url, &filters);
            shared.finish_replay(reader, stored);
        }
        Req {
            relay: self.clone(),
            reader,
            items: receiver,
        }
    }

    /// A REQ carrying NIP-50 search text on every filter. It yields what the
    /// relay returns, however the relay matched it.
    pub fn search(&self, text: &str, filters: impl IntoIterator<Item = Filter>) -> Req {
        self.req(filters.into_iter().map(|filter| filter.search(text)))
    }

    /// Asks the relay for a NIP-45 count.
    pub fn count(
        &self,
        filters: impl IntoIterator<Item = Filter>,
    ) -> impl Future<Output = Result<Count, String>> + Send + 'static {
        let (answer, receiver) = oneshot::channel();
        let id = self
            .shared()
            .add_count(filters.into_iter().collect(), answer);
        let guard = Operation {
            relay: self.clone(),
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
        let (answer, receiver) = oneshot::channel();
        let id = self.shared().add_send(event, answer);
        let guard = Operation {
            relay: self.clone(),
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
        self.shared().context.document(&self.shared().url)
    }

    /// Streams the text of each `NOTICE` the relay sends from now on.
    pub fn notices(&self) -> Notices {
        let (sender, items) = mpsc::unbounded_channel();
        self.shared().lock().notices.push(sender);
        Notices {
            _relay: self.clone(),
            items,
        }
    }
}

/// Removes an unfinished send or count when its future is dropped.
struct Operation {
    relay: Relay,
    id: u64,
    count: bool,
}

impl Drop for Operation {
    fn drop(&mut self) {
        let mut state = self.relay.shared().lock();
        if self.count {
            state.counts.remove(&self.id);
        } else {
            state.sends.remove(&self.id);
        }
    }
}

/// What a relay sends for one REQ. Ends after [`ReqItem::Closed`].
pub struct Req {
    relay: Relay,
    reader: u64,
    items: mpsc::UnboundedReceiver<ReqItem>,
}

impl Req {
    pub async fn next(&mut self) -> Option<ReqItem> {
        self.items.recv().await
    }
}

impl Stream for Req {
    type Item = ReqItem;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut TaskContext<'_>) -> Poll<Option<ReqItem>> {
        self.items.poll_recv(context)
    }
}

impl Drop for Req {
    fn drop(&mut self) {
        self.relay.shared().remove_reader(self.reader);
    }
}

/// The relay's `NOTICE` messages.
pub struct Notices {
    _relay: Relay,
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

/// The set fields a REQ can grow in.
#[derive(Clone, Copy)]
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

/// `new`'s values minus `old`'s in `field`, if `new` only adds values there.
fn added(old: &Filter, new: &Filter, field: Field) -> Option<Filter> {
    fn grown<T: Ord + Clone>(old: &BTreeSet<T>, new: &BTreeSet<T>) -> Option<BTreeSet<T>> {
        (old.is_subset(new) && old.len() < new.len())
            .then(|| new.difference(old).cloned().collect())
    }
    if without(old, field) != without(new, field) {
        return None;
    }
    let mut difference = new.clone();
    match field {
        Field::Ids => difference.ids = Some(grown(old.ids.as_ref()?, new.ids.as_ref()?)?),
        Field::Authors => {
            difference.authors = Some(grown(old.authors.as_ref()?, new.authors.as_ref()?)?)
        }
        Field::Kinds => difference.kinds = Some(grown(old.kinds.as_ref()?, new.kinds.as_ref()?)?),
        Field::Tag(tag) => {
            let values = grown(old.generic_tags.get(&tag)?, new.generic_tags.get(&tag)?)?;
            difference.generic_tags.insert(tag, values);
        }
    }
    Some(difference)
}

fn union(into: &mut Filter, other: &Filter, field: Field) {
    match field {
        Field::Ids => into
            .ids
            .get_or_insert_default()
            .extend(other.ids.iter().flatten().copied()),
        Field::Authors => into
            .authors
            .get_or_insert_default()
            .extend(other.authors.iter().flatten().copied()),
        Field::Kinds => into
            .kinds
            .get_or_insert_default()
            .extend(other.kinds.iter().flatten().copied()),
        Field::Tag(tag) => into
            .generic_tags
            .entry(tag)
            .or_default()
            .extend(other.generic_tags.get(&tag).into_iter().flatten().cloned()),
    }
}

/// Only open-ended filters grow or merge: a limit or an end changes what the
/// relay returns.
fn growable(filters: &[Filter]) -> Option<&Filter> {
    match filters {
        [filter] if filter.limit.is_none() && filter.until.is_none() && filter.search.is_none() => {
            Some(filter)
        }
        _ => None,
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("relay state poisoned")
    }

    fn open_wire(self: &Arc<Self>, state: &mut State, filters: Vec<Filter>) -> u64 {
        self.open_merged_wire(state, filters.clone(), filters)
    }

    fn open_merged_wire(
        self: &Arc<Self>,
        state: &mut State,
        asked: Vec<Filter>,
        filters: Vec<Filter>,
    ) -> u64 {
        let id = state.id();
        let (pipeline, items) = mpsc::unbounded_channel();
        if !self.context.is_shutdown() {
            // Events are checked against what readers asked for, not the
            // merge's `since`: which older events to send is the relay's call.
            self.context
                .tasks
                .spawn(run_pipeline(Arc::clone(self), id, asked.clone(), items));
        }
        state.main().queue(OutboundFrame::Req {
            subscription_id: sub_id(id),
            filters: filters.clone(),
        });
        state.wires.insert(
            id,
            Wire {
                filters,
                asked,
                readers: BTreeSet::new(),
                eosed: false,
                awaiting_auth: None,
                pipeline,
            },
        );
        id
    }

    /// Attaches a reader: to an open wire with the same filters, to an open
    /// wire it only grows plus a wire for what it adds, or to a new wire.
    /// Returns whether it must first be given what those wires already got.
    fn add_reader(
        self: &Arc<Self>,
        filters: Vec<Filter>,
        items: mpsc::UnboundedSender<ReqItem>,
    ) -> (u64, bool) {
        let mut state = self.lock();
        let id = state.id();
        let open = |wire: &Wire| wire.awaiting_auth.is_none();
        let same = state
            .wires
            .iter()
            .find(|(_, wire)| open(wire) && wire.asked == filters)
            .map(|(id, _)| *id);
        let grown = || {
            let filter = growable(&filters)?;
            state.wires.iter().find_map(|(id, wire)| {
                let old = growable(&wire.asked).filter(|_| open(wire))?;
                fields(filter)
                    .into_iter()
                    .find_map(|field| added(old, filter, field))
                    .map(|difference| (*id, difference))
            })
        };
        let (wires, joined) = if let Some(wire) = same {
            (BTreeSet::from([wire]), true)
        } else if let Some((wire, difference)) = grown() {
            let fresh = self.open_wire(&mut state, vec![difference]);
            (BTreeSet::from([wire, fresh]), true)
        } else {
            (
                BTreeSet::from([self.open_wire(&mut state, filters.clone())]),
                false,
            )
        };
        for wire in &wires {
            state
                .wires
                .get_mut(wire)
                .expect("attached wire")
                .readers
                .insert(id);
        }
        state.readers.insert(
            id,
            Reader {
                filters,
                wires,
                items,
                eose_sent: false,
                seen: HashSet::new(),
                replaying: joined,
                held: Vec::new(),
            },
        );
        if self.context.is_shutdown() {
            state.readers.remove(&id);
        }
        (id, joined)
    }

    /// Gives a joining reader the events its wires already received, then
    /// what arrived meanwhile, then EOSE if its wires have all sent it.
    fn finish_replay(&self, reader: u64, stored: Vec<Arc<Event>>) {
        let mut state = self.lock();
        let State { readers, wires, .. } = &mut *state;
        let Some(reader) = readers.get_mut(&reader) else {
            return;
        };
        let held = std::mem::take(&mut reader.held);
        for event in stored.into_iter().chain(held) {
            if reader.seen.insert(event.id) {
                let _ = reader.items.send(ReqItem::Event(event));
            }
        }
        reader.replaying = false;
        if reader.wires.iter().all(|wire| wires[wire].eosed) {
            reader.eose_sent = true;
            let _ = reader.items.send(ReqItem::Eose);
        }
    }

    fn remove_reader(&self, reader: u64) {
        let mut state = self.lock();
        let Some(reader_state) = state.readers.remove(&reader) else {
            return;
        };
        for wire in reader_state.wires {
            Self::detach(&mut state, wire, reader);
        }
    }

    /// Takes `reader` off `wire`, closing the wire once nobody reads it.
    fn detach(state: &mut State, wire: u64, reader: u64) {
        let unread = state.wires.get_mut(&wire).is_some_and(|open| {
            open.readers.remove(&reader);
            open.readers.is_empty()
        });
        if unread {
            state.wires.remove(&wire);
            state.main().queue(OutboundFrame::Close {
                subscription_id: sub_id(wire),
            });
        }
    }

    /// Hands a stored event to every reader whose filters it matches.
    fn deliver(&self, event: Arc<Event>) {
        let mut state = self.lock();
        for reader in state.readers.values_mut() {
            if !matches_any(&reader.filters, &event) {
                continue;
            }
            if reader.replaying {
                reader.held.push(Arc::clone(&event));
            } else if reader.seen.insert(event.id) {
                let _ = reader.items.send(ReqItem::Event(Arc::clone(&event)));
            }
        }
    }

    fn eose(self: &Arc<Self>, wire: u64) {
        let mut state = self.lock();
        let State { wires, readers, .. } = &mut *state;
        let Some(open) = wires.get_mut(&wire) else {
            return;
        };
        open.eosed = true;
        for id in open.readers.clone() {
            let reader = readers.get_mut(&id).expect("wire reader");
            if !reader.replaying
                && !reader.eose_sent
                && reader.wires.iter().all(|wire| wires[wire].eosed)
            {
                reader.eose_sent = true;
                let _ = reader.items.send(ReqItem::Eose);
            }
        }
        self.merge(&mut state, wire);
    }

    /// Replaces wires of one shape that have all sent EOSE with one wire for
    /// all their values, asking only for what is new from now on.
    fn merge(self: &Arc<Self>, state: &mut State, wire: u64) {
        let Some(filter) = growable(&state.wires[&wire].asked).cloned() else {
            return;
        };
        let mergeable = |open: &Wire| open.eosed && open.awaiting_auth.is_none();
        for field in fields(&filter) {
            let shape = without(&filter, field);
            let group: Vec<u64> = state
                .wires
                .iter()
                .filter(|(_, open)| {
                    mergeable(open)
                        && growable(&open.asked).is_some_and(|other| {
                            fields(other).iter().any(|f| same_field(*f, field))
                                && without(other, field) == shape
                        })
                })
                .map(|(id, _)| *id)
                .collect();
            if group.len() < 2 {
                continue;
            }
            let mut asked = shape.clone();
            for id in &group {
                union(&mut asked, &state.wires[id].asked[0], field);
            }
            let mut merged = asked.clone();
            let now = Timestamp::now();
            if merged.since.is_none_or(|since| since < now) {
                merged.since = Some(now);
            }
            let fresh = self.open_merged_wire(state, vec![asked], vec![merged]);
            let mut readers = BTreeSet::new();
            for id in &group {
                let old = state.wires.remove(id).expect("merged wire");
                readers.extend(old.readers);
                state.main().queue(OutboundFrame::Close {
                    subscription_id: sub_id(*id),
                });
            }
            for reader in &readers {
                let reader = state.readers.get_mut(reader).expect("merged reader");
                reader.wires.retain(|wire| !group.contains(wire));
                reader.wires.insert(fresh);
            }
            state.wires.get_mut(&fresh).expect("merged wire").readers = readers;
            return;
        }
    }

    /// The relay closed `wire`: its readers get the message and end.
    fn close_wire(&self, wire: u64, message: String) {
        let mut state = self.lock();
        let Some(closed) = state.wires.remove(&wire) else {
            return;
        };
        for id in closed.readers {
            let Some(reader) = state.readers.remove(&id) else {
                continue;
            };
            let _ = reader.items.send(ReqItem::Closed(message.clone()));
            for other in reader.wires {
                if other != wire {
                    Self::detach(&mut state, other, id);
                }
            }
        }
    }

    fn add_count(
        &self,
        filters: Vec<Filter>,
        answer: oneshot::Sender<Result<Count, String>>,
    ) -> u64 {
        let mut state = self.lock();
        let id = state.id();
        if self.context.is_shutdown() {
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
        if self.context.is_shutdown() {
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

fn same_field(left: Field, right: Field) -> bool {
    match (left, right) {
        (Field::Ids, Field::Ids)
        | (Field::Authors, Field::Authors)
        | (Field::Kinds, Field::Kinds) => true,
        (Field::Tag(left), Field::Tag(right)) => left == right,
        _ => false,
    }
}

/// Stores each event before handing it on, and hands on `EOSE` or `CLOSED`
/// only after the events before it.
async fn run_pipeline(
    shared: Arc<Shared>,
    wire: u64,
    filters: Vec<Filter>,
    mut items: mpsc::UnboundedReceiver<PipelineItem>,
) {
    while let Some(item) = items.recv().await {
        match item {
            PipelineItem::Event(event) => {
                if !matches_any(&filters, &event) {
                    continue;
                }
                let acceptance = shared
                    .context
                    .accept(shared.url.clone(), event.clone())
                    .await;
                if matches!(acceptance, EventAcceptance::Invalid(_)) {
                    continue;
                }
                shared.deliver(Arc::new(event));
            }
            PipelineItem::Eose => shared.eose(wire),
            PipelineItem::Closed(message) => shared.close_wire(wire, message),
        }
    }
}

enum Waiting {
    Wire(u64, String),
    Count(u64),
    Send(u64),
}

impl Shared {
    fn needed(&self, conn: Conn) -> bool {
        if !self.demanded.load(Ordering::Acquire) || self.context.is_shutdown() {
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
    fn ready(&self, conn: Conn, sessions: u64) {
        {
            let mut state = self.lock();
            let State {
                wires,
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
            current.generation += 1;
            current.outbound.clear();
            if conn == Conn::Main {
                declined_authors.clear();
                for (id, wire) in wires.iter_mut() {
                    wire.awaiting_auth = None;
                    current.outbound.push_back(OutboundFrame::Req {
                        subscription_id: sub_id(*id),
                        filters: wire.filters.clone(),
                    });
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
            let _ = self.connected.set(true);
            self.context.connected(&self.url);
        }
    }

    fn disconnect(&self, conn: Conn) {
        {
            let mut state = self.lock();
            let State {
                wires,
                readers,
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
                for wire in wires.values_mut() {
                    wire.eosed = false;
                }
                for reader in readers.values_mut() {
                    reader.eose_sent = false;
                    reader.seen.clear();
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
            let _ = self.connected.set(false);
        }
    }

    /// The connection actor is ending: a relay nobody holds, fava shutting
    /// down, or an author connection with no sends left.
    fn retire(self: &Arc<Self>, conn: Conn) {
        let mut state = self.lock();
        let stopping = self.context.is_shutdown() || !self.demanded.load(Ordering::Acquire);
        if let Conn::Author(_) = conn {
            let sends_left = state.sends.values().any(|send| send.conn == conn);
            if sends_left && !stopping {
                self.context.tasks.spawn(run_conn(Arc::clone(self), conn));
                return;
            }
            state.conns.remove(&conn);
        }
        if stopping {
            state.wires.clear();
            state.readers.clear();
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
        let deadline = Instant::now() + self.context.reply_timeout;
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
                if let Some(Subscription::Count(id)) = parse_sub(subscription_id)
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
    /// connection answers as the author of a send on it, if any; otherwise
    /// the policy chooses, and is asked that only once per connection.
    fn auth_wanted(&self, conn: Conn) -> Option<(u64, String, Option<PublicKey>)> {
        let mut state = self.lock();
        let sender = state
            .sends
            .values()
            .filter(|send| {
                send.conn == conn && !state.declined_authors.contains(&send.event.pubkey)
            })
            .min_by_key(|send| send.awaiting_auth.is_none())
            .map(|send| send.event.pubkey);
        // Without a send to authenticate for, the main connection asks only
        // if it has REQs or counts whose answers could depend on it.
        let reads = !state.wires.is_empty() || !state.counts.is_empty();
        let current = state.conns.get_mut(&conn)?;
        if !matches!(current.auth, Auth::None) {
            return None;
        }
        let required = match conn {
            Conn::Main => sender,
            Conn::Author(author) => Some(author),
        };
        if required.is_none() && (current.declined || !reads) {
            return None;
        }
        let challenge = current.challenge.clone()?;
        current.auth = Auth::Running;
        current.required = required;
        Some((current.generation, challenge, required))
    }

    fn auth_generation(&self, conn: Conn) -> Option<u64> {
        self.lock()
            .conns
            .get(&conn)
            .map(|current| current.generation)
    }

    fn auth_result(&self, conn: Conn, generation: u64, result: Result<Event, String>) {
        let mut state = self.lock();
        let Some(current) = state.conns.get_mut(&conn) else {
            return;
        };
        if current.generation != generation {
            // Answered a challenge the relay has since replaced.
            return;
        }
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
            for (id, wire) in &mut state.wires {
                if let Some(message) = wire.awaiting_auth.take() {
                    waiting.push(Waiting::Wire(*id, message));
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
                Waiting::Wire(id, message) => {
                    self.close_wire(id, refusal.clone().unwrap_or(message));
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
                    // A new challenge replaces the old one: an AUTH being
                    // prepared or sent for the old one no longer counts, and
                    // the new one is answered when the policy agrees.
                    if matches!(current.auth, Auth::Running | Auth::Sent(..)) {
                        current.auth = Auth::None;
                        current.required = None;
                        current.generation += 1;
                    }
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
                if let Some(Subscription::Count(id)) = parse_sub(&subscription_id) {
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
        if let Some(Subscription::Wire(id)) = parse_sub(subscription)
            && let Some(wire) = self.lock().wires.get(&id)
        {
            let _ = wire.pipeline.send(item);
        }
    }

    fn on_closed(&self, conn: Conn, subscription: &str, message: String) {
        if conn != Conn::Main {
            return;
        }
        let mut state = self.lock();
        let can_authenticate = auth_required(&message) && state.main().can_authenticate();
        match parse_sub(subscription) {
            Some(Subscription::Wire(id)) => {
                let Some(wire) = state.wires.get_mut(&id) else {
                    return;
                };
                if can_authenticate {
                    wire.awaiting_auth = Some(message);
                    state.main().wake.notify_one();
                } else {
                    let _ = wire.pipeline.send(PipelineItem::Closed(message));
                }
            }
            Some(Subscription::Count(id)) => {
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
            wires,
            counts,
            sends,
            conns,
            ..
        } = state;
        let current = conns.get_mut(&conn).expect("authenticated connection");
        if conn == Conn::Main {
            // Every open REQ is asked again: its answer before AUTH may have
            // left out what only an authenticated connection may see.
            for (id, wire) in wires.iter_mut() {
                wire.awaiting_auth = None;
                current.queue(OutboundFrame::Req {
                    subscription_id: sub_id(*id),
                    filters: wire.filters.clone(),
                });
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
        if !self.context.is_shutdown() {
            self.context.tasks.spawn(run_conn(Arc::clone(self), conn));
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
    let mut stop = shared.context.stop.subscribe();
    let mut failures = 0_u32;
    let mut sessions = 0_u64;
    'connections: loop {
        if !shared.needed(conn) {
            break;
        }
        let connect = shared.context.transport.connect(shared.url.clone());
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
    let mut authenticating: Option<(u64, BoxFuture<Result<Event, String>>)> = None;
    let end = 'session: loop {
        while let Some(frame) = shared.next_outbound(conn) {
            let written = tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => break 'session SessionEnd::Exit,
                written = writer.write(frame.clone()) => written,
            };
            if written.is_err() {
                break 'session SessionEnd::Lost;
            }
            shared.written(conn, &frame);
        }
        // An answer being prepared for a challenge the relay replaced is dropped.
        if authenticating
            .as_ref()
            .is_some_and(|(generation, _)| Some(*generation) != shared.auth_generation(conn))
        {
            authenticating = None;
        }
        if authenticating.is_none()
            && let Some((generation, challenge, required)) = shared.auth_wanted(conn)
        {
            let context = Arc::clone(&shared.context);
            let relay = shared.url.clone();
            authenticating = Some((
                generation,
                Box::pin(async move {
                    context
                        .authenticate(relay, attempt, challenge, required)
                        .await
                }),
            ));
        }
        let deadline = shared.next_deadline(conn);
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => break SessionEnd::Exit,
            _ = wake.notified() => if !shared.needed(conn) { break SessionEnd::Exit },
            result = async { authenticating.as_mut().expect("guarded AUTH").1.as_mut().await }, if authenticating.is_some() => {
                let (generation, _) = authenticating.take().expect("guarded AUTH");
                shared.auth_result(conn, generation, result);
            }
            _ = async { tokio::time::sleep_until(deadline.expect("guarded deadline")).await }, if deadline.is_some() => {
                shared.expire(conn);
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
