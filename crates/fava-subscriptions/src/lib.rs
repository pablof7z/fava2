//! Subscriptions as streams over the event cache.
//!
//! A subscription watches the cache for its filters and overlays the app's
//! unsigned publications. Its results are computed when read, from the
//! current value of every live filter field, so they never mix old and new
//! inputs. A task per subscription keeps the network in step: it routes the
//! current request, holds a REQ for each routed relay and filter, and reports
//! each relay's EOSE and CLOSED. Relays only bring events into the cache.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use fava_events::{Change, EventRecord, Events, Source, Watch, WatchOptions};
use fava_live::{Input, Live, Value};
use fava_relay::ReqItem;
use fava_relay_pools::RelayPool;
use fava_routing::{Route, RouteRequest, RoutedRead, Routing};
use imbl::OrdMap;
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{
    Event, EventId, Filter, Kind, PublicKey, RelayUrl, Signature, SingleLetterTag, Tags, Timestamp,
    UnsignedEvent,
};
use tokio::sync::{Notify, mpsc, watch};
use tokio_util::task::TaskTracker;

// Relay readers attach synchronously, while their shared REQ frame is
// debounced for 5 ms. Keep the old reader long enough for open-before-close
// to hold at the wire without changing fava-relay's sharing API.
const REQ_HANDOFF_GRACE: Duration = Duration::from_millis(20);

#[cfg(test)]
static WATCHES_OPENED: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static SYNCS_WITH_CHANGES: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static READER_PUSHES: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static REQS_OPENED: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static REQUEST_MATERIALIZATIONS: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static RECOMPUTED_IDS: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
static DERIVED_WAKES: AtomicU64 = AtomicU64::new(0);

static RECORD_SYNC_HOLDS: AtomicBool = AtomicBool::new(false);
static LONGEST_SYNC_HOLD_NANOS: AtomicU64 = AtomicU64::new(0);

/// Enables the timing probe used by the ignored memory benchmark.
#[doc(hidden)]
pub fn begin_sync_hold_measurement() {
    LONGEST_SYNC_HOLD_NANOS.store(0, Ordering::Relaxed);
    RECORD_SYNC_HOLDS.store(true, Ordering::Release);
}

/// Disables the timing probe and returns the longest measured Core lock hold.
#[doc(hidden)]
pub fn end_sync_hold_measurement() -> Duration {
    RECORD_SYNC_HOLDS.store(false, Ordering::Release);
    Duration::from_nanos(LONGEST_SYNC_HOLD_NANOS.load(Ordering::Acquire))
}
#[cfg(test)]
static QUEUE_REBUILDS: AtomicU64 = AtomicU64::new(0);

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

    fn revisions(&self, revisions: &mut Vec<u64>) {
        revisions.extend(self.ids.iter().map(Live::revision));
        revisions.extend(self.authors.iter().map(Live::revision));
        revisions.extend(self.kinds.iter().map(Live::revision));
        revisions.extend(self.tags.values().map(Live::revision));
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

#[derive(Clone, PartialEq, Eq)]
struct AppliedRequest {
    filters: Vec<Filter>,
}

/// Fixed execution context supplied when a subscription is admitted.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SubscribeOptions {
    pub relay_work: bool,
    pub on_relays: BTreeSet<RelayUrl>,
    pub routing: bool,
    pub include_history: bool,
    pub sources: Option<BTreeSet<Source>>,
    pub account: Option<PublicKey>,
}

impl Default for SubscribeOptions {
    fn default() -> Self {
        Self {
            relay_work: true,
            on_relays: BTreeSet::new(),
            routing: true,
            include_history: true,
            sources: None,
            account: None,
        }
    }
}

/// What to subscribe to: filters (any of them matches), and where to ask.
#[derive(Clone)]
pub struct Request {
    filters: Vec<LiveFilter>,
    event_references: BTreeSet<Nip19Event>,
}

impl Request {
    pub fn new(filters: impl IntoIterator<Item = impl Into<LiveFilter>>) -> Self {
        Self {
            filters: filters.into_iter().map(Into::into).collect(),
            event_references: BTreeSet::new(),
        }
    }

    /// NIP-19 references whose relay hints routers may use.
    pub fn event_references(mut self, references: impl IntoIterator<Item = Nip19Event>) -> Self {
        self.event_references = references.into_iter().collect();
        self
    }

    fn inputs(&self) -> Vec<Input> {
        self.filters.iter().flat_map(LiveFilter::inputs).collect()
    }

    fn revisions(&self) -> Vec<u64> {
        let mut revisions = Vec::new();
        for filter in &self.filters {
            filter.revisions(&mut revisions);
        }
        revisions
    }

    fn current(&self) -> AppliedRequest {
        #[cfg(test)]
        REQUEST_MATERIALIZATIONS.fetch_add(1, Ordering::Relaxed);
        let filters = self
            .filters
            .iter()
            .filter_map(LiveFilter::current)
            .collect();
        AppliedRequest { filters }
    }

    fn key(&self, options: &SubscribeOptions, live_on_relays: bool) -> RequestKey {
        RequestKey {
            filters: self.filters.iter().map(LiveFilter::key).collect(),
            event_references: self.event_references.clone(),
            options: options.clone(),
            live_on_relays,
        }
    }

    fn same_live_inputs(&self, other: &Request) -> bool {
        self.filters.len() == other.filters.len()
            && self
                .filters
                .iter()
                .zip(&other.filters)
                .all(|(left, right)| left.same_live_inputs(right))
    }
}

impl LiveFilter {
    fn key(&self) -> LiveFilterKey {
        let mut filter = self.filter.clone();
        if self.ids.is_some() {
            filter.ids = None;
        }
        if self.authors.is_some() {
            filter.authors = None;
        }
        if self.kinds.is_some() {
            filter.kinds = None;
        }
        for tag in self.tags.keys() {
            filter.generic_tags.remove(tag);
        }
        LiveFilterKey {
            filter,
            ids: self.ids.is_some(),
            authors: self.authors.is_some(),
            kinds: self.kinds.is_some(),
            tags: self.tags.keys().copied().collect(),
        }
    }

    fn same_live_inputs(&self, other: &LiveFilter) -> bool {
        same_optional_live(&self.ids, &other.ids)
            && same_optional_live(&self.authors, &other.authors)
            && same_optional_live(&self.kinds, &other.kinds)
            && self.tags.len() == other.tags.len()
            && self.tags.iter().all(|(tag, left)| {
                other
                    .tags
                    .get(tag)
                    .is_some_and(|right| same_live(left, right))
            })
    }
}

fn same_optional_live<T: PartialEq + Send + Sync + 'static>(
    left: &Option<Live<T>>,
    right: &Option<Live<T>>,
) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => same_live(left, right),
        _ => false,
    }
}

fn same_live<T: PartialEq + Send + Sync + 'static>(left: &Live<T>, right: &Live<T>) -> bool {
    if left.is_closed() && right.is_closed() {
        left.snapshot() == right.snapshot()
    } else {
        left.ptr_eq(right)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LiveFilterKey {
    filter: Filter,
    ids: bool,
    authors: bool,
    kinds: bool,
    tags: BTreeSet<SingleLetterTag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RequestKey {
    filters: Vec<LiveFilterKey>,
    event_references: BTreeSet<Nip19Event>,
    options: SubscribeOptions,
    live_on_relays: bool,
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
    pub events: OrdMap<EventId, Match>,
    pub relays: BTreeMap<RelayUrl, RelayReply>,
    /// True when routing is settled and every routed relay is Eosed or Closed.
    pub eose: bool,
    /// The last failure reading the event cache, until a later read succeeds.
    pub error: Option<String>,
}

impl Default for Results {
    fn default() -> Self {
        Self {
            events: OrdMap::new(),
            relays: BTreeMap::new(),
            eose: true,
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscribeError {
    Store(String),
}

impl std::fmt::Display for SubscribeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SubscribeError::Store(reason) => write!(formatter, "event cache: {reason}"),
        }
    }
}

impl std::error::Error for SubscribeError {}

/// The app's unsigned publications, by event id.
pub type Unsigned = BTreeMap<EventId, Arc<UnsignedEvent>>;

struct Network {
    routing: Option<Routing>,
    relays: RelayPool,
}

/// Opens subscriptions.
#[derive(Clone)]
pub struct Subscriptions {
    store: Events,
    cores: Arc<Mutex<Vec<Weak<Core>>>>,
    holders: Arc<Mutex<HashMap<RequestKey, Vec<Weak<Holder>>>>>,
    network: Option<Arc<Network>>,
    unsigned: Option<Live<Unsigned>>,
    tasks: TaskTracker,
    stop: watch::Sender<bool>,
}

impl Subscriptions {
    /// Subscriptions over `events` only; nothing is asked of relays.
    pub fn new(events: Events) -> Self {
        Self {
            store: events,
            cores: Arc::new(Mutex::new(Vec::new())),
            holders: Arc::new(Mutex::new(HashMap::new())),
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
        self.subscribe_with(request, SubscribeOptions::default())
    }

    pub fn subscribe_with(
        &self,
        request: impl Into<Request>,
        options: SubscribeOptions,
    ) -> Result<Subscription, SubscribeError> {
        let on_relays = Live::fixed(options.on_relays.clone());
        self.subscribe_with_relay_input(request, options, on_relays, false)
    }

    /// Lower-owner entry point for protocol projections whose relay URLs are
    /// themselves reactive. Fava's scoped facade always supplies a fixed
    /// snapshot instead.
    pub fn subscribe_with_live_relays(
        &self,
        request: impl Into<Request>,
        mut options: SubscribeOptions,
        on_relays: Live<BTreeSet<RelayUrl>>,
    ) -> Result<Subscription, SubscribeError> {
        options.on_relays.clear();
        self.subscribe_with_relay_input(request, options, on_relays, true)
    }

    fn subscribe_with_relay_input(
        &self,
        request: impl Into<Request>,
        options: SubscribeOptions,
        on_relays: Live<BTreeSet<RelayUrl>>,
        live_on_relays: bool,
    ) -> Result<Subscription, SubscribeError> {
        let mut request = request.into();
        for live_filter in &mut request.filters {
            live_filter.filter.search = None;
        }
        let key = request.key(&options, live_on_relays);
        {
            let mut holders = self.holders.lock().expect("subscription holders poisoned");
            if let Some(bucket) = holders.get_mut(&key) {
                bucket.retain(|holder| holder.strong_count() != 0);
                if let Some(holder) = bucket
                    .iter()
                    .filter_map(Weak::upgrade)
                    .find(|holder| holder.matches(&request, self.unsigned.as_ref(), &on_relays))
                {
                    return Ok(Subscription {
                        holder,
                        reader: None,
                    });
                }
            }
        }
        let applied = request.current();
        #[cfg(test)]
        WATCHES_OPENED.fetch_add(1, Ordering::Relaxed);
        let (watch, opening) = self
            .store
            .watch_with_options(
                applied.filters.clone(),
                WatchOptions {
                    include_history: options.include_history,
                    sources: options.sources.clone(),
                },
            )
            .map_err(|error| SubscribeError::Store(error.to_string()))?;
        let initial_watch_changes = {
            let changes = watch.live().changes();
            (!changes.is_closed()).then_some(changes)
        };
        let initial_unsigned_changes = self
            .unsigned
            .as_ref()
            .map(Live::changes)
            .filter(|changes| !changes.is_closed());
        let initial_request_changes = Some(Live::derived(request.inputs(), || ()).changes())
            .filter(|changes| !changes.is_closed());
        let replies = Value::new(0_u64);
        let watch_changes = Value::new(0_u64);
        let connected = Value::new(Vec::<Live<bool>>::new());
        let mut inputs = request.inputs();
        inputs.push(Input::from(&on_relays));
        inputs.push(Input::from(watch_changes.live()));
        inputs.push(Input::from(replies.live()));
        inputs.push(Input::from(connected.live().all()));
        if let Some(unsigned) = &self.unsigned {
            inputs.push(Input::from(unsigned));
        }
        drop(opening);
        let revisions = request.revisions();
        let core = Arc::new(Core {
            store: Mutex::new(Some(self.store.clone())),
            request: request.clone(),
            options,
            on_relays,
            unsigned: self.unsigned.clone(),
            inputs,
            replies,
            watch_changes,
            connected,
            state: Mutex::new(CoreState {
                network: NetworkState {
                    initialized: self.network.is_none(),
                    number: if self.network.is_none() { 1 } else { 0 },
                    wanted: BTreeMap::new(),
                    open: BTreeMap::new(),
                    closed: BTreeMap::new(),
                    next_closed: 0,
                },
                revisions,
                applied,
                request_number: 1,
                watch,
                unsigned_snapshot: None,
                unsigned: HashMap::new(),
                groups: HashMap::new(),
                coordinates: HashMap::new(),
                shown: OrdMap::new(),
                readers: ReaderSlab::default(),
                initialized: false,
                error: None,
            }),
            released: Notify::new(),
        });
        core.sync();
        let holder = Arc::new(Holder {
            core: Arc::clone(&core),
            holders: Arc::downgrade(&self.holders),
            key: key.clone(),
        });
        let holder =
            {
                let mut holders = self.holders.lock().expect("subscription holders poisoned");
                let bucket = holders.entry(key).or_default();
                bucket.retain(|holder| holder.strong_count() != 0);
                if let Some(shared) = bucket.iter().filter_map(Weak::upgrade).find(|shared| {
                    shared.matches(&request, self.unsigned.as_ref(), &core.on_relays)
                }) {
                    shared
                } else {
                    bucket.push(Arc::downgrade(&holder));
                    Arc::clone(&holder)
                }
            };
        if !Arc::ptr_eq(&holder.core, &core) {
            return Ok(Subscription {
                holder,
                reader: None,
            });
        }
        {
            let mut cores = self.cores.lock().expect("subscriptions poisoned");
            cores.retain(|core| core.strong_count() != 0);
            cores.push(Arc::downgrade(&core));
        }
        if !*self.stop.borrow() {
            self.tasks.spawn(run_watch(
                Arc::clone(&core),
                Arc::downgrade(&holder),
                self.stop.subscribe(),
                initial_watch_changes,
                initial_unsigned_changes,
                initial_request_changes,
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

    #[cfg(test)]
    fn holder_count(&self) -> usize {
        self.holders
            .lock()
            .expect("subscription holders poisoned")
            .values()
            .map(Vec::len)
            .sum()
    }
}

struct CoreState {
    network: NetworkState,
    revisions: Vec<u64>,
    applied: AppliedRequest,
    request_number: u64,
    watch: Watch,
    unsigned_snapshot: Option<Arc<Unsigned>>,
    unsigned: HashMap<EventId, Match>,
    groups: HashMap<CoordinateKey, BTreeSet<EventId>>,
    coordinates: HashMap<EventId, CoordinateKey>,
    shown: OrdMap<EventId, Match>,
    readers: ReaderSlab,
    initialized: bool,
    error: Option<String>,
}

type CoordinateKey = (PublicKey, Kind, String);

struct ReaderState {
    queue: ReaderQueue,
    accepts_ephemeral: bool,
    direct: Option<Item>,
    waker: Option<Waker>,
}

#[derive(Default)]
struct ReaderSlab {
    slots: Vec<Option<ReaderState>>,
    free: Vec<usize>,
    len: usize,
}

impl ReaderSlab {
    fn insert(&mut self, reader: ReaderState) -> usize {
        let index = if let Some(index) = self.free.pop() {
            self.slots[index] = Some(reader);
            index
        } else {
            self.slots.push(Some(reader));
            self.slots.len() - 1
        };
        self.len += 1;
        index
    }

    fn get_mut(&mut self, id: usize) -> Option<&mut ReaderState> {
        self.slots.get_mut(id)?.as_mut()
    }

    fn remove(&mut self, id: usize) -> Option<ReaderState> {
        let reader = self.slots.get_mut(id)?.take()?;
        self.free.push(id);
        self.len -= 1;
        Some(reader)
    }

    #[cfg(test)]
    fn values(&self) -> impl Iterator<Item = &ReaderState> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut ReaderState> {
        self.slots.iter_mut().filter_map(Option::as_mut)
    }

    fn len(&self) -> usize {
        self.len
    }
}

#[cfg(test)]
impl std::ops::Index<&usize> for ReaderSlab {
    type Output = ReaderState;

    fn index(&self, id: &usize) -> &Self::Output {
        self.slots[*id].as_ref().expect("reader is present")
    }
}

impl ReaderState {
    fn push(&mut self, item: Item, tracks_view: bool, advance_view: bool) -> Option<Waker> {
        if self.waker.is_some() && self.queue.len == 0 && self.direct.is_none() {
            #[cfg(test)]
            if tracks_view && matches!(&item, Item::Event(_) | Item::Removed(_)) {
                READER_PUSHES.fetch_add(1, Ordering::Relaxed);
            }
            if advance_view {
                self.queue.apply_to_view(&item, tracks_view);
            }
            self.direct = Some(item);
            self.waker.take()
        } else {
            self.queue.push(item, tracks_view);
            None
        }
    }
}

fn wake_all(wakers: Vec<Waker>) {
    for waker in wakers {
        waker.wake();
    }
}

struct QueueEntry {
    item: Item,
    previous: Option<usize>,
    next: Option<usize>,
    tracks_view: bool,
    was_in_view: bool,
}

#[derive(Default)]
struct ReaderQueue {
    slots: Vec<Option<QueueEntry>>,
    free: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    len: usize,
    unread: HashMap<EventId, usize>,
    view: OrdMap<EventId, Match>,
    /// Core-owned queues advance `view` once after each sync batch. Standalone
    /// queue tests use the default lazy mode and advance it on each pop.
    eager_view: bool,
}

impl ReaderQueue {
    fn apply_to_view(&mut self, item: &Item, tracks_view: bool) {
        if !tracks_view {
            return;
        }
        match item {
            Item::Event(event) => {
                self.view.insert(event.id(), event.clone());
            }
            Item::Removed(id) => {
                self.view.remove(id);
            }
            _ => {}
        }
    }

    fn push(&mut self, item: Item, tracks_view: bool) {
        #[cfg(test)]
        if tracks_view && matches!(&item, Item::Event(_) | Item::Removed(_)) {
            READER_PUSHES.fetch_add(1, Ordering::Relaxed);
        }
        let event_id = match &item {
            Item::Event(event) => Some(event.id()),
            Item::Removed(id) => Some(*id),
            _ => None,
        };
        if let Some(id) = event_id
            && tracks_view
        {
            if let Some(key) = self.unread.get(&id).copied() {
                let was_in_view = self.slots[key]
                    .as_ref()
                    .expect("unread index points to a queue entry")
                    .was_in_view;
                match item {
                    Item::Event(_) => {
                        self.slots[key]
                            .as_mut()
                            .expect("unread index points to a queue entry")
                            .item = item;
                    }
                    Item::Removed(_) if was_in_view => {
                        self.slots[key]
                            .as_mut()
                            .expect("unread index points to a queue entry")
                            .item = item;
                    }
                    Item::Removed(_) => {
                        self.remove(key);
                    }
                    _ => unreachable!(),
                }
                return;
            }
            if matches!(item, Item::Removed(_)) && !self.view.contains_key(&id) {
                return;
            }
        }
        let was_in_view = event_id.is_some_and(|id| self.view.contains_key(&id));
        let key = self.allocate(QueueEntry {
            item,
            previous: self.tail,
            next: None,
            tracks_view,
            was_in_view,
        });
        if let Some(tail) = self.tail {
            self.slots[tail]
                .as_mut()
                .expect("queue tail is occupied")
                .next = Some(key);
        } else {
            self.head = Some(key);
        }
        self.tail = Some(key);
        if let Some(id) = event_id
            && tracks_view
        {
            self.unread.insert(id, key);
        }
    }

    fn allocate(&mut self, entry: QueueEntry) -> usize {
        self.len += 1;
        if let Some(key) = self.free.pop() {
            self.slots[key] = Some(entry);
            key
        } else {
            self.slots.push(Some(entry));
            self.slots.len() - 1
        }
    }

    fn remove(&mut self, key: usize) -> QueueEntry {
        let entry = self.slots[key].take().expect("queue entry is occupied");
        if let Some(previous) = entry.previous {
            self.slots[previous]
                .as_mut()
                .expect("previous queue entry is occupied")
                .next = entry.next;
        } else {
            self.head = entry.next;
        }
        if let Some(next) = entry.next {
            self.slots[next]
                .as_mut()
                .expect("next queue entry is occupied")
                .previous = entry.previous;
        } else {
            self.tail = entry.previous;
        }
        if let Item::Event(event) = &entry.item
            && entry.tracks_view
        {
            self.unread.remove(&event.id());
        }
        if let Item::Removed(id) = &entry.item
            && entry.tracks_view
        {
            self.unread.remove(id);
        }
        self.free.push(key);
        self.len -= 1;
        entry
    }

    fn pop(&mut self) -> Option<Item> {
        let key = self.head?;
        let entry = self.remove(key);
        if !self.eager_view {
            self.apply_to_view(&entry.item, entry.tracks_view);
        }
        self.shrink_if_needed();
        Some(entry.item)
    }

    fn take_all(&mut self) -> Vec<Item> {
        let mut items = Vec::with_capacity(self.len);
        while let Some(key) = self.head {
            let entry = self.remove(key);
            if !self.eager_view {
                self.apply_to_view(&entry.item, entry.tracks_view);
            }
            items.push(entry.item);
        }
        self.shrink_if_needed();
        items
    }

    fn shrink_if_needed(&mut self) {
        if self.len == 0 {
            // Keep a small empty slab reusable. The common stream shape is one
            // queued item followed by one pop; discarding that allocation here
            // made every subsequent delivery allocate once per reader.
            if self.slots.capacity() > 4 {
                self.slots = vec![None];
                self.free = vec![0];
            }
            // The unread index can otherwise retain its peak stalled-reader
            // table after the queue has drained (hundreds of KiB per reader at
            // 5,000 items). Keep only the small reusable allowance promised by
            // the queue-storage contract.
            if self.unread.capacity() > 4 {
                self.unread.shrink_to(4);
            }
            return;
        }
        if self.slots.capacity() <= self.len.saturating_mul(4) {
            return;
        }
        #[cfg(test)]
        QUEUE_REBUILDS.fetch_add(1, Ordering::Relaxed);
        let mut rebuilt = ReaderQueue {
            slots: Vec::with_capacity(self.len.saturating_mul(2)),
            view: self.view.clone(),
            eager_view: self.eager_view,
            ..ReaderQueue::default()
        };
        let mut key = self.head;
        while let Some(current) = key {
            let mut entry = self.slots[current]
                .take()
                .expect("linked queue entry is occupied");
            key = entry.next;
            entry.previous = rebuilt.tail;
            entry.next = None;
            let event_id = match &entry.item {
                Item::Event(event) => Some(event.id()),
                Item::Removed(id) => Some(*id),
                _ => None,
            };
            let tracks_view = entry.tracks_view;
            let next_key = rebuilt.allocate(entry);
            if let Some(tail) = rebuilt.tail {
                rebuilt.slots[tail]
                    .as_mut()
                    .expect("rebuilt queue tail is occupied")
                    .next = Some(next_key);
            } else {
                rebuilt.head = Some(next_key);
            }
            rebuilt.tail = Some(next_key);
            if let Some(id) = event_id
                && tracks_view
            {
                rebuilt.unread.insert(id, next_key);
            }
        }
        *self = rebuilt;
    }
}

struct Core {
    /// Held so the cache can be read again when the request changes, until
    /// the owner shuts down.
    store: Mutex<Option<Events>>,
    request: Request,
    options: SubscribeOptions,
    on_relays: Live<BTreeSet<RelayUrl>>,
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
    holders: Weak<Mutex<HashMap<RequestKey, Vec<Weak<Holder>>>>>,
    key: RequestKey,
}

impl Holder {
    fn matches(
        &self,
        request: &Request,
        unsigned: Option<&Live<Unsigned>>,
        on_relays: &Live<BTreeSet<RelayUrl>>,
    ) -> bool {
        self.core.request.same_live_inputs(request)
            && same_live(&self.core.on_relays, on_relays)
            && match (&self.core.unsigned, unsigned) {
                (None, None) => true,
                (Some(left), Some(right)) => same_live(left, right),
                _ => false,
            }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        self.core.released.notify_waiters();
        let Some(holders) = self.holders.upgrade() else {
            return;
        };
        let mut holders = holders.lock().expect("subscription holders poisoned");
        let remove_bucket = if let Some(bucket) = holders.get_mut(&self.key) {
            let this = self as *const Holder;
            bucket.retain(|holder| holder.as_ptr() != this && holder.strong_count() != 0);
            bucket.is_empty()
        } else {
            false
        };
        if remove_bucket {
            holders.remove(&self.key);
        }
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

fn candidate(
    current: &OrdMap<EventId, EventRecord>,
    unsigned: &HashMap<EventId, Match>,
    id: EventId,
) -> Option<Match> {
    current
        .get(&id)
        .cloned()
        .map(Match::Signed)
        .or_else(|| unsigned.get(&id).cloned())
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
        // Read live inputs before taking the lock: a derived input may compute
        // from another subscription. Applying their materialized request is
        // still one operation under this Core's lock.
        let revisions = self.request.revisions();
        let applied = (self.lock().revisions != revisions).then(|| self.request.current());
        let unsigned_snapshot = self.unsigned.as_ref().map(Live::snapshot);
        let mut state = self.lock();
        let hold_started = RECORD_SYNC_HOLDS.load(Ordering::Acquire).then(Instant::now);
        let mut wakers = Vec::with_capacity(state.readers.len());
        let mut request_applied = false;
        if state.revisions != revisions
            && let Some(applied) = applied
        {
            match state.watch.refilter(applied.filters.clone()) {
                Ok(()) => {
                    state.revisions = revisions;
                    if state.applied != applied {
                        state.applied = applied;
                        state.request_number = state.request_number.wrapping_add(1);
                    }
                    state.error = None;
                    request_applied = true;
                }
                // Tried again on the next read; results keep the last good level.
                Err(reason) => state.error = Some(reason),
            }
        }
        let drained = state.watch.drain();
        let current = drained.current;
        let mut ephemeral = Vec::new();
        let mut touched = BTreeSet::new();
        if !state.initialized {
            touched.extend(current.keys().copied());
        }
        for change in drained.changes {
            match &change {
                Change::Added(record) => {
                    if record.event().kind.is_ephemeral() {
                        ephemeral.push(Item::Event(Match::Signed(record.clone())));
                    } else {
                        touched.insert(record.event().id);
                    }
                }
                Change::Removed(id) => {
                    touched.insert(*id);
                }
            }
        }

        let unsigned_changed = match (&state.unsigned_snapshot, &unsigned_snapshot) {
            (Some(left), Some(right)) => !Arc::ptr_eq(left, right),
            (None, None) => false,
            _ => true,
        };
        if unsigned_changed || request_applied || !state.initialized {
            let next: HashMap<_, _> = unsigned_snapshot
                .iter()
                .flat_map(|unsigned| unsigned.iter())
                .filter(|(id, event)| matches_unsigned(&state.applied.filters, **id, event))
                .map(|(id, event)| (*id, Match::Unsigned(*id, Arc::clone(event))))
                .collect();
            touched.extend(state.unsigned.keys().copied());
            touched.extend(next.keys().copied());
            state.unsigned = next;
            state.unsigned_snapshot = unsigned_snapshot;
        }

        let before = state.shown.clone();
        let mut touched_groups = BTreeSet::new();
        for id in &touched {
            if let Some(old) = state.coordinates.remove(id) {
                if let Some(group) = state.groups.get_mut(&old) {
                    group.remove(id);
                    if group.is_empty() {
                        state.groups.remove(&old);
                    }
                }
                touched_groups.insert(old);
            }
            let next = candidate(&current, &state.unsigned, *id);
            if let Some(coordinate) = next.as_ref().and_then(Match::coordinate) {
                state.coordinates.insert(*id, coordinate.clone());
                state
                    .groups
                    .entry(coordinate.clone())
                    .or_default()
                    .insert(*id);
                touched_groups.insert(coordinate);
                state.shown.remove(id);
            } else if let Some(next) = next {
                state.shown.insert(*id, next);
            } else {
                state.shown.remove(id);
            }
        }

        let mut affected = touched;
        for coordinate in touched_groups {
            let members = state.groups.get(&coordinate).cloned().unwrap_or_default();
            affected.extend(members.iter().copied());
            let winner = members
                .iter()
                .filter_map(|id| candidate(&current, &state.unsigned, *id))
                .reduce(|winner, next| {
                    if next.wins_over(&winner) {
                        next
                    } else {
                        winner
                    }
                });
            for id in members {
                state.shown.remove(&id);
            }
            if let Some(winner) = winner {
                state.shown.insert(winner.id(), winner);
            }
        }
        #[cfg(test)]
        RECOMPUTED_IDS.fetch_add(affected.len() as u64, Ordering::Relaxed);

        let mut items = Vec::new();
        for id in &affected {
            if let Some(current) = state.shown.get(id)
                && before.get(id) != Some(current)
            {
                items.push(Item::Event(current.clone()));
            }
        }
        for id in &affected {
            if before.contains_key(id) && !state.shown.contains_key(id) {
                items.push(Item::Removed(*id));
            }
        }
        if !items.is_empty() {
            #[cfg(test)]
            SYNCS_WITH_CHANGES.fetch_add(1, Ordering::Relaxed);
            let synced_view = state.shown.clone();
            let advance_view = items.len() != 1;
            for reader in state.readers.values_mut() {
                for item in &items {
                    if let Some(waker) = reader.push(item.clone(), true, advance_view) {
                        wakers.push(waker);
                    }
                }
                reader.queue.view = synced_view.clone();
            }
        }
        if !ephemeral.is_empty() {
            for reader in state
                .readers
                .values_mut()
                .filter(|reader| reader.accepts_ephemeral)
            {
                for item in &ephemeral {
                    if let Some(waker) = reader.push(item.clone(), false, false) {
                        wakers.push(waker);
                    }
                }
            }
        }
        state.initialized = true;
        drop(state);
        if let Some(started) = hold_started {
            LONGEST_SYNC_HOLD_NANOS.fetch_max(
                started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
                Ordering::Relaxed,
            );
        }
        wake_all(wakers);
    }

    fn results(&self) -> Results {
        self.sync();
        let state = self.lock();
        let (relays, eose) = state.network.results(state.request_number);
        Results {
            events: state.shown.clone(),
            relays,
            eose,
            error: state.error.clone(),
        }
    }

    /// A reader whose queue starts with every current match.
    fn add_reader(&self, accepts_ephemeral: bool) -> usize {
        self.sync();
        let mut state = self.lock();
        let relays = state.network.results(state.request_number).0;
        let mut queue = ReaderQueue {
            eager_view: true,
            ..ReaderQueue::default()
        };
        for event in state.shown.values() {
            queue.push(Item::Event(event.clone()), true);
        }
        for (relay, reply) in relays {
            queue.push(
                Item::RelayAdded {
                    relay: relay.clone(),
                    filters: reply.filters,
                },
                false,
            );
            if reply.eose {
                queue.push(Item::Eose(relay.clone()), false);
            }
            if let Some(message) = reply.closed {
                queue.push(Item::Closed { relay, message }, false);
            }
        }
        queue.view = state.shown.clone();
        state.readers.insert(ReaderState {
            queue,
            accepts_ephemeral,
            direct: None,
            waker: None,
        })
    }

    fn poll_next(&self, reader: usize, context: &mut Context<'_>) -> Poll<Option<Item>> {
        let mut state = self.lock();
        let Some(reader) = state.readers.get_mut(reader) else {
            return Poll::Ready(None);
        };
        if let Some(item) = reader.direct.take() {
            return Poll::Ready(Some(item));
        }
        if let Some(item) = reader.queue.pop() {
            Poll::Ready(Some(item))
        } else {
            if !reader
                .waker
                .as_ref()
                .is_some_and(|waker| waker.will_wake(context.waker()))
            {
                reader.waker = Some(context.waker().clone());
            }
            Poll::Pending
        }
    }

    #[cfg(test)]
    fn pop_or_wait(&self, reader: usize) -> Option<Item> {
        let mut state = self.lock();
        let reader = state.readers.get_mut(reader)?;
        reader.direct.take().or_else(|| reader.queue.pop())
    }

    fn take_all(&self, reader: usize) -> Vec<Item> {
        self.sync();
        self.lock()
            .readers
            .get_mut(reader)
            .map(|reader| reader.queue.take_all())
            .unwrap_or_default()
    }

    fn remove_reader(&self, reader: usize) {
        self.lock().readers.remove(reader);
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

    fn reply(&self, key: &ReqKey, item: ReqItem, number: u64) -> bool {
        self.sync();
        let mut connected = None;
        let mut wakers = Vec::new();
        {
            let mut state = self.lock();
            if state.request_number != number {
                return false;
            }
            match item {
                ReqItem::Eose => {
                    let Some(relay) = state
                        .network
                        .open
                        .get(key)
                        .map(|request| request.relay.clone())
                    else {
                        return false;
                    };
                    let was_eosed = relay_is_eosed(&state.network, &relay);
                    let request = state.network.open.get_mut(key).expect("open REQ");
                    request.eose_revision = Some(request.connected.revision());
                    if !was_eosed && relay_is_eosed(&state.network, &relay) {
                        for reader in state.readers.values_mut() {
                            if let Some(waker) =
                                reader.push(Item::Eose(relay.clone()), false, false)
                            {
                                wakers.push(waker);
                            }
                        }
                    }
                }
                ReqItem::Closed(message) => {
                    let Some(request) = state.network.open.remove(key) else {
                        return false;
                    };
                    state.network.next_closed += 1;
                    let sequence = state.network.next_closed;
                    let relay = request.relay;
                    state.network.closed.insert(
                        key.clone(),
                        ClosedReq {
                            relay: relay.clone(),
                            connected: request.connected,
                            message: message.clone(),
                            sequence,
                        },
                    );
                    for reader in state.readers.values_mut() {
                        if let Some(waker) = reader.push(
                            Item::Closed {
                                relay: relay.clone(),
                                message: message.clone(),
                            },
                            false,
                            false,
                        ) {
                            wakers.push(waker);
                        }
                    }
                    connected = Some(state.network.connected());
                }
            }
        }
        wake_all(wakers);
        self.network_changed(connected);
        true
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
#[cfg(test)]
fn overlay_reference(
    current: &OrdMap<EventId, EventRecord>,
    unsigned: &HashMap<EventId, Match>,
) -> OrdMap<EventId, Match> {
    let mut shown = OrdMap::new();
    let mut winners: BTreeMap<CoordinateKey, Match> = BTreeMap::new();
    let candidates = current
        .iter()
        .map(|(_, record)| Match::Signed(record.clone()))
        .chain(
            unsigned
                .iter()
                .filter(|(id, _)| !current.contains_key(*id))
                .map(|(_, event)| event.clone()),
        );
    for candidate in candidates {
        if let Some(coordinate) = candidate.coordinate() {
            match winners.get(&coordinate) {
                Some(winner) if !candidate.wins_over(winner) => {}
                _ => {
                    winners.insert(coordinate, candidate);
                }
            }
        } else {
            shown.insert(candidate.id(), candidate);
        }
    }
    for winner in winners.into_values() {
        shown.insert(winner.id(), winner);
    }
    shown
}

/// A subscription: its results, and a stream of what changes.
///
/// Dropping it, and every value derived from it, releases its REQs and route.
pub struct Subscription {
    holder: Arc<Holder>,
    reader: Option<SubscriptionReader>,
}

struct SubscriptionReader {
    id: usize,
}

impl Subscription {
    fn core(&self) -> &Arc<Core> {
        &self.holder.core
    }

    /// The next change: first each current match, then what happens.
    pub async fn next(&mut self) -> Option<Item> {
        if self.reader.is_none() {
            let id = self.core().add_reader(true);
            #[cfg(test)]
            DERIVED_WAKES.fetch_add(1, Ordering::Relaxed);
            self.reader = Some(SubscriptionReader { id });
        }
        let reader = self.reader.as_ref().expect("reader was created").id;
        poll_fn(|context| self.core().poll_next(reader, context)).await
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
        let id = core.add_reader(false);
        let reader = Arc::new(ReaderGuard {
            core: Arc::clone(&core),
            id,
        });
        let holder = Arc::clone(&self.holder);
        let counted = Mutex::new(Contributions::default());
        Live::derived(core.inputs.clone(), move || {
            let _held = &holder;
            let mut counted = counted.lock().expect("contributions poisoned");
            for item in reader.core.take_all(reader.id) {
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
        if let Some(reader) = &self.reader {
            self.core().remove_reader(reader.id);
        }
    }
}

struct ReaderGuard {
    core: Arc<Core>,
    id: usize,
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
    token: u64,
}

struct ClosedReq {
    relay: RelayUrl,
    connected: Live<bool>,
    message: String,
    sequence: u64,
}

struct NetworkState {
    initialized: bool,
    number: u64,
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

    fn results(&self, number: u64) -> (BTreeMap<RelayUrl, RelayReply>, bool) {
        let routing_pending = !self.initialized || self.number != number;
        let replies_current = !routing_pending;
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
                        current: replies_current && connected && request.eose_revision == revision,
                    })
                    .collect();
                let last_closed = replies_current
                    .then(|| closed.iter().max_by_key(|request| request.sequence))
                    .flatten();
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

fn reply_token_matches(core: &Core, key: &ReqKey, token: u64) -> bool {
    core.lock()
        .network
        .open
        .get(key)
        .is_some_and(|request| request.token == token)
}

fn handle_replies(
    core: &Core,
    replies: &mut VecDeque<(ReqKey, u64, ReqItem)>,
    number: u64,
) -> VecDeque<(ReqKey, u64, ReqItem)> {
    let mut refused = VecDeque::new();
    while let Some((key, token, item)) = replies.pop_front() {
        if reply_token_matches(core, &key, token) && !core.reply(&key, item.clone(), number) {
            refused.push_back((key, token, item));
        }
    }
    refused
}

/// Bridges the currently installed Events watch into the stable subscription
/// input set, replacing that watch whenever a live request field changes.
async fn run_watch(
    core: Arc<Core>,
    holder: Weak<Holder>,
    mut stop: watch::Receiver<bool>,
    mut watch_changes: Option<fava_live::Changes>,
    mut unsigned_changes: Option<fava_live::Changes>,
    mut request_changes: Option<fava_live::Changes>,
) {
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
                // Keep the same cursor after an ordinary wake. Reattaching at
                // the latest revision here can miss a delivery that lands
                // between `sync` draining the watch and creating the new
                // cursor. Request changes replace the watch and install a new
                // cursor in their own branch above.
                if closed {
                    watch_changes = None;
                }
            }
            closed = changed(&mut unsigned_changes) => {
                core.sync();
                if closed {
                    unsigned_changes = None;
                }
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
    let (items, mut received) = mpsc::unbounded_channel::<(ReqKey, u64, ReqItem)>();
    let mut route: Option<(Vec<Filter>, Route)> = None;
    let mut next_token = 0_u64;
    let mut retry: VecDeque<(ReqKey, u64, ReqItem)> = VecDeque::new();
    let mut deferred: VecDeque<(ReqKey, u64, ReqItem)> = VecDeque::new();
    // A request with no live field never changes: its cursor is closed.
    let mut wanted_inputs = core.request.inputs();
    wanted_inputs.push(Input::from(&core.on_relays));
    let mut wanted_changes =
        Some(Live::derived(wanted_inputs, || ()).changes()).filter(|changes| !changes.is_closed());
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        core.sync();
        // The filters, relay selection and number come from one applied
        // request level under the Core lock.
        let (applied, number) = {
            let state = core.lock();
            (state.applied.clone(), state.request_number)
        };
        let filters = applied.filters;
        let mut wanted: BTreeMap<ReqKey, (RelayUrl, Filter)> = BTreeMap::new();
        let mut want = |relay: &RelayUrl, filter: &Filter| {
            let key = (relay.clone(), filter_key(filter));
            wanted.insert(key, (relay.clone(), filter.clone()));
        };
        let routed = core.options.relay_work && core.options.routing;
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
        if core.options.relay_work {
            for relay in core.on_relays.snapshot().iter() {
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
            #[cfg(test)]
            REQS_OPENED.fetch_add(1, Ordering::Relaxed);
            next_token = next_token.wrapping_add(1);
            let token = next_token;
            let relay_handle = network
                .relays
                .relay_for(relay.clone(), core.options.account);
            let connected = relay_handle.connected();
            let req = relay_handle.req([filter]);
            let sender = items.clone();
            let forwarded = key.clone();
            let handle = tasks.spawn(async move {
                let mut req = req;
                while let Some(item) = req.next().await {
                    if sender.send((forwarded.clone(), token, item)).is_err() {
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
                    token,
                },
            ));
        }

        let opened_any = !opened.is_empty();
        core.sync();
        if core.lock().request_number != number {
            for (_, request) in opened {
                request.abort.abort();
            }
            continue;
        }
        let (stale, connected, network_changed, wakers) = {
            let mut state = core.lock();
            let mut wakers = Vec::new();
            let before_results = state.network.results(state.request_number).0;
            let previous_relays = relay_filters(&state.network.wanted);
            let was_initialized = state.network.initialized;
            let previous_number = state.network.number;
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
                for item in &route_items {
                    if let Some(waker) = reader.push(item.clone(), false, false) {
                        wakers.push(waker);
                    }
                }
            }
            state.network.initialized = true;
            state.network.number = number;
            state.network.wanted = wanted;
            let after_results = state.network.results(state.request_number).0;
            for (relay, reply) in &after_results {
                if reply.eose && !before_results.get(relay).is_some_and(|before| before.eose) {
                    for reader in state.readers.values_mut() {
                        if let Some(waker) = reader.push(Item::Eose(relay.clone()), false, false) {
                            wakers.push(waker);
                        }
                    }
                }
            }
            let changed = !was_initialized
                || previous_number != state.network.number
                || previous_wanted != state.network.wanted
                || before_closed != state.network.closed.len();
            let connected = changed.then(|| state.network.connected());
            (stale, connected, changed, wakers)
        };
        wake_all(wakers);
        if opened_any && !stale.is_empty() {
            tokio::time::sleep(REQ_HANDOFF_GRACE).await;
        }
        for abort in stale {
            abort.abort();
        }
        if network_changed {
            core.network_changed(connected);
        }

        let refused_again = handle_replies(&core, &mut retry, number);
        deferred.extend(refused_again);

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
                let Some((key, token, item)) = received_item else { continue };
                let token_matches = reply_token_matches(&core, &key, token);
                if token_matches && !core.reply(&key, item.clone(), number) {
                    retry.push_back((key, token, item));
                }
            }
        }
        retry.append(&mut deferred);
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
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Barrier, Condvar, mpsc as std_mpsc};
    use std::time::Duration;

    use fava_event_model::{Retention, VerifiedEvent};
    use fava_event_store::{EventStore, EventStoreError};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_relay::{Relay, channel_transport::ChannelTransport};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag};

    use super::*;

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    struct TestEvents {
        events: Events,
        path: PathBuf,
    }

    #[derive(Default)]
    struct QueryGate {
        state: Mutex<QueryGateState>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct QueryGateState {
        armed: bool,
        entered: bool,
        released: bool,
    }

    impl QueryGate {
        fn arm(&self) {
            let mut state = self.state.lock().unwrap();
            state.armed = true;
            state.entered = false;
            state.released = false;
        }

        fn wait_until_entered(&self) {
            let mut state = self.state.lock().unwrap();
            while !state.entered {
                state = self.changed.wait(state).unwrap();
            }
        }

        fn release(&self) {
            let mut state = self.state.lock().unwrap();
            state.released = true;
            self.changed.notify_all();
        }
    }

    #[derive(Clone)]
    struct GatedStore {
        inner: SqliteEventStore,
        gate: Arc<QueryGate>,
    }

    impl EventStore for GatedStore {
        fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
            self.inner.has_event_id(id)
        }

        fn save(
            &self,
            events: &[VerifiedEvent],
            source: &Source,
        ) -> Result<Vec<Retention>, EventStoreError> {
            self.inner.save(events, source)
        }

        fn query(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<Vec<EventRecord>, EventStoreError> {
            let mut state = self.gate.state.lock().unwrap();
            if state.armed {
                state.entered = true;
                self.gate.changed.notify_all();
                while !state.released {
                    state = self.gate.changed.wait(state).unwrap();
                }
                state.armed = false;
            }
            drop(state);
            self.inner.query(filters, sources)
        }

        fn count(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<u64, EventStoreError> {
            self.inner.count(filters, sources)
        }
    }

    impl Drop for TestEvents {
        fn drop(&mut self) {
            self.events.shutdown();
            cleanup(&self.path);
        }
    }

    fn cleanup(path: &Path) {
        let _ = fs::remove_file(path);
        for suffix in ["-wal", "-shm"] {
            let mut value = OsString::from(path.as_os_str());
            value.push(suffix);
            let _ = fs::remove_file(PathBuf::from(value));
        }
    }

    fn test_events() -> TestEvents {
        let path = std::env::temp_dir().join(format!(
            "fava-subscriptions-unit-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        TestEvents {
            events: Events::new(
                SqliteEventStore::<fava_event_model::SystemClock>::create(
                    &path,
                    Default::default(),
                )
                .unwrap(),
            ),
            path,
        }
    }

    fn event(keys: &Keys, kind: Kind, created_at: u64, content: &str) -> Event {
        EventBuilder::new(kind, content)
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
    }

    fn record(event: Event) -> EventRecord {
        EventRecord::new(Arc::new(event), [Source::Local])
    }

    fn id(index: u64) -> EventId {
        let mut bytes = [0_u8; 32];
        bytes[24..].copy_from_slice(&index.to_be_bytes());
        EventId::from_byte_array(bytes)
    }

    fn unsigned(keys: &Keys, index: u64) -> Arc<UnsignedEvent> {
        Arc::new(UnsignedEvent::new(
            keys.public_key(),
            Timestamp::from_secs(index),
            Kind::TextNote,
            Vec::<Tag>::new(),
            format!("unsigned {index}"),
        ))
    }

    fn accept(events: &Events, event: Event) {
        assert!(matches!(
            events.accept([event], Source::Local)[..],
            [Ok(())]
        ));
    }

    #[test]
    fn reader_queue_replaces_drops_and_reuses_entries() {
        let relay = RelayUrl::parse("wss://queue.example").unwrap();
        let signed = Match::Signed(record(event(&Keys::generate(), Kind::TextNote, 1, "one")));
        let id = signed.id();
        let mut queue = ReaderQueue::default();

        queue.push(Item::Eose(relay.clone()), false);
        queue.push(Item::Event(signed.clone()), true);
        assert_eq!(queue.slots.len(), 2);
        queue.push(Item::Removed(id), true);
        assert_eq!(queue.len, 1, "an unread add-and-remove was dropped");
        queue.push(
            Item::Closed {
                relay: relay.clone(),
                message: "done".into(),
            },
            false,
        );
        assert_eq!(queue.slots.len(), 2, "the freed slab entry was reused");
        assert_eq!(queue.pop(), Some(Item::Eose(relay.clone())));
        assert_eq!(
            queue.pop(),
            Some(Item::Closed {
                relay,
                message: "done".into()
            })
        );

        queue.push(Item::Event(signed.clone()), true);
        assert_eq!(queue.pop(), Some(Item::Event(signed.clone())));
        queue.push(Item::Event(signed), true);
        queue.push(Item::Removed(id), true);
        assert_eq!(queue.pop(), Some(Item::Removed(id)));
    }

    #[test]
    fn a_large_stalled_queue_shrinks_after_it_is_read() {
        let relay = RelayUrl::parse("wss://stalled.example").unwrap();
        let mut queue = ReaderQueue::default();
        for _ in 0..100_000 {
            queue.push(Item::Eose(relay.clone()), false);
        }
        assert_eq!(queue.len, 100_000);
        while queue.pop().is_some() {}
        assert!(queue.slots.capacity() <= 4);
        assert!(queue.unread.is_empty());
    }

    #[test]
    fn reader_queue_tracks_a_randomly_popped_view() {
        let matches: Vec<_> = (0..50)
            .map(|index| {
                Match::Unsigned(
                    id(index),
                    unsigned(&Keys::generate(), index.saturating_add(1)),
                )
            })
            .collect();
        let mut queue = ReaderQueue::default();
        let mut current = OrdMap::new();
        let mut seed = 0x9e37_79b9_u64;
        for step in 0..1_000 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let matched = matches[(seed as usize) % matches.len()].clone();
            if step % 3 == 0 {
                current.remove(&matched.id());
                queue.push(Item::Removed(matched.id()), true);
            } else {
                current.insert(matched.id(), matched.clone());
                queue.push(Item::Event(matched), true);
            }
            if seed & 3 == 0 {
                let _ = queue.pop();
            }
            let bound: BTreeSet<_> = queue.view.keys().chain(current.keys()).copied().collect();
            assert!(queue.unread.len() <= bound.len());
        }
        while queue.pop().is_some() {}
        assert_eq!(queue.view, current);
        assert!(queue.unread.is_empty());
    }

    #[test]
    fn stalled_readers_are_never_rebuilt_by_pushes() {
        QUEUE_REBUILDS.store(0, Ordering::Relaxed);
        let matches: Vec<_> = (0..100)
            .map(|index| {
                Match::Unsigned(
                    id(index),
                    unsigned(&Keys::generate(), index.saturating_add(1)),
                )
            })
            .collect();
        let mut readers: Vec<_> = (0..1_000).map(|_| ReaderQueue::default()).collect();
        for step in 0..5_000 {
            let matched = matches[step % matches.len()].clone();
            for reader in &mut readers {
                reader.push(Item::Event(matched.clone()), true);
            }
        }
        assert_eq!(QUEUE_REBUILDS.load(Ordering::Relaxed), 0);
        assert!(
            readers
                .iter()
                .all(|reader| reader.len == 100 && reader.unread.len() == 100)
        );
    }

    #[test]
    fn overlay_ties_use_the_same_order_as_nostr_events() {
        let keys = Keys::generate();
        let first = event(&keys, Kind::Metadata, 7, "a");
        let second = event(&keys, Kind::Metadata, 7, "b");
        let (winner, loser) = if first.id < second.id {
            (first, second)
        } else {
            (second, first)
        };
        let winner_match = Match::Signed(record(winner.clone()));
        let loser_match = Match::Signed(record(loser.clone()));
        assert_eq!(winner_match.wins_over(&loser_match), winner < loser);

        let current = [
            (loser.id, record(loser.clone())),
            (winner.id, record(winner.clone())),
        ]
        .into_iter()
        .collect();
        let shown = overlay_reference(&current, &HashMap::new());
        assert_eq!(
            shown.keys().copied().collect::<Vec<_>>(),
            [winner_match.id()]
        );

        let reversed = [
            (winner.id, record(winner.clone())),
            (loser.id, record(loser.clone())),
        ]
        .into_iter()
        .collect();
        assert_eq!(overlay_reference(&reversed, &HashMap::new()), shown);

        let cached_loser = [(loser.id, record(loser.clone()))].into_iter().collect();
        let live_winner = HashMap::from([(
            winner.id,
            Match::Unsigned(winner.id, Arc::new(UnsignedEvent::from(winner.clone()))),
        )]);
        assert_eq!(
            overlay_reference(&cached_loser, &live_winner)
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [winner.id]
        );

        let cached_winner = [(winner.id, record(winner.clone()))].into_iter().collect();
        let live_loser = HashMap::from([(
            loser.id,
            Match::Unsigned(loser.id, Arc::new(UnsignedEvent::from(loser))),
        )]);
        assert_eq!(
            overlay_reference(&cached_winner, &live_loser)
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [winner.id]
        );
    }

    #[tokio::test]
    async fn ten_thousand_results_recompute_one_id_and_clone_in_constant_time() {
        let owner = test_events();
        let keys = Keys::generate();
        let pending: Unsigned = (0..10_000)
            .map(|index| (id(index), unsigned(&keys, index.saturating_add(1))))
            .collect();
        let pending = Value::new(pending);
        let subscription = Subscriptions::new(owner.events.clone())
            .with_unsigned(pending.live())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert_eq!(subscription.live().snapshot().events.len(), 10_000);

        RECOMPUTED_IDS.store(0, Ordering::Relaxed);
        accept(
            &owner.events,
            event(&Keys::generate(), Kind::TextNote, 20_000, "one change"),
        );
        assert_eq!(subscription.live().snapshot().events.len(), 10_001);
        assert_eq!(RECOMPUTED_IDS.load(Ordering::Relaxed), 1);

        let first = subscription.live().snapshot();
        let second = subscription.live().snapshot();
        assert!(OrdMap::ptr_eq(&first.events, &second.events));
    }

    #[tokio::test]
    async fn repeated_results_share_the_persistent_event_map() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "cached");
        accept(&owner.events, note);
        let subscription = Subscriptions::new(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let first = subscription.live().snapshot();
        let second = subscription.live().snapshot();
        assert!(OrdMap::ptr_eq(&first.events, &second.events));
    }

    #[tokio::test]
    async fn unchanged_reads_skip_request_materialization() {
        REQUEST_MATERIALIZATIONS.store(0, Ordering::Relaxed);
        let owner = test_events();
        let subscription = Subscriptions::new(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert_eq!(REQUEST_MATERIALIZATIONS.load(Ordering::Relaxed), 1);
        for _ in 0..100 {
            let _ = subscription.live().snapshot();
        }
        assert_eq!(REQUEST_MATERIALIZATIONS.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn a_reader_reuses_one_changes_cursor_for_one_thousand_items() {
        DERIVED_WAKES.store(0, Ordering::Relaxed);
        let owner = test_events();
        let keys = Keys::generate();
        let pending: Unsigned = (0..1_000)
            .map(|index| (id(index), unsigned(&keys, index.saturating_add(1))))
            .collect();
        let mut subscription = Subscriptions::new(owner.events.clone())
            .with_unsigned(Live::fixed(pending))
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        for _ in 0..1_000 {
            assert!(matches!(subscription.next().await, Some(Item::Event(_))));
        }
        assert_eq!(DERIVED_WAKES.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn flat_map_empties_its_unread_index() {
        let owner = test_events();
        let keys = Keys::generate();
        let pending: Unsigned = (0..1_000)
            .map(|index| (id(index), unsigned(&keys, index.saturating_add(1))))
            .collect();
        let subscription = Subscriptions::new(owner.events.clone())
            .with_unsigned(Live::fixed(pending))
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let core = Arc::clone(subscription.core());
        let mapped = subscription.flat_map(|matched| [matched.id()]);
        assert_eq!(mapped.snapshot().len(), 1_000);
        let state = core.lock();
        let reader = state.readers.values().next().expect("flat-map reader");
        assert_eq!(reader.queue.len, 0);
        assert!(reader.queue.unread.is_empty());
    }

    #[tokio::test]
    async fn incremental_sync_matches_the_full_overlay_reference() {
        let owner = test_events();
        let alice = Keys::generate();
        let bob = Keys::generate();
        for index in 0..50 {
            accept(
                &owner.events,
                event(
                    if index % 2 == 0 { &alice } else { &bob },
                    Kind::TextNote,
                    index,
                    &format!("note {index}"),
                ),
            );
        }
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let unsigned = Value::new(Unsigned::new());
        let subscription = Subscriptions::new(owner.events.clone())
            .with_unsigned(unsigned.live())
            .subscribe(LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()))
            .unwrap();
        let core = subscription.core();

        let assert_reference = || {
            core.sync();
            let state = core.lock();
            let current = state.watch.current();
            assert_eq!(
                state.shown,
                overlay_reference(&current, &state.unsigned),
                "incremental results diverged from the full rebuild"
            );
        };
        assert_reference();
        for index in 50..250 {
            if index % 5 == 0 {
                authors
                    .set(BTreeSet::from([if index % 10 == 0 {
                        bob.public_key()
                    } else {
                        alice.public_key()
                    }]))
                    .unwrap();
            } else if index % 3 == 0 {
                let signed = event(
                    if index % 2 == 0 { &alice } else { &bob },
                    Kind::TextNote,
                    index,
                    &format!("unsigned {index}"),
                );
                unsigned
                    .set(BTreeMap::from([(
                        signed.id,
                        Arc::new(UnsignedEvent::from(signed)),
                    )]))
                    .unwrap();
            } else {
                accept(
                    &owner.events,
                    event(
                        if index % 2 == 0 { &alice } else { &bob },
                        Kind::TextNote,
                        index,
                        &format!("live {index}"),
                    ),
                );
            }
            assert_reference();
        }
    }

    #[tokio::test]
    #[ignore = "release-only secondary benchmark"]
    async fn subscription_bench() {
        fn percentile(mut samples: Vec<Duration>, percent: usize) -> Duration {
            samples.sort_unstable();
            samples[(samples.len() - 1) * percent / 100]
        }

        let owner = test_events();
        let keys = Keys::generate();
        let pending: Unsigned = (0..10_000)
            .map(|index| (id(index), unsigned(&keys, index.saturating_add(1))))
            .collect();
        let subscription = Subscriptions::new(owner.events.clone())
            .with_unsigned(Live::fixed(pending))
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let core = subscription.core();
        assert_eq!(core.results().events.len(), 10_000);

        let (current, unsigned) = {
            let state = core.lock();
            (state.watch.current(), state.unsigned.clone())
        };
        let before: Vec<_> = (0..100)
            .map(|_| {
                let started = std::time::Instant::now();
                assert_eq!(overlay_reference(&current, &unsigned).len(), 10_000);
                started.elapsed()
            })
            .collect();

        let mut updates = Vec::new();
        for index in 10_000..10_100 {
            accept(
                &owner.events,
                event(&Keys::generate(), Kind::TextNote, index, "update"),
            );
            let started = std::time::Instant::now();
            let _ = core.results();
            updates.push(started.elapsed());
        }

        let reads: Vec<_> = (0..10_000)
            .map(|_| {
                let started = std::time::Instant::now();
                let _ = core.results();
                started.elapsed()
            })
            .collect();
        let before_p50 = percentile(before, 50);
        let update_p99 = percentile(updates, 99);
        let read_p99 = percentile(reads, 99);
        eprintln!(
            "subscription overlay_reference p50={before_p50:?}, incremental update p99={update_p99:?}, results read p99={read_p99:?}"
        );
        assert!(
            update_p99 <= Duration::from_micros(50),
            "subscription update p99 {update_p99:?} exceeds 50 us"
        );
        assert!(
            read_p99 <= Duration::from_micros(1),
            "results read p99 {read_p99:?} exceeds 1 us"
        );
    }

    #[tokio::test]
    async fn replies_follow_the_applied_request_number_and_seed_late_readers() {
        let owner = test_events();
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let authors = Value::new(BTreeSet::from([alice]));
        let subscription = Subscriptions::new(owner.events.clone())
            .subscribe(LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()))
            .unwrap();
        let core = Arc::clone(subscription.core());
        let reader = core.add_reader(true);
        let relay = RelayUrl::parse("wss://reply.example").unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(alice);
        let key = (relay.clone(), filter_key(&filter));
        let connected = Value::new(true);
        let task = tokio::spawn(std::future::pending::<()>());
        {
            let mut state = core.lock();
            state
                .network
                .wanted
                .insert(key.clone(), (relay.clone(), filter));
            state.network.open.insert(
                key.clone(),
                OpenReq {
                    relay: relay.clone(),
                    connected: connected.live(),
                    abort: task.abort_handle(),
                    eose_revision: None,
                    token: 7,
                },
            );
        }
        let number = core.lock().request_number;
        let mut retry = VecDeque::from([(key.clone(), 7, ReqItem::Eose)]);
        let mut retry = handle_replies(&core, &mut retry, number.wrapping_sub(1));
        assert_eq!(retry.len(), 1, "the stale-number reply remains queued");
        assert!(core.lock().network.open[&key].eose_revision.is_none());
        assert!(handle_replies(&core, &mut retry, number).is_empty());
        assert_eq!(core.pop_or_wait(reader), Some(Item::Eose(relay.clone())));

        let late = core.add_reader(true);
        assert_eq!(
            core.pop_or_wait(late),
            Some(Item::RelayAdded {
                relay: relay.clone(),
                filters: vec![Filter::new().kind(Kind::TextNote).author(alice)]
            })
        );
        assert_eq!(core.pop_or_wait(late), Some(Item::Eose(relay.clone())));

        authors.set(BTreeSet::from([bob])).unwrap();
        assert!(
            !core.reply(&key, ReqItem::Eose, number),
            "reply's own sync applied the new request and refused the stale number"
        );
        assert!(!core.results().relays[&relay].eose);
        {
            let mut state = core.lock();
            let request = state.network.open.get_mut(&key).unwrap();
            request.token = 8;
            request.eose_revision = None;
        }
        assert!(!reply_token_matches(&core, &key, 7));
        let mut late = VecDeque::from([(key.clone(), 7, ReqItem::Eose)]);
        let current_number = core.lock().request_number;
        assert!(handle_replies(&core, &mut late, current_number).is_empty());
        assert!(core.lock().network.open[&key].eose_revision.is_none());
        task.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn request_refilter_holds_only_its_core_lock() {
        let path = std::env::temp_dir().join(format!(
            "fava-subscriptions-gated-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        let gate = Arc::new(QueryGate::default());
        let events = Events::new(GatedStore {
            inner: SqliteEventStore::create(&path, Default::default()).unwrap(),
            gate: Arc::clone(&gate),
        });
        let alice = Keys::generate();
        let bob = Keys::generate();
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let subscriptions = Subscriptions::new(events.clone());
        let subscription = subscriptions
            .subscribe(LiveFilter::from(Filter::new()).authors(authors.live()))
            .unwrap();
        let results = subscription.live();

        gate.arm();
        authors.set(BTreeSet::from([bob.public_key()])).unwrap();
        let first_results = results.clone();
        let first = std::thread::spawn(move || first_results.snapshot());
        gate.wait_until_entered();

        let second_results = results.clone();
        let (second_done, second_waiting) = std_mpsc::channel();
        let second = std::thread::spawn(move || {
            let snapshot = second_results.snapshot();
            second_done.send(()).unwrap();
            snapshot
        });
        assert!(
            second_waiting
                .recv_timeout(Duration::from_millis(50))
                .is_err()
        );

        let unrelated = event(&Keys::generate(), Kind::TextNote, 5, "unrelated");
        let accepting = events.clone();
        let (accepted, accepted_waiting) = std_mpsc::channel();
        let accept_thread = std::thread::spawn(move || {
            let result = accepting.accept([unrelated], Source::Local);
            accepted.send(result).unwrap();
        });
        let accepted = accepted_waiting
            .recv_timeout(Duration::from_secs(1))
            .expect("an unrelated accept waited on the Core");
        assert!(matches!(accepted[..], [Ok(())]));

        gate.release();
        first.join().unwrap();
        second.join().unwrap();
        accept_thread.join().unwrap();
        subscriptions.shutdown().await;
        events.shutdown();
        cleanup(&path);
    }

    #[tokio::test]
    async fn identical_requests_share_and_open_live_inputs_do_not() {
        WATCHES_OPENED.store(0, Ordering::Relaxed);
        let owner = test_events();
        let subscriptions = Subscriptions::new(owner.events.clone());
        let fixed = Filter::new().kind(Kind::TextNote);
        let first = subscriptions.subscribe(fixed.clone()).unwrap();
        let second = subscriptions.subscribe(fixed).unwrap();
        assert!(Arc::ptr_eq(first.core(), second.core()));
        assert_eq!(WATCHES_OPENED.load(Ordering::Relaxed), 1);

        let alice = Keys::generate().public_key();
        let left = Value::new(BTreeSet::from([alice]));
        let right = Value::new(BTreeSet::from([alice]));
        let left = subscriptions
            .subscribe(LiveFilter::from(Filter::new()).authors(left.live()))
            .unwrap();
        let right = subscriptions
            .subscribe(LiveFilter::from(Filter::new()).authors(right.live()))
            .unwrap();
        assert!(!Arc::ptr_eq(left.core(), right.core()));
        assert_eq!(WATCHES_OPENED.load(Ordering::Relaxed), 3);
    }

    #[tokio::test]
    async fn equal_open_values_do_not_share_or_change_each_other() {
        let owner = test_events();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_note = event(&alice, Kind::TextNote, 1, "alice");
        let bob_note = event(&bob, Kind::TextNote, 2, "bob");
        accept(&owner.events, alice_note.clone());
        accept(&owner.events, bob_note.clone());
        let left = Value::new(BTreeSet::from([alice.public_key()]));
        let right = Value::new(BTreeSet::from([alice.public_key()]));
        let subscriptions = Subscriptions::new(owner.events.clone());
        let left_subscription = subscriptions
            .subscribe(LiveFilter::from(Filter::new()).authors(left.live()))
            .unwrap();
        let right_subscription = subscriptions
            .subscribe(LiveFilter::from(Filter::new()).authors(right.live()))
            .unwrap();
        assert!(!Arc::ptr_eq(
            left_subscription.core(),
            right_subscription.core()
        ));

        left.set(BTreeSet::from([bob.public_key()])).unwrap();
        assert_eq!(
            left_subscription
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [bob_note.id]
        );
        assert_eq!(
            right_subscription
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [alice_note.id]
        );
    }

    #[tokio::test]
    async fn subscription_context_participates_in_sharing() {
        let owner = test_events();
        let base = Subscriptions::new(owner.events.clone());
        let relay = RelayUrl::parse("wss://sharing.example").unwrap();
        let options = SubscribeOptions {
            on_relays: BTreeSet::from([relay.clone()]),
            routing: false,
            ..SubscribeOptions::default()
        };
        let clone_a = base
            .subscribe_with(Request::new([Filter::new()]), options.clone())
            .unwrap();
        let clone_b = base
            .subscribe_with(Request::new([Filter::new()]), options.clone())
            .unwrap();
        assert!(Arc::ptr_eq(clone_a.core(), clone_b.core()));

        let other_options = SubscribeOptions {
            account: Some(Keys::generate().public_key()),
            ..options.clone()
        };
        let other = base
            .subscribe_with(Request::new([Filter::new()]), other_options)
            .unwrap();
        assert!(!Arc::ptr_eq(clone_a.core(), other.core()));

        let fixed_a = base
            .subscribe_with(Request::new([Filter::new()]), options.clone())
            .unwrap();
        let fixed_b = base
            .subscribe_with(Request::new([Filter::new()]), options)
            .unwrap();
        assert!(Arc::ptr_eq(fixed_a.core(), fixed_b.core()));

        let reference = Nip19Event::new(id(42));
        let referenced = base
            .subscribe(Request::new([Filter::new()]).event_references([reference]))
            .unwrap();
        let unreferenced = base.subscribe(Filter::new()).unwrap();
        assert!(!Arc::ptr_eq(referenced.core(), unreferenced.core()));

        let left_unsigned = Value::new(Unsigned::new());
        let right_unsigned = Value::new(Unsigned::new());
        let left = base
            .clone()
            .with_unsigned(left_unsigned.live())
            .subscribe(Filter::new())
            .unwrap();
        let right = base
            .clone()
            .with_unsigned(right_unsigned.live())
            .subscribe(Filter::new())
            .unwrap();
        assert!(!Arc::ptr_eq(left.core(), right.core()));
    }

    #[tokio::test]
    async fn sharing_seeds_each_reader_without_changing_an_existing_reader() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "cached");
        accept(&owner.events, note.clone());
        let subscriptions = Subscriptions::new(owner.events.clone());
        let mut first = subscriptions
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert!(matches!(first.next().await, Some(Item::Event(_))));
        let first_reader = first.reader.as_ref().unwrap().id;
        assert_eq!(first.core().lock().readers[&first_reader].queue.len, 0);

        let mut second = subscriptions
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert!(Arc::ptr_eq(first.core(), second.core()));
        assert_eq!(
            second.next().await,
            Some(Item::Event(Match::Signed(record(note))))
        );
        assert_eq!(first.core().lock().readers[&first_reader].queue.len, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn k_identical_subscriptions_apply_one_change_once() {
        for count in [1_usize, 100, 10_000] {
            WATCHES_OPENED.store(0, Ordering::Relaxed);
            SYNCS_WITH_CHANGES.store(0, Ordering::Relaxed);
            READER_PUSHES.store(0, Ordering::Relaxed);
            let owner = test_events();
            let subscriptions = Subscriptions::new(owner.events.clone());
            let mut opened: Vec<_> = (0..count)
                .map(|_| {
                    subscriptions
                        .subscribe(Filter::new().kind(Kind::TextNote))
                        .unwrap()
                })
                .collect();
            let core = Arc::clone(opened[0].core());
            let mut readers = tokio::task::JoinSet::new();
            for mut subscription in opened.drain(..) {
                readers.spawn(async move { subscription.next().await });
            }
            while core.lock().readers.len() != count {
                tokio::task::yield_now().await;
            }
            SYNCS_WITH_CHANGES.store(0, Ordering::Relaxed);
            READER_PUSHES.store(0, Ordering::Relaxed);
            let note = event(&Keys::generate(), Kind::TextNote, 1, "shared");
            let id = note.id;
            accept(&owner.events, note);
            while let Some(result) = readers.join_next().await {
                assert_eq!(
                    result.unwrap(),
                    Some(Item::Event(core.results().events[&id].clone()))
                );
            }
            assert_eq!(WATCHES_OPENED.load(Ordering::Relaxed), 1, "k={count}");
            assert_eq!(SYNCS_WITH_CHANGES.load(Ordering::Relaxed), 1, "k={count}");
            assert_eq!(
                READER_PUSHES.load(Ordering::Relaxed),
                count as u64,
                "k={count}"
            );
        }
    }

    #[test]
    fn equal_contexts_match_but_event_references_do_not() {
        let relay = RelayUrl::parse("wss://same.example").unwrap();
        let left = Request::new([Filter::new()]);
        let right = Request::new([Filter::new()]);
        let options = SubscribeOptions {
            on_relays: BTreeSet::from([relay]),
            routing: false,
            ..SubscribeOptions::default()
        };
        assert_eq!(left.key(&options, false), right.key(&options, false));
        assert!(left.same_live_inputs(&right));

        let referenced = right
            .clone()
            .event_references([Nip19Event::new(EventId::from_byte_array([0; 32]))]);
        assert_ne!(right.key(&options, false), referenced.key(&options, false));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn simultaneous_identical_subscribes_converge_on_one_core() {
        WATCHES_OPENED.store(0, Ordering::Relaxed);
        REQS_OPENED.store(0, Ordering::Relaxed);
        let owner = test_events();
        let relay = RelayUrl::parse("wss://race.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let events = owner.events.clone();
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let subscriptions = Subscriptions::new(owner.events.clone()).with_relays(None, pool);
        let barrier = Arc::new(Barrier::new(3));
        let threads: Vec<_> = (0..2)
            .map(|_| {
                let subscriptions = subscriptions.clone();
                let barrier = Arc::clone(&barrier);
                let relay = relay.clone();
                let runtime = tokio::runtime::Handle::current();
                std::thread::spawn(move || {
                    let _entered = runtime.enter();
                    barrier.wait();
                    subscriptions
                        .subscribe_with(
                            Request::new([Filter::new().kind(Kind::TextNote)]),
                            SubscribeOptions {
                                on_relays: BTreeSet::from([relay]),
                                routing: false,
                                ..SubscribeOptions::default()
                            },
                        )
                        .unwrap()
                })
            })
            .collect();
        barrier.wait();
        let mut opened: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert!(Arc::ptr_eq(opened[0].core(), opened[1].core()));
        assert!(WATCHES_OPENED.load(Ordering::Relaxed) <= 2);
        tokio::time::timeout(Duration::from_secs(1), async {
            while REQS_OPENED.load(Ordering::Relaxed) != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the winning Core did not open its REQ");
        assert_eq!(REQS_OPENED.load(Ordering::Relaxed), 1);
        assert_eq!(subscriptions.holder_count(), 1);
        drop(opened.pop());
        assert_eq!(subscriptions.holder_count(), 1);
        drop(opened.pop());
        assert_eq!(subscriptions.holder_count(), 0);
        subscriptions.shutdown().await;
    }

    #[tokio::test]
    async fn dropping_many_distinct_requests_empties_holders() {
        let owner = test_events();
        let subscriptions = Subscriptions::new(owner.events.clone());
        for kind in 1_000..11_000 {
            drop(
                subscriptions
                    .subscribe(Filter::new().kind(Kind::Custom(kind)))
                    .unwrap(),
            );
        }
        assert_eq!(subscriptions.holder_count(), 0);
    }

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
