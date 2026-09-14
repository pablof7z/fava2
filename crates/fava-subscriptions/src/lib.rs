//! Subscriptions as streams over the event cache.
//!
//! A subscription watches the cache for its filters and overlays the app's
//! unsigned publications. Its results are computed when read, from the
//! current value of every live filter field, so they never mix old and new
//! inputs. A task per subscription keeps the network in step: it routes the
//! current request, holds a REQ for each routed relay and filter, and reports
//! each relay's EOSE and CLOSED. Relays only bring events into the cache.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

use fava_event_store::EventStore;
use fava_events::{Change, EventRecord, Events, Source, Watch};
use fava_live::{Input, Live, Value};
use fava_relay::ReqItem;
use fava_relay_pools::RelayPool;
use fava_routing::{Route, RouteRequest, RoutedRead, Routing};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{
    Event, EventId, Filter, Kind, PublicKey, RelayUrl, Signature, SingleLetterTag, Tags, Timestamp,
    UnsignedEvent,
};
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::task::TaskTracker;

/// A filter whose set fields may follow live sets.
///
/// A live field replaces the filter's own value for that field. A live set
/// that is empty makes the filter match nothing.
#[derive(Clone)]
pub struct LiveFilter {
    filter: Filter,
    ids: Option<Live<BTreeSet<EventId>>>,
    authors: Option<Live<BTreeSet<PublicKey>>>,
    kinds: Option<Live<BTreeSet<Kind>>>,
    tags: BTreeMap<SingleLetterTag, Live<BTreeSet<String>>>,
}

impl From<Filter> for LiveFilter {
    fn from(filter: Filter) -> Self {
        Self {
            filter,
            ids: None,
            authors: None,
            kinds: None,
            tags: BTreeMap::new(),
        }
    }
}

impl LiveFilter {
    pub fn ids(mut self, ids: Live<BTreeSet<EventId>>) -> Self {
        self.ids = Some(ids);
        self
    }

    pub fn authors(mut self, authors: Live<BTreeSet<PublicKey>>) -> Self {
        self.authors = Some(authors);
        self
    }

    pub fn kinds(mut self, kinds: Live<BTreeSet<Kind>>) -> Self {
        self.kinds = Some(kinds);
        self
    }

    pub fn tag(mut self, tag: SingleLetterTag, values: Live<BTreeSet<String>>) -> Self {
        self.tags.insert(tag, values);
        self
    }

    fn inputs(&self) -> Vec<Input> {
        let mut inputs = Vec::new();
        inputs.extend(self.ids.iter().map(Input::from));
        inputs.extend(self.authors.iter().map(Input::from));
        inputs.extend(self.kinds.iter().map(Input::from));
        inputs.extend(self.tags.values().map(Input::from));
        inputs
    }

    /// The filter as it stands now, or `None` if a live set is empty.
    fn current(&self) -> Option<Filter> {
        fn set<T: Clone + Ord>(live: &Live<BTreeSet<T>>) -> Option<BTreeSet<T>> {
            let values = live.snapshot();
            (!values.is_empty()).then(|| (*values).clone())
        }
        let mut filter = self.filter.clone();
        if let Some(ids) = &self.ids {
            filter.ids = Some(set(ids)?);
        }
        if let Some(authors) = &self.authors {
            filter.authors = Some(set(authors)?);
        }
        if let Some(kinds) = &self.kinds {
            filter.kinds = Some(set(kinds)?);
        }
        for (tag, values) in &self.tags {
            filter.generic_tags.insert(*tag, set(values)?);
        }
        Some(filter)
    }
}

#[derive(Clone)]
enum Where {
    Routed,
    From(Live<BTreeSet<RelayUrl>>),
    OnlyFrom(Live<BTreeSet<RelayUrl>>),
}

/// What to subscribe to: filters (any of them matches), and where to ask.
#[derive(Clone)]
pub struct Request {
    filters: Vec<LiveFilter>,
    relays: Where,
    event_references: BTreeSet<Nip19Event>,
}

impl Request {
    pub fn new(filters: impl IntoIterator<Item = impl Into<LiveFilter>>) -> Self {
        Self {
            filters: filters.into_iter().map(Into::into).collect(),
            relays: Where::Routed,
            event_references: BTreeSet::new(),
        }
    }

    /// Also asks these relays, besides the routed ones.
    pub fn from(mut self, relays: Live<BTreeSet<RelayUrl>>) -> Self {
        self.relays = Where::From(relays);
        self
    }

    /// Asks only these relays; no router is consulted.
    pub fn only_from(mut self, relays: Live<BTreeSet<RelayUrl>>) -> Self {
        self.relays = Where::OnlyFrom(relays);
        self
    }

    /// NIP-19 references whose relay hints routers may use.
    pub fn event_references(mut self, references: impl IntoIterator<Item = Nip19Event>) -> Self {
        self.event_references = references.into_iter().collect();
        self
    }

    fn inputs(&self) -> Vec<Input> {
        let mut inputs: Vec<Input> = self.filters.iter().flat_map(LiveFilter::inputs).collect();
        if let Where::From(relays) | Where::OnlyFrom(relays) = &self.relays {
            inputs.push(Input::from(relays));
        }
        inputs
    }

    fn current(&self) -> Vec<Filter> {
        self.filters
            .iter()
            .filter_map(LiveFilter::current)
            .collect()
    }
}

impl From<Filter> for Request {
    fn from(filter: Filter) -> Self {
        Self::new([filter])
    }
}

impl From<LiveFilter> for Request {
    fn from(filter: LiveFilter) -> Self {
        Self::new([filter])
    }
}

impl<F: Into<LiveFilter>, const N: usize> From<[F; N]> for Request {
    fn from(filters: [F; N]) -> Self {
        Self::new(filters)
    }
}

impl<F: Into<LiveFilter>> From<Vec<F>> for Request {
    fn from(filters: Vec<F>) -> Self {
        Self::new(filters)
    }
}

/// An event in a subscription: stored and signed, or one of the app's
/// publications that is not signed yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Match {
    Signed(EventRecord),
    Unsigned(EventId, Arc<UnsignedEvent>),
}

impl Match {
    pub fn id(&self) -> EventId {
        match self {
            Match::Signed(record) => record.event().id,
            Match::Unsigned(id, _) => *id,
        }
    }

    pub fn pubkey(&self) -> PublicKey {
        match self {
            Match::Signed(record) => record.event().pubkey,
            Match::Unsigned(_, event) => event.pubkey,
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Match::Signed(record) => record.event().kind,
            Match::Unsigned(_, event) => event.kind,
        }
    }

    pub fn created_at(&self) -> Timestamp {
        match self {
            Match::Signed(record) => record.event().created_at,
            Match::Unsigned(_, event) => event.created_at,
        }
    }

    pub fn tags(&self) -> &Tags {
        match self {
            Match::Signed(record) => &record.event().tags,
            Match::Unsigned(_, event) => &event.tags,
        }
    }

    pub fn content(&self) -> &str {
        match self {
            Match::Signed(record) => &record.event().content,
            Match::Unsigned(_, event) => &event.content,
        }
    }

    pub fn is_signed(&self) -> bool {
        matches!(self, Match::Signed(_))
    }

    /// Every source from which this signed match was received.
    pub fn sources(&self) -> &BTreeSet<Source> {
        match self {
            Match::Signed(record) => record.sources(),
            Match::Unsigned(_, _) => {
                static EMPTY: std::sync::LazyLock<BTreeSet<Source>> =
                    std::sync::LazyLock::new(BTreeSet::new);
                &EMPTY
            }
        }
    }

    /// Replaceable (author, kind) or addressable (author, kind, `d`) identity.
    fn coordinate(&self) -> Option<(PublicKey, Kind, String)> {
        let kind = self.kind();
        if kind.is_replaceable() {
            Some((self.pubkey(), kind, String::new()))
        } else if kind.is_addressable() {
            let d = self.tags().identifier().unwrap_or_default().to_owned();
            Some((self.pubkey(), kind, d))
        } else {
            None
        }
    }

    /// Events' rule: newer wins; on a tie the lower id.
    fn wins_over(&self, other: &Match) -> bool {
        self.created_at() > other.created_at()
            || (self.created_at() == other.created_at() && self.id() < other.id())
    }
}

/// What a subscription yields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// An event starts matching, or a match changes (an unsigned event now
    /// signed, with the same id).
    Event(Match),
    /// An event stopped matching: deleted, replaced, or no longer selected by
    /// the request.
    Removed(EventId),
    /// The current request started asking this relay with these filters.
    RelayAdded {
        relay: RelayUrl,
        filters: Vec<Filter>,
    },
    /// The current request stopped asking this relay.
    RelayRemoved(RelayUrl),
    /// This relay has sent EOSE for every REQ the subscription has on it.
    Eose(RelayUrl),
    /// This relay closed a REQ with this message.
    Closed { relay: RelayUrl, message: String },
}

/// A routed relay's current execution status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayStatus {
    /// The relay has not connected and none of this request has run there yet.
    WaitingRelay,
    /// The current connection has not answered every open REQ with EOSE.
    Asked,
    /// Every open REQ on the current connection has answered with EOSE.
    Eosed,
    /// The relay closed every REQ, with the last message it sent.
    Closed(String),
}

impl Default for RelayStatus {
    fn default() -> Self {
        Self::WaitingRelay
    }
}

/// What this subscription asks from one relay and the relay's current reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelayReply {
    /// The route's narrowed filters, sent to this relay without recomputation.
    pub filters: Vec<Filter>,
    pub status: RelayStatus,
    /// Compatibility projection of `status == RelayStatus::Eosed`.
    pub eose: bool,
    /// The last CLOSED message from this relay, including when another REQ is open.
    pub closed: Option<String>,
}

/// A subscription's current results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results {
    pub events: BTreeMap<EventId, Match>,
    pub relays: BTreeMap<RelayUrl, RelayReply>,
    /// True when routing is settled and every routed relay is Eosed or Closed.
    pub eose: bool,
    /// The last failure reading the event cache, until a later read succeeds.
    pub error: Option<String>,
}

impl Default for Results {
    fn default() -> Self {
        Self {
            events: BTreeMap::new(),
            relays: BTreeMap::new(),
            eose: true,
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscribeError {
    /// NIP-50 search is answered by relays; use a relay handle's `search`.
    Search,
    Store(String),
}

impl std::fmt::Display for SubscribeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SubscribeError::Search => {
                formatter.write_str("search is answered by relays: use a relay's search")
            }
            SubscribeError::Store(reason) => write!(formatter, "event cache: {reason}"),
        }
    }
}

impl std::error::Error for SubscribeError {}

/// The app's unsigned publications, by event id.
pub type Unsigned = BTreeMap<EventId, Arc<UnsignedEvent>>;

trait Store: Send + Sync + 'static {
    fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), String>;
}

impl<S: EventStore> Store for Events<S> {
    fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), String> {
        Events::watch(self, filters).map_err(|error| error.to_string())
    }
}

struct Network {
    routing: Option<Routing>,
    relays: RelayPool,
}

/// Opens subscriptions.
#[derive(Clone)]
pub struct Subscriptions {
    store: Arc<dyn Store>,
    cores: Arc<Mutex<Vec<Weak<Core>>>>,
    network: Option<Arc<Network>>,
    unsigned: Option<Live<Unsigned>>,
    tasks: TaskTracker,
    stop: watch::Sender<bool>,
}

impl Subscriptions {
    /// Subscriptions over `events` only; nothing is asked of relays.
    pub fn new<S: EventStore>(events: Events<S>) -> Self {
        Self {
            store: Arc::new(events),
            cores: Arc::new(Mutex::new(Vec::new())),
            network: None,
            unsigned: None,
            tasks: TaskTracker::new(),
            stop: watch::channel(false).0,
        }
    }

    /// Asks `relays` for what subscriptions want, routed by `routing`.
    pub fn with_relays(mut self, routing: Option<Routing>, relays: RelayPool) -> Self {
        self.network = Some(Arc::new(Network { routing, relays }));
        self
    }

    /// Includes the app's unsigned publications in results.
    pub fn with_unsigned(mut self, unsigned: Live<Unsigned>) -> Self {
        self.unsigned = Some(unsigned);
        self
    }

    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        let request = request.into();
        if request
            .filters
            .iter()
            .any(|filter| filter.filter.search.is_some())
        {
            return Err(SubscribeError::Search);
        }
        let applied = request.current();
        let (watch, opening) = self
            .store
            .watch(applied.clone())
            .map_err(SubscribeError::Store)?;
        let initial_watch_changes = {
            let changes = watch.live().changes();
            (!changes.is_closed()).then_some(changes)
        };
        let replies = Value::new(0_u64);
        let watch_changes = Value::new(0_u64);
        let connected = Value::new(Vec::<Live<bool>>::new());
        let mut inputs = request.inputs();
        inputs.push(Input::from(watch_changes.live()));
        inputs.push(Input::from(replies.live()));
        inputs.push(Input::from(connected.live().all()));
        if let Some(unsigned) = &self.unsigned {
            inputs.push(Input::from(unsigned));
        }
        let (stored, coordinates) = newest_stored(opening);
        let core = Arc::new(Core {
            store: Mutex::new(Some(Arc::clone(&self.store))),
            request,
            unsigned: self.unsigned.clone(),
            inputs,
            replies,
            watch_changes,
            connected,
            state: Mutex::new(CoreState {
                network: NetworkState {
                    initialized: self.network.is_none(),
                    applied: if self.network.is_none() {
                        applied.clone()
                    } else {
                        Vec::new()
                    },
                    wanted: BTreeMap::new(),
                    open: BTreeMap::new(),
                    closed: BTreeMap::new(),
                    next_closed: 0,
                },
                applied,
                watch,
                stored,
                coordinates,
                shown: BTreeMap::new(),
                readers: BTreeMap::new(),
                next_reader: 0,
                error: None,
            }),
            released: Notify::new(),
        });
        core.sync();
        {
            let mut cores = self.cores.lock().expect("subscriptions poisoned");
            cores.retain(|core| core.strong_count() != 0);
            cores.push(Arc::downgrade(&core));
        }
        let holder = Arc::new(Holder {
            core: Arc::clone(&core),
        });
        if !*self.stop.borrow() {
            self.tasks.spawn(run_watch(
                Arc::clone(&core),
                Arc::downgrade(&holder),
                self.stop.subscribe(),
                initial_watch_changes,
            ));
        }
        if let Some(network) = &self.network
            && !*self.stop.borrow()
        {
            self.tasks.spawn(run_network(
                core,
                Arc::downgrade(&holder),
                Arc::clone(network),
                self.stop.subscribe(),
                self.tasks.clone(),
            ));
        }
        Ok(Subscription {
            holder,
            reader: None,
        })
    }

    /// Stops every subscription's network work. Awaiting the future proves
    /// their tasks have finished.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.stop.send_replace(true);
        let cores = std::mem::take(&mut *self.cores.lock().expect("subscriptions poisoned"));
        for core in cores.iter().filter_map(Weak::upgrade) {
            // Results stay readable; the cache is no longer held.
            let store = core
                .store
                .lock()
                .expect("subscription store poisoned")
                .take();
            drop(store);
        }
        self.tasks.close();
        let tasks = self.tasks.clone();
        async move { tasks.wait().await }
    }
}

struct CoreState {
    network: NetworkState,
    applied: Vec<Filter>,
    watch: Watch,
    stored: BTreeMap<EventId, EventRecord>,
    coordinates: BTreeMap<CoordinateKey, EventId>,
    shown: BTreeMap<EventId, Match>,
    readers: BTreeMap<u64, ReaderState>,
    next_reader: u64,
    error: Option<String>,
}

type CoordinateKey = (PublicKey, Kind, String);

struct ReaderState {
    queue: Vec<Item>,
    accepts_ephemeral: bool,
}

struct Core {
    /// Held so the cache can be read again when the request changes, until
    /// the owner shuts down.
    store: Mutex<Option<Arc<dyn Store>>>,
    request: Request,
    unsigned: Option<Live<Unsigned>>,
    /// Everything results depend on: live fields, the cache watch, relay
    /// replies and unsigned publications.
    inputs: Vec<Input>,
    replies: Value<u64>,
    watch_changes: Value<u64>,
    connected: Value<Vec<Live<bool>>>,
    state: Mutex<CoreState>,
    released: Notify,
}

/// Keeps a subscription's work alive while held.
struct Holder {
    core: Arc<Core>,
}

impl Drop for Holder {
    fn drop(&mut self) {
        self.core.released.notify_waiters();
    }
}

/// A NIP-01 event with a placeholder signature, so filters match unsigned
/// events exactly as they match signed ones.
fn as_event(id: EventId, unsigned: &UnsignedEvent) -> Event {
    Event::new(
        id,
        unsigned.pubkey,
        unsigned.created_at,
        unsigned.kind,
        unsigned.tags.clone(),
        unsigned.content.clone(),
        Signature::from_byte_array([0; 64]),
    )
}

fn newest_stored(
    records: impl IntoIterator<Item = EventRecord>,
) -> (
    BTreeMap<EventId, EventRecord>,
    BTreeMap<CoordinateKey, EventId>,
) {
    let mut stored = BTreeMap::new();
    let mut coordinates = BTreeMap::new();
    for record in records {
        insert_stored(&mut stored, &mut coordinates, record);
    }
    (stored, coordinates)
}

fn insert_stored(
    stored: &mut BTreeMap<EventId, EventRecord>,
    coordinates: &mut BTreeMap<CoordinateKey, EventId>,
    record: EventRecord,
) {
    let id = record.event().id;
    let candidate = Match::Signed(record.clone());
    if let Some(coordinate) = candidate.coordinate() {
        if let Some(held_id) = coordinates.get(&coordinate).copied() {
            let held = stored
                .get(&held_id)
                .expect("coordinate index points to a stored event");
            if !candidate.wins_over(&Match::Signed(held.clone())) {
                return;
            }
            stored.remove(&held_id);
        }
        coordinates.insert(coordinate, id);
    }
    stored.insert(id, record);
}

fn remove_stored(
    stored: &mut BTreeMap<EventId, EventRecord>,
    coordinates: &mut BTreeMap<CoordinateKey, EventId>,
    id: EventId,
) {
    let Some(record) = stored.remove(&id) else {
        return;
    };
    let matched = Match::Signed(record);
    if let Some(coordinate) = matched.coordinate()
        && coordinates.get(&coordinate) == Some(&id)
    {
        coordinates.remove(&coordinate);
    }
}

pub(crate) fn matches_unsigned(filters: &[Filter], id: EventId, unsigned: &UnsignedEvent) -> bool {
    let event = as_event(id, unsigned);
    filters
        .iter()
        .any(|filter| filter.match_event(&event, Default::default()))
}

impl Core {
    fn lock(&self) -> std::sync::MutexGuard<'_, CoreState> {
        self.state.lock().expect("subscription state poisoned")
    }

    /// Brings results up to date with the current inputs, queueing an item
    /// for each change to every reader.
    fn sync(&self) {
        // Read inputs before taking the lock: they may be derived values that
        // compute from other subscriptions.
        let applied = self.request.current();
        let unsigned = self.unsigned.as_ref().map(Live::snapshot);
        let reopen = (self.lock().applied != applied).then(|| {
            self.store
                .lock()
                .expect("subscription store poisoned")
                .as_ref()
                .ok_or_else(|| "subscription owner is shut down".to_owned())
                .and_then(|store| store.watch(applied.clone()))
        });
        let mut state = self.lock();
        if state.applied != applied
            && let Some(reopen) = reopen
        {
            match reopen {
                Ok((watch, opening)) => {
                    let (stored, coordinates) = newest_stored(opening);
                    state.applied = applied;
                    state.watch = watch;
                    state.stored = stored;
                    state.coordinates = coordinates;
                    state.error = None;
                }
                // Tried again on the next read; results keep the last good level.
                Err(reason) => state.error = Some(reason),
            }
        }
        let mut ephemeral = Vec::new();
        for change in state.watch.drain() {
            match change {
                Change::Added(record) => {
                    if record.event().kind.is_ephemeral() {
                        ephemeral.push(Item::Event(Match::Signed(record)));
                    } else {
                        let CoreState {
                            stored,
                            coordinates,
                            ..
                        } = &mut *state;
                        insert_stored(stored, coordinates, record);
                    }
                }
                Change::Removed(id) => {
                    let CoreState {
                        stored,
                        coordinates,
                        ..
                    } = &mut *state;
                    remove_stored(stored, coordinates, id);
                }
            }
        }
        let pending: BTreeMap<EventId, Match> = unsigned
            .iter()
            .flat_map(|unsigned| unsigned.iter())
            .filter(|(id, event)| matches_unsigned(&state.applied, **id, event))
            .map(|(id, event)| (*id, Match::Unsigned(*id, Arc::clone(event))))
            .collect();
        let shown = overlay(&state.stored, pending);
        let mut items = Vec::new();
        for (id, current) in &shown {
            if state.shown.get(id) != Some(current) {
                items.push(Item::Event(current.clone()));
            }
        }
        for id in state.shown.keys() {
            if !shown.contains_key(id) {
                items.push(Item::Removed(*id));
            }
        }
        state.shown = shown;
        if !items.is_empty() {
            for reader in state.readers.values_mut() {
                reader.queue.extend(items.iter().cloned());
            }
        }
        if !ephemeral.is_empty() {
            for reader in state
                .readers
                .values_mut()
                .filter(|reader| reader.accepts_ephemeral)
            {
                reader.queue.extend(ephemeral.iter().cloned());
            }
        }
    }

    fn results(&self) -> Results {
        self.sync();
        let state = self.lock();
        let (relays, eose) = state.network.results(&state.applied);
        Results {
            events: state.shown.clone(),
            relays,
            eose,
            error: state.error.clone(),
        }
    }

    /// A reader whose queue starts with every current match.
    fn add_reader(&self, accepts_ephemeral: bool) -> u64 {
        self.sync();
        let mut state = self.lock();
        let relays = state.network.results(&state.applied).0;
        state.next_reader += 1;
        let id = state.next_reader;
        let mut queue: Vec<Item> = state.shown.values().cloned().map(Item::Event).collect();
        queue.extend(relays.into_iter().map(|(relay, reply)| Item::RelayAdded {
            relay,
            filters: reply.filters,
        }));
        state.readers.insert(
            id,
            ReaderState {
                queue,
                accepts_ephemeral,
            },
        );
        id
    }

    fn take(&self, reader: u64) -> Vec<Item> {
        self.sync();
        self.lock()
            .readers
            .get_mut(&reader)
            .map(|reader| std::mem::take(&mut reader.queue))
            .unwrap_or_default()
    }

    fn remove_reader(&self, reader: u64) {
        self.lock().readers.remove(&reader);
    }

    fn changes(&self) -> fava_live::Changes {
        Live::derived(self.inputs.iter().cloned(), || ()).changes()
    }

    fn current_watch_changes(&self) -> Option<fava_live::Changes> {
        let changes = self.lock().watch.live().changes();
        (!changes.is_closed()).then_some(changes)
    }

    fn notify_watch_change(&self) {
        let next = *self.watch_changes.snapshot() + 1;
        let _ = self.watch_changes.set(next);
    }

    /// Wakes readers after a network transition was committed and its stream
    /// items were queued under the subscription lock.
    fn network_changed(&self, connected: Option<Vec<Live<bool>>>) {
        if let Some(connected) = connected {
            let _ = self.connected.set(connected);
        }
        let next = *self.replies.snapshot() + 1;
        let _ = self.replies.set(next);
    }
}

#[derive(Clone, Copy)]
struct EoseState {
    ever: bool,
    current: bool,
}

fn relay_status(
    routed: bool,
    connected: bool,
    open: &[EoseState],
    closed: Option<&str>,
) -> Option<RelayStatus> {
    if !routed {
        return None;
    }
    if open.is_empty()
        && let Some(message) = closed
    {
        return Some(RelayStatus::Closed(message.to_owned()));
    }
    if !open.is_empty() && connected && open.iter().all(|request| request.current) {
        return Some(RelayStatus::Eosed);
    }
    if !connected && open.iter().all(|request| !request.ever) {
        return Some(RelayStatus::WaitingRelay);
    }
    Some(RelayStatus::Asked)
}

fn whole_subscription_eose(
    routing_pending: bool,
    relays: impl IntoIterator<Item = RelayStatus>,
) -> bool {
    !routing_pending
        && relays
            .into_iter()
            .all(|status| matches!(status, RelayStatus::Eosed | RelayStatus::Closed(_)))
}

/// Stored matches with the unsigned ones laid over them: a signed event wins
/// over an unsigned one with the same id, and within one replaceable or
/// addressable identity only the winner by Events' rule shows.
fn overlay(
    stored: &BTreeMap<EventId, EventRecord>,
    pending: BTreeMap<EventId, Match>,
) -> BTreeMap<EventId, Match> {
    let mut shown: BTreeMap<EventId, Match> = stored
        .iter()
        .map(|(id, record)| (*id, Match::Signed(record.clone())))
        .collect();
    let mut winners: BTreeMap<(PublicKey, Kind, String), Match> = BTreeMap::new();
    for (id, unsigned) in pending {
        if shown.contains_key(&id) {
            continue;
        }
        if let Some(coordinate) = unsigned.coordinate() {
            match winners.get(&coordinate) {
                Some(held) if !unsigned.wins_over(held) => continue,
                _ => {
                    winners.insert(coordinate, unsigned.clone());
                }
            }
        }
        shown.insert(id, unsigned);
    }
    for (coordinate, unsigned) in winners {
        let losers: Vec<EventId> = shown
            .iter()
            .filter(|(id, candidate)| {
                **id != unsigned.id()
                    && candidate.coordinate().as_ref() == Some(&coordinate)
                    && !candidate.wins_over(&unsigned)
            })
            .map(|(id, _)| *id)
            .collect();
        let hidden_by_stored = shown.iter().any(|(id, candidate)| {
            *id != unsigned.id()
                && candidate.is_signed()
                && candidate.coordinate().as_ref() == Some(&coordinate)
                && candidate.wins_over(&unsigned)
        });
        for id in losers {
            shown.remove(&id);
        }
        if hidden_by_stored {
            shown.remove(&unsigned.id());
        }
    }
    shown
}

/// A subscription: its results, and a stream of what changes.
///
/// Dropping it, and every value derived from it, releases its REQs and route.
pub struct Subscription {
    holder: Arc<Holder>,
    reader: Option<u64>,
}

impl Subscription {
    fn core(&self) -> &Arc<Core> {
        &self.holder.core
    }

    /// The next change: first each current match, then what happens.
    pub async fn next(&mut self) -> Option<Item> {
        let reader = match self.reader {
            Some(reader) => reader,
            None => {
                let reader = self.core().add_reader(true);
                self.reader = Some(reader);
                reader
            }
        };
        let mut changes = self.core().changes();
        let mut pending = Vec::new();
        loop {
            pending.extend(self.core().take(reader));
            if !pending.is_empty() {
                let item = pending.remove(0);
                if !pending.is_empty() {
                    let mut state = self.core().lock();
                    if let Some(queue) = state.readers.get_mut(&reader) {
                        pending.append(&mut queue.queue);
                        queue.queue = pending;
                    }
                }
                return Some(item);
            }
            if changes.changed().await.is_err() {
                return None;
            }
        }
    }

    /// The current results, computed when read.
    pub fn live(&self) -> Live<Results> {
        let core = Arc::clone(self.core());
        let holder = Arc::clone(&self.holder);
        Live::derived(core.inputs.clone(), move || {
            let _held = &holder;
            core.results()
        })
    }

    /// The set of values that `f` gives for the current matches. A value
    /// stays while at least one current match gives it.
    pub fn flat_map<U, I>(
        self,
        f: impl Fn(&Match) -> I + Send + Sync + 'static,
    ) -> Live<BTreeSet<U>>
    where
        U: Ord + Clone + Send + Sync + 'static,
        I: IntoIterator<Item = U>,
    {
        let core = Arc::clone(self.core());
        let reader = Arc::new(ReaderGuard {
            core: Arc::clone(&core),
            id: core.add_reader(false),
        });
        let holder = Arc::clone(&self.holder);
        let counted = Mutex::new(Contributions::default());
        Live::derived(core.inputs.clone(), move || {
            let _held = &holder;
            let mut counted = counted.lock().expect("contributions poisoned");
            for item in reader.core.take(reader.id) {
                match item {
                    Item::Event(current) => {
                        let values: Vec<U> = f(&current).into_iter().collect();
                        counted.replace(current.id(), values);
                    }
                    Item::Removed(id) => counted.replace(id, Vec::new()),
                    Item::RelayAdded { .. }
                    | Item::RelayRemoved(_)
                    | Item::Eose(_)
                    | Item::Closed { .. } => {}
                }
            }
            counted.counts.keys().cloned().collect()
        })
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(reader) = self.reader {
            self.core().remove_reader(reader);
        }
    }
}

struct ReaderGuard {
    core: Arc<Core>,
    id: u64,
}

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        self.core.remove_reader(self.id);
    }
}

struct Contributions<U> {
    by_event: BTreeMap<EventId, Vec<U>>,
    counts: BTreeMap<U, usize>,
}

impl<U> Default for Contributions<U> {
    fn default() -> Self {
        Self {
            by_event: BTreeMap::new(),
            counts: BTreeMap::new(),
        }
    }
}

impl<U: Ord + Clone> Contributions<U> {
    fn replace(&mut self, id: EventId, values: Vec<U>) {
        for old in self.by_event.remove(&id).into_iter().flatten() {
            if let Some(count) = self.counts.get_mut(&old) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&old);
                }
            }
        }
        if values.is_empty() {
            return;
        }
        for value in &values {
            *self.counts.entry(value.clone()).or_default() += 1;
        }
        self.by_event.insert(id, values);
    }
}

type ReqKey = (RelayUrl, String);

struct OpenReq {
    relay: RelayUrl,
    connected: Live<bool>,
    abort: tokio::task::AbortHandle,
    eose_revision: Option<u64>,
}

struct ClosedReq {
    relay: RelayUrl,
    connected: Live<bool>,
    message: String,
    sequence: u64,
}

struct NetworkState {
    initialized: bool,
    applied: Vec<Filter>,
    wanted: BTreeMap<ReqKey, (RelayUrl, Filter)>,
    open: BTreeMap<ReqKey, OpenReq>,
    closed: BTreeMap<ReqKey, ClosedReq>,
    next_closed: u64,
}

impl NetworkState {
    fn connected(&self) -> Vec<Live<bool>> {
        self.open
            .values()
            .map(|request| request.connected.clone())
            .chain(
                self.closed
                    .values()
                    .map(|request| request.connected.clone()),
            )
            .collect()
    }

    fn results(&self, applied: &[Filter]) -> (BTreeMap<RelayUrl, RelayReply>, bool) {
        let routing_pending = !self.initialized || self.applied != applied;
        let mut filters_by_relay: BTreeMap<RelayUrl, Vec<Filter>> = BTreeMap::new();
        for (relay, filter) in self.wanted.values() {
            filters_by_relay
                .entry(relay.clone())
                .or_default()
                .push(filter.clone());
        }

        let relays = filters_by_relay
            .into_iter()
            .filter_map(|(relay, filters)| {
                let open: Vec<&OpenReq> = self
                    .open
                    .values()
                    .filter(|request| request.relay == relay)
                    .collect();
                let closed: Vec<&ClosedReq> = self
                    .closed
                    .values()
                    .filter(|request| request.relay == relay)
                    .collect();
                let connection = open
                    .first()
                    .map(|request| &request.connected)
                    .or_else(|| closed.first().map(|request| &request.connected));
                let level = connection.map(|connected| connected.level());
                let connected = level.as_ref().is_some_and(|level| *level.value());
                let revision = level.as_ref().map(|level| level.revision());
                let eose: Vec<EoseState> = open
                    .iter()
                    .map(|request| EoseState {
                        ever: request.eose_revision.is_some(),
                        current: connected && request.eose_revision == revision,
                    })
                    .collect();
                let last_closed = closed.iter().max_by_key(|request| request.sequence);
                let status = relay_status(
                    true,
                    connected,
                    &eose,
                    last_closed.map(|request| request.message.as_str()),
                )?;
                Some((
                    relay,
                    RelayReply {
                        filters,
                        eose: status == RelayStatus::Eosed,
                        closed: last_closed.map(|request| request.message.clone()),
                        status,
                    },
                ))
            })
            .collect::<BTreeMap<_, _>>();
        let eose = whole_subscription_eose(
            routing_pending,
            relays.values().map(|relay| relay.status.clone()),
        );
        (relays, eose)
    }
}

fn relay_filters(wanted: &BTreeMap<ReqKey, (RelayUrl, Filter)>) -> BTreeMap<RelayUrl, Vec<Filter>> {
    let mut relays: BTreeMap<RelayUrl, Vec<Filter>> = BTreeMap::new();
    for (relay, filter) in wanted.values() {
        relays
            .entry(relay.clone())
            .or_default()
            .push(filter.clone());
    }
    relays
}

fn relay_is_eosed(state: &NetworkState, relay: &RelayUrl) -> bool {
    let open: Vec<_> = state
        .open
        .values()
        .filter(|request| &request.relay == relay)
        .collect();
    let Some(first) = open.first() else {
        return false;
    };
    let connected = first.connected.level();
    *connected.value()
        && open
            .into_iter()
            .all(|request| request.eose_revision == Some(connected.revision()))
}

/// Bridges the currently installed Events watch into the stable subscription
/// input set, replacing that watch whenever a live request field changes.
async fn run_watch(
    core: Arc<Core>,
    holder: Weak<Holder>,
    mut stop: watch::Receiver<bool>,
    mut watch_changes: Option<fava_live::Changes>,
) {
    let mut request_changes = Some(Live::derived(core.request.inputs(), || ()).changes())
        .filter(|changes| !changes.is_closed());
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        tokio::select! {
            biased;
            _ = stopped(&mut stop) => break,
            _ = core.released.notified() => {}
            closed = changed(&mut request_changes) => {
                if closed {
                    request_changes = None;
                }
                core.sync();
                core.notify_watch_change();
                watch_changes = core.current_watch_changes();
            }
            closed = changed(&mut watch_changes) => {
                core.sync();
                core.notify_watch_change();
                watch_changes = if closed {
                    None
                } else {
                    core.current_watch_changes()
                };
            }
        }
    }
}

/// Keeps the network in step with the subscription's request.
async fn run_network(
    core: Arc<Core>,
    holder: Weak<Holder>,
    network: Arc<Network>,
    mut stop: watch::Receiver<bool>,
    tasks: TaskTracker,
) {
    let (items, mut received) = mpsc::unbounded_channel::<(ReqKey, ReqItem)>();
    let mut route: Option<(Vec<Filter>, Route)> = None;
    // A request with no live field never changes: its cursor is closed.
    let mut wanted_changes = Some(Live::derived(core.request.inputs(), || ()).changes())
        .filter(|changes| !changes.is_closed());
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        // What the request asks for now, and where.
        let filters = core.request.current();
        let mut wanted: BTreeMap<ReqKey, (RelayUrl, Filter)> = BTreeMap::new();
        let mut want = |relay: &RelayUrl, filter: &Filter| {
            let key = (relay.clone(), filter_key(filter));
            wanted.insert(key, (relay.clone(), filter.clone()));
        };
        let routed = !matches!(core.request.relays, Where::OnlyFrom(_));
        if routed && !filters.is_empty() {
            if let Some(routing) = &network.routing
                && route
                    .as_ref()
                    .is_none_or(|(routed_filters, _)| *routed_filters != filters)
            {
                let references = RoutedRead::with_event_references(
                    core.request.event_references.iter().cloned(),
                );
                route = Some((
                    filters.clone(),
                    routing.route(RouteRequest::read(filters.clone(), &references)),
                ));
            }
        } else {
            route = None;
        }
        if let Some((_, current)) = &route {
            for destination in current.snapshot().destinations() {
                for filter in destination.filters() {
                    want(destination.relay(), filter);
                }
            }
        }
        if let Where::From(relays) | Where::OnlyFrom(relays) = &core.request.relays {
            for relay in relays.snapshot().iter() {
                for filter in &filters {
                    want(relay, filter);
                }
            }
        }

        let to_open: Vec<(ReqKey, RelayUrl, Filter)> = {
            let state = core.lock();
            wanted
                .iter()
                .filter(|(key, _)| {
                    !state.network.open.contains_key(*key)
                        && !state.network.closed.contains_key(*key)
                })
                .map(|(key, (relay, filter))| (key.clone(), relay.clone(), filter.clone()))
                .collect()
        };

        // Open what is new before closing what is no longer wanted.
        let mut opened = Vec::new();
        for (key, relay, filter) in to_open {
            let relay_handle = network.relays.relay(relay.clone());
            let connected = relay_handle.connected();
            let req = relay_handle.req([filter]);
            let sender = items.clone();
            let forwarded = key.clone();
            let handle = tasks.spawn(async move {
                let mut req = req;
                while let Some(item) = req.next().await {
                    if sender.send((forwarded.clone(), item)).is_err() {
                        break;
                    }
                }
            });
            opened.push((
                key.clone(),
                OpenReq {
                    relay,
                    connected,
                    abort: handle.abort_handle(),
                    eose_revision: None,
                },
            ));
        }

        core.sync();
        let (stale, connected, network_changed) = {
            let mut state = core.lock();
            let previous_relays = relay_filters(&state.network.wanted);
            let was_initialized = state.network.initialized;
            let previous_applied = state.network.applied.clone();
            let previous_wanted = state.network.wanted.clone();
            let before_closed = state.network.closed.len();
            state
                .network
                .closed
                .retain(|key, _| wanted.contains_key(key));
            for (key, request) in opened {
                state.network.open.insert(key, request);
            }
            let stale_keys: Vec<_> = state
                .network
                .open
                .keys()
                .filter(|key| !wanted.contains_key(*key))
                .cloned()
                .collect();
            let stale: Vec<tokio::task::AbortHandle> = stale_keys
                .into_iter()
                .filter_map(|key| state.network.open.remove(&key).map(|request| request.abort))
                .collect();
            let current_relays = relay_filters(&wanted);
            let mut route_items = Vec::new();
            for (relay, filters) in &current_relays {
                if !previous_relays.contains_key(relay) {
                    route_items.push(Item::RelayAdded {
                        relay: relay.clone(),
                        filters: filters.clone(),
                    });
                }
            }
            for relay in previous_relays.keys() {
                if !current_relays.contains_key(relay) {
                    route_items.push(Item::RelayRemoved(relay.clone()));
                }
            }
            for reader in state.readers.values_mut() {
                reader.queue.extend(route_items.iter().cloned());
            }
            state.network.initialized = true;
            state.network.applied = filters.clone();
            state.network.wanted = wanted;
            let changed = !was_initialized
                || previous_applied != state.network.applied
                || previous_wanted != state.network.wanted
                || before_closed != state.network.closed.len();
            let connected = changed.then(|| state.network.connected());
            (stale, connected, changed)
        };
        for abort in stale {
            abort.abort();
        }
        if network_changed {
            core.network_changed(connected);
        }

        let mut route_changes = route
            .as_ref()
            .map(|(_, route)| route.live().changes())
            .filter(|changes| !changes.is_closed());
        tokio::select! {
            biased;
            _ = stopped(&mut stop) => break,
            _ = core.released.notified() => {}
            closed = changed(&mut wanted_changes) => if closed { wanted_changes = None },
            // A closed route cursor is not waited on again: the next pass
            // filters it out and keeps the relays already routed.
            _ = changed(&mut route_changes) => {}
            received_item = received.recv() => {
                let Some((key, item)) = received_item else { continue };
                match item {
                    ReqItem::Event(_) => {}
                    ReqItem::Eose => {
                        core.sync();
                        let changed = {
                            let mut state = core.lock();
                            let Some(relay) = state
                                .network
                                .open
                                .get(&key)
                                .map(|request| request.relay.clone())
                            else {
                                continue;
                            };
                            let was_eosed = relay_is_eosed(&state.network, &relay);
                            let request = state.network.open.get_mut(&key).expect("open REQ");
                            request.eose_revision = Some(request.connected.revision());
                            let is_eosed = relay_is_eosed(&state.network, &relay);
                            if !was_eosed && is_eosed {
                                for reader in state.readers.values_mut() {
                                    reader.queue.push(Item::Eose(relay.clone()));
                                }
                            }
                            true
                        };
                        if changed {
                            core.network_changed(None);
                        }
                    }
                    ReqItem::Closed(message) => {
                        core.sync();
                        let connected = {
                            let mut state = core.lock();
                            let Some(request) = state.network.open.remove(&key) else {
                                continue;
                            };
                            state.network.next_closed += 1;
                            let sequence = state.network.next_closed;
                            let relay = request.relay;
                            state.network.closed.insert(
                                key,
                                ClosedReq {
                                    relay: relay.clone(),
                                    connected: request.connected,
                                    message: message.clone(),
                                    sequence,
                                },
                            );
                            for reader in state.readers.values_mut() {
                                reader.queue.push(Item::Closed {
                                    relay: relay.clone(),
                                    message: message.clone(),
                                });
                            }
                            state.network.connected()
                        };
                        core.network_changed(Some(connected));
                    }
                }
            }
        }
    }
    let open = std::mem::take(&mut core.lock().network.open);
    for (_, req) in open {
        req.abort.abort();
    }
    drop(route);
}

/// Resolves once `shutdown` is called. Dropping the owner does not stop a
/// subscription: it lives as long as it is held.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    loop {
        if *stop.borrow_and_update() {
            return;
        }
        if stop.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Waits for a change; a closed cursor never wakes again. Returns whether
/// the cursor closed.
async fn changed(changes: &mut Option<fava_live::Changes>) -> bool {
    match changes {
        Some(changes) => changes.changed().await.is_err(),
        None => std::future::pending().await,
    }
}

/// A filter's identity as a map key: its fields are ordered sets, so equal
/// filters print alike.
fn filter_key(filter: &Filter) -> String {
    format!("{filter:?}")
}

#[cfg(test)]
mod tests {
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag};

    use super::*;

    #[test]
    fn relay_status_is_derived_for_every_request_branch() {
        let unanswered = [EoseState {
            ever: false,
            current: false,
        }];
        let answered = [EoseState {
            ever: true,
            current: true,
        }];
        assert_eq!(
            relay_status(true, false, &unanswered, None),
            Some(RelayStatus::WaitingRelay)
        );
        assert_eq!(
            relay_status(true, true, &unanswered, None),
            Some(RelayStatus::Asked)
        );
        assert_eq!(
            relay_status(true, true, &answered, None),
            Some(RelayStatus::Eosed)
        );
        let answered_on_an_older_connection = [EoseState {
            ever: true,
            current: false,
        }];
        assert_eq!(
            relay_status(true, false, &answered_on_an_older_connection, None),
            Some(RelayStatus::Asked)
        );
        assert_eq!(
            relay_status(true, false, &[], Some("restricted")),
            Some(RelayStatus::Closed("restricted".into()))
        );
        assert_eq!(relay_status(false, true, &answered, None), None);
    }

    #[test]
    fn whole_subscription_eose_is_derived_from_all_current_relay_statuses() {
        assert!(whole_subscription_eose(
            false,
            [RelayStatus::Eosed, RelayStatus::Closed("done".into())]
        ));
        assert!(!whole_subscription_eose(
            false,
            [RelayStatus::Eosed, RelayStatus::Asked]
        ));
        assert!(!whole_subscription_eose(false, [RelayStatus::Asked]));
        assert!(!whole_subscription_eose(
            true,
            std::iter::empty::<RelayStatus>()
        ));
    }

    #[test]
    fn unsigned_events_match_filters_exactly_as_signed_ones() {
        let alice = Keys::generate();
        let bob = Keys::generate().public_key();
        let signed = EventBuilder::new(Kind::TextNote, "Hello Nostr")
            .tags([Tag::public_key(bob), Tag::hashtag("fava")])
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&alice)
            .unwrap();
        let unsigned = UnsignedEvent::from(signed.clone());
        let filters = [
            Filter::new(),
            Filter::new().id(signed.id),
            Filter::new().author(alice.public_key()),
            Filter::new().author(bob),
            Filter::new().kind(Kind::TextNote),
            Filter::new().kind(Kind::Metadata),
            Filter::new().since(Timestamp::from_secs(100)),
            Filter::new().since(Timestamp::from_secs(101)),
            Filter::new().until(Timestamp::from_secs(99)),
            Filter::new().pubkey(bob),
            Filter::new().hashtag("fava"),
            Filter::new().custom_tag(SingleLetterTag::from_char('t').unwrap(), "other"),
            Filter::new().search("hello"),
            Filter::new().search("absent"),
        ];
        for filter in filters {
            assert_eq!(
                matches_unsigned(std::slice::from_ref(&filter), signed.id, &unsigned),
                filter.match_event(&signed, Default::default()),
                "{filter:?}"
            );
        }
    }
}
