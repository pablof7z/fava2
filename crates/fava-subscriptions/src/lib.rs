//! One event level over accepted events and retained publications.
//!
//! Results are computed from the current value of every live filter field, so
//! they never mix old and new inputs. A task per subscription keeps the
//! network in step: it routes the current request, holds a REQ for each routed
//! relay and filter, and reports each relay's EOSE and CLOSED. Relays only
//! bring events into the accepted Events owner.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use fava_event_model::{Clock, SystemClock, deletes};
use fava_event_store::EventStoreError;
use fava_events::{Change, EventRecord, Events, Source, Watch, WatchOptions};
use fava_live::{Input, Live, Value};
use fava_publications::{PublicationStore, Publications};
use fava_relay::{Req, ReqPhase, ReqState};
use fava_relay_pools::RelayPool;
use fava_routing::{Route, RouteRequest, RoutedRead, Routing};
use imbl::OrdMap;
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{
    Event, EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag, Timestamp,
};
use tokio::sync::{Notify, watch};
use tokio_util::task::TaskTracker;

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
        let filters = self
            .filters
            .iter()
            .filter_map(LiveFilter::current)
            .collect();
        AppliedRequest { filters }
    }

    fn key(&self, options: &SubscribeOptions) -> RequestKey {
        RequestKey {
            filters: self.filters.iter().map(LiveFilter::key).collect(),
            event_references: self.event_references.clone(),
            options: options.clone(),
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

/// What a subscription yields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// An event starts matching, or its Event or sources change.
    Event(EventRecord),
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
    /// Some open REQ is not written on the relay's current connection.
    Pending,
    /// Every open REQ is written on the relay's current connection.
    Active,
    /// The relay closed every REQ, with the last message it sent.
    Closed(String),
}

impl Default for RelayStatus {
    fn default() -> Self {
        Self::Pending
    }
}

/// What this subscription asks from one relay and the relay's current reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelayReply {
    /// The route's narrowed filters, sent to this relay without recomputation.
    pub filters: Vec<Filter>,
    pub status: RelayStatus,
    /// Every open REQ on the current connection has answered with EOSE.
    pub eosed: bool,
    /// The last CLOSED message from this relay, including when another REQ is open.
    pub closed: Option<String>,
}

/// A subscription's current results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results {
    pub events: OrdMap<EventId, EventRecord>,
    pub relays: BTreeMap<RelayUrl, RelayReply>,
    /// True when routing is settled and every routed relay has eosed or is Closed.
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

struct Network {
    routing: Option<Routing>,
    relays: RelayPool,
}

#[derive(Clone)]
struct PublicationLevel {
    revision: u64,
    records: OrdMap<EventId, EventRecord>,
}

trait PublicationEvents: Send + Sync {
    fn current(&self) -> PublicationLevel;
    fn changes(&self) -> watch::Receiver<u64>;
}

struct PublicationOwner<P: PublicationStore>(Publications<P>);

impl<P: PublicationStore> PublicationEvents for PublicationOwner<P> {
    fn current(&self) -> PublicationLevel {
        let snapshot = self.0.current();
        let mut records = OrdMap::new();
        for publication in snapshot.publications() {
            let event = publication.event();
            records
                .entry(event.id)
                .or_insert_with(|| EventRecord::new(Arc::new(event.clone()), [Source::Local]));
        }
        PublicationLevel {
            revision: snapshot.revision(),
            records,
        }
    }

    fn changes(&self) -> watch::Receiver<u64> {
        self.0.subscribe_changes()
    }
}

trait LevelClock: Send + Sync {
    fn now(&self) -> Timestamp;
    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

struct ClockOwner<C: Clock>(C);

impl<C: Clock> LevelClock for ClockOwner<C> {
    fn now(&self) -> Timestamp {
        self.0.now()
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.0.wait_until(deadline)
    }
}

fn filters_without_limits(filters: &[Filter]) -> Vec<Filter> {
    filters
        .iter()
        .cloned()
        .map(|mut filter| {
            filter.limit = None;
            filter
        })
        .collect()
}

fn coordinate(event: &Event) -> Option<(PublicKey, Kind, String)> {
    if event.kind.is_replaceable() {
        Some((event.pubkey, event.kind, String::new()))
    } else if event.kind.is_addressable() {
        Some((
            event.pubkey,
            event.kind,
            event.tags.identifier().unwrap_or_default().to_owned(),
        ))
    } else {
        None
    }
}

fn support_filters(publications: &OrdMap<EventId, EventRecord>) -> Vec<Filter> {
    let mut filters = Vec::new();
    for record in publications.values() {
        let event = record.event();
        filters.push(Filter::new().id(event.id));
        if let Some(coordinate) = event.coordinate() {
            filters.push(Filter::from(coordinate));
        }
        filters.push(Filter::new().author(event.pubkey).kind(Kind::EventDeletion));
    }
    filters
}

fn merge_sources(event: Arc<Event>, records: impl IntoIterator<Item = EventRecord>) -> EventRecord {
    let mut sources = BTreeSet::new();
    for record in records {
        sources.extend(record.sources().iter().cloned());
    }
    EventRecord::new(event, sources)
}

type CoordinateKey = (PublicKey, Kind, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EventRank {
    created_at: Reverse<Timestamp>,
    id: EventId,
}

impl EventRank {
    fn of(event: &Event) -> Self {
        Self {
            created_at: Reverse(event.created_at),
            id: event.id,
        }
    }
}

struct FilterSelection {
    filter: Filter,
    selected: BTreeSet<EventRank>,
    waiting: BTreeSet<EventRank>,
    ranks: BTreeMap<EventId, EventRank>,
}

impl FilterSelection {
    fn new(filter: Filter) -> Self {
        Self {
            filter,
            selected: BTreeSet::new(),
            waiting: BTreeSet::new(),
            ranks: BTreeMap::new(),
        }
    }

    fn remove(&mut self, id: EventId) -> Vec<(EventId, bool)> {
        let Some(rank) = self.ranks.remove(&id) else {
            return Vec::new();
        };
        if self.waiting.remove(&rank) {
            return Vec::new();
        }
        if !self.selected.remove(&rank) {
            return Vec::new();
        }
        let mut changes = vec![(id, false)];
        if let Some(next) = self.waiting.pop_first() {
            self.selected.insert(next);
            changes.push((next.id, true));
        }
        changes
    }

    fn insert(&mut self, record: &EventRecord) -> Vec<(EventId, bool)> {
        if !self.filter.match_event(record.event(), Default::default()) {
            return Vec::new();
        }
        let rank = EventRank::of(record.event());
        self.ranks.insert(rank.id, rank);
        let Some(limit) = self.filter.limit else {
            self.selected.insert(rank);
            return vec![(rank.id, true)];
        };
        if self.selected.len() < limit {
            self.selected.insert(rank);
            return vec![(rank.id, true)];
        }
        let Some(worst) = self.selected.last().copied() else {
            self.waiting.insert(rank);
            return Vec::new();
        };
        if rank < worst {
            self.selected.remove(&worst);
            self.waiting.insert(worst);
            self.selected.insert(rank);
            vec![(worst.id, false), (rank.id, true)]
        } else {
            self.waiting.insert(rank);
            Vec::new()
        }
    }
}

struct LevelIndex {
    sources: Option<BTreeSet<Source>>,
    merged: BTreeMap<EventId, EventRecord>,
    eligible: BTreeMap<EventId, EventRecord>,
    output_ids: BTreeSet<EventId>,
    coordinate_members: BTreeMap<CoordinateKey, BTreeSet<EventRank>>,
    coordinate_winners: BTreeMap<CoordinateKey, EventId>,
    deletions_by_id: BTreeMap<EventId, BTreeSet<EventId>>,
    deletions_by_coordinate: BTreeMap<CoordinateKey, BTreeSet<EventId>>,
    expiration_by_id: BTreeMap<EventId, Timestamp>,
    expirations: BTreeMap<Timestamp, BTreeSet<EventId>>,
    visible: BTreeMap<EventId, EventRecord>,
    filters: Vec<FilterSelection>,
    selection_counts: BTreeMap<EventId, usize>,
    shown: OrdMap<EventId, EventRecord>,
}

impl LevelIndex {
    fn new(
        caller: &OrdMap<EventId, EventRecord>,
        support: &OrdMap<EventId, EventRecord>,
        publications: &OrdMap<EventId, EventRecord>,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
        now: Timestamp,
    ) -> Self {
        let mut level = Self {
            sources: sources.cloned(),
            merged: BTreeMap::new(),
            eligible: BTreeMap::new(),
            output_ids: caller.keys().chain(publications.keys()).copied().collect(),
            coordinate_members: BTreeMap::new(),
            coordinate_winners: BTreeMap::new(),
            deletions_by_id: BTreeMap::new(),
            deletions_by_coordinate: BTreeMap::new(),
            expiration_by_id: BTreeMap::new(),
            expirations: BTreeMap::new(),
            visible: BTreeMap::new(),
            filters: filters.iter().cloned().map(FilterSelection::new).collect(),
            selection_counts: BTreeMap::new(),
            shown: OrdMap::new(),
        };
        let ids: BTreeSet<_> = caller
            .keys()
            .chain(support.keys())
            .chain(publications.keys())
            .copied()
            .collect();
        for id in ids {
            if let Some(record) = merged_record(id, caller, support, publications) {
                level.install_merged(record, now);
            }
        }
        let coordinates: Vec<_> = level.coordinate_members.keys().cloned().collect();
        for coordinate in coordinates {
            level.recompute_coordinate_winner(&coordinate);
        }
        for id in level.output_ids.clone() {
            if let Some(record) = level.visible_record(id) {
                level.visible.insert(id, record);
            }
        }
        let visible: Vec<_> = level.visible.values().cloned().collect();
        for record in visible {
            for index in 0..level.filters.len() {
                let changes = level.filters[index].insert(&record);
                level.apply_selection_changes(changes);
            }
        }
        for (id, count) in &level.selection_counts {
            if *count != 0
                && let Some(record) = level.visible.get(id)
            {
                level.shown.insert(*id, record.clone());
            }
        }
        level
    }

    fn apply(
        &mut self,
        caller: &OrdMap<EventId, EventRecord>,
        support: &OrdMap<EventId, EventRecord>,
        publications: &OrdMap<EventId, EventRecord>,
        changes: &[Change],
        now: Timestamp,
    ) -> (Vec<Item>, usize, usize, usize) {
        let mut ids: BTreeSet<_> = changes
            .iter()
            .map(|change| match change {
                Change::Added(record) => record.event().id,
                Change::Removed(id) => *id,
            })
            .collect();
        let expired = self.expired_ids(now);
        let expired_count = expired.len();
        ids.extend(expired);
        if ids.is_empty() {
            return (Vec::new(), 0, 0, 0);
        }

        let before = self.shown.clone();
        let mut affected = BTreeSet::new();
        let mut affected_coordinates = BTreeSet::new();
        for id in &ids {
            if let Some(record) = self.eligible.get(id).cloned() {
                self.add_impacts(&record, &mut affected, &mut affected_coordinates);
            } else {
                affected.insert(*id);
            }
        }
        for coordinate in &affected_coordinates {
            if let Some(winner) = self.coordinate_winners.get(coordinate) {
                affected.insert(*winner);
            }
        }

        for id in &ids {
            self.remove_record(*id);
        }
        for id in &ids {
            self.output_ids.remove(id);
            if caller.contains_key(id) || publications.contains_key(id) {
                self.output_ids.insert(*id);
            }
            if let Some(record) = merged_record(*id, caller, support, publications) {
                self.install_merged(record, now);
            }
        }

        for id in &ids {
            if let Some(record) = self.eligible.get(id).cloned() {
                self.add_impacts(&record, &mut affected, &mut affected_coordinates);
            } else {
                affected.insert(*id);
            }
        }
        for id in affected.clone() {
            if let Some(record) = self.eligible.get(&id)
                && let Some(key) = coordinate(record.event())
            {
                affected_coordinates.insert(key);
            }
        }
        for coordinate in &affected_coordinates {
            if let Some(members) = self.coordinate_members.get(coordinate) {
                affected.extend(members.iter().map(|rank| rank.id));
            }
            if let Some(winner) = self.coordinate_winners.get(coordinate) {
                affected.insert(*winner);
            }
            self.recompute_coordinate_winner(coordinate);
            if let Some(winner) = self.coordinate_winners.get(coordinate) {
                affected.insert(*winner);
            }
        }

        let mut touched = affected.clone();
        for id in affected {
            let next = self.visible_record(id);
            let previous = self.visible.remove(&id);
            if previous == next {
                if let Some(record) = next {
                    self.visible.insert(id, record);
                }
                continue;
            }
            for index in 0..self.filters.len() {
                let removed = self.filters[index].remove(id);
                touched.extend(removed.iter().map(|(changed, _)| *changed));
                self.apply_selection_changes(removed);
                if let Some(record) = &next {
                    let inserted = self.filters[index].insert(record);
                    touched.extend(inserted.iter().map(|(changed, _)| *changed));
                    self.apply_selection_changes(inserted);
                }
            }
            if let Some(record) = next {
                self.visible.insert(id, record);
            }
        }

        for id in &touched {
            if self.selection_counts.get(id).copied().unwrap_or(0) != 0 {
                if let Some(record) = self.visible.get(id) {
                    self.shown.insert(*id, record.clone());
                } else {
                    self.shown.remove(id);
                }
            } else {
                self.shown.remove(id);
            }
        }
        let record_visits = touched.len();
        let changed: Vec<_> = touched
            .into_iter()
            .filter(|id| before.get(id) != self.shown.get(id))
            .collect();
        let mut items = Vec::with_capacity(changed.len());
        for id in &changed {
            if let Some(record) = self.shown.get(id) {
                items.push(Item::Event(record.clone()));
            }
        }
        for id in &changed {
            if before.contains_key(id) && !self.shown.contains_key(id) {
                items.push(Item::Removed(*id));
            }
        }
        (items, changed.len(), record_visits, expired_count)
    }

    fn expiration(&self) -> Option<Timestamp> {
        self.expirations.keys().next().copied()
    }

    fn expired_ids(&self, now: Timestamp) -> BTreeSet<EventId> {
        self.expirations
            .range(..=now)
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect()
    }

    fn install_merged(&mut self, record: EventRecord, now: Timestamp) {
        let id = record.event().id;
        let admitted = self.sources.as_ref().is_none_or(|allowed| {
            record
                .sources()
                .iter()
                .any(|source| allowed.contains(source))
        });
        self.merged.insert(id, record.clone());
        if !admitted {
            return;
        }
        if let Some(expiration) = record.event().tags.expiration()
            && expiration >= now
        {
            let deadline = Timestamp::from_secs(expiration.as_secs().saturating_add(1));
            self.expiration_by_id.insert(id, deadline);
            self.expirations.entry(deadline).or_default().insert(id);
        }
        if !record.event().is_expired_at(now) {
            self.add_eligible(record);
        }
    }

    fn remove_record(&mut self, id: EventId) {
        if let Some(deadline) = self.expiration_by_id.remove(&id)
            && let Some(ids) = self.expirations.get_mut(&deadline)
        {
            ids.remove(&id);
            if ids.is_empty() {
                self.expirations.remove(&deadline);
            }
        }
        if let Some(record) = self.eligible.remove(&id) {
            if let Some(key) = coordinate(record.event())
                && let Some(members) = self.coordinate_members.get_mut(&key)
            {
                members.remove(&EventRank::of(record.event()));
                if members.is_empty() {
                    self.coordinate_members.remove(&key);
                }
            }
            if record.event().kind == Kind::EventDeletion {
                for target in record.event().tags.event_ids() {
                    remove_index_value(&mut self.deletions_by_id, &target, id);
                }
                for target in record.event().tags.coordinates() {
                    remove_index_value(
                        &mut self.deletions_by_coordinate,
                        &(target.public_key, target.kind, target.identifier),
                        id,
                    );
                }
            }
        }
        self.merged.remove(&id);
    }

    fn add_eligible(&mut self, record: EventRecord) {
        let id = record.event().id;
        if let Some(key) = coordinate(record.event()) {
            self.coordinate_members
                .entry(key)
                .or_default()
                .insert(EventRank::of(record.event()));
        }
        if record.event().kind == Kind::EventDeletion {
            for target in record.event().tags.event_ids() {
                self.deletions_by_id.entry(target).or_default().insert(id);
            }
            for target in record.event().tags.coordinates() {
                self.deletions_by_coordinate
                    .entry((target.public_key, target.kind, target.identifier))
                    .or_default()
                    .insert(id);
            }
        }
        self.eligible.insert(id, record);
    }

    fn add_impacts(
        &self,
        record: &EventRecord,
        ids: &mut BTreeSet<EventId>,
        coordinates: &mut BTreeSet<CoordinateKey>,
    ) {
        ids.insert(record.event().id);
        if let Some(key) = coordinate(record.event()) {
            self.add_coordinate_impact(&key, ids, coordinates);
        }
        if record.event().kind != Kind::EventDeletion {
            return;
        }
        for target in record.event().tags.event_ids() {
            ids.insert(target);
            if let Some(target_record) = self.eligible.get(&target)
                && deletes(record.event(), target_record.event())
                && let Some(key) = coordinate(target_record.event())
            {
                self.add_coordinate_impact(&key, ids, coordinates);
            }
        }
        for target in record.event().tags.coordinates() {
            let key = (target.public_key, target.kind, target.identifier);
            if let Some(members) = self.coordinate_members.get(&key) {
                for member in members {
                    if let Some(target_record) = self.eligible.get(&member.id)
                        && deletes(record.event(), target_record.event())
                    {
                        ids.insert(member.id);
                    }
                }
            }
            self.add_coordinate_impact(&key, ids, coordinates);
        }
    }

    fn add_coordinate_impact(
        &self,
        key: &CoordinateKey,
        ids: &mut BTreeSet<EventId>,
        coordinates: &mut BTreeSet<CoordinateKey>,
    ) {
        coordinates.insert(key.clone());
        if let Some(members) = self.coordinate_members.get(key) {
            ids.extend(members.iter().map(|rank| rank.id));
        }
        if let Some(winner) = self.coordinate_winners.get(key) {
            ids.insert(*winner);
        }
    }

    fn recompute_coordinate_winner(&mut self, key: &CoordinateKey) {
        let winner = self.coordinate_members.get(key).and_then(|members| {
            members
                .iter()
                .map(|rank| rank.id)
                .find(|id| !self.is_deleted(*id))
        });
        if let Some(winner) = winner {
            self.coordinate_winners.insert(key.clone(), winner);
        } else {
            self.coordinate_winners.remove(key);
        }
    }

    fn visible_record(&self, id: EventId) -> Option<EventRecord> {
        if !self.output_ids.contains(&id) || self.is_deleted(id) {
            return None;
        }
        let record = self.eligible.get(&id)?;
        if let Some(key) = coordinate(record.event())
            && self.coordinate_winners.get(&key) != Some(&id)
        {
            return None;
        }
        Some(record.clone())
    }

    fn is_deleted(&self, id: EventId) -> bool {
        let Some(target) = self.eligible.get(&id) else {
            return false;
        };
        let mut candidates = BTreeSet::new();
        if let Some(deletions) = self.deletions_by_id.get(&id) {
            candidates.extend(deletions);
        }
        if let Some(key) = coordinate(target.event())
            && let Some(deletions) = self.deletions_by_coordinate.get(&key)
        {
            candidates.extend(deletions);
        }
        candidates.into_iter().any(|deletion| {
            self.eligible
                .get(deletion)
                .is_some_and(|deletion| deletes(deletion.event(), target.event()))
        })
    }

    fn apply_selection_changes(&mut self, changes: Vec<(EventId, bool)>) {
        for (id, selected) in changes {
            if selected {
                *self.selection_counts.entry(id).or_default() += 1;
            } else if let Some(count) = self.selection_counts.get_mut(&id) {
                *count -= 1;
                if *count == 0 {
                    self.selection_counts.remove(&id);
                }
            }
        }
    }
}

fn merged_record(
    id: EventId,
    caller: &OrdMap<EventId, EventRecord>,
    support: &OrdMap<EventId, EventRecord>,
    publications: &OrdMap<EventId, EventRecord>,
) -> Option<EventRecord> {
    let accepted = caller.get(&id).or_else(|| support.get(&id));
    let event = accepted
        .map(EventRecord::event_arc)
        .or_else(|| publications.get(&id).map(EventRecord::event_arc))?;
    Some(merge_sources(
        event,
        caller
            .get(&id)
            .into_iter()
            .chain(support.get(&id))
            .chain(publications.get(&id))
            .cloned(),
    ))
}

fn remove_index_value<K: Ord + Clone>(
    index: &mut BTreeMap<K, BTreeSet<EventId>>,
    key: &K,
    id: EventId,
) {
    if let Some(ids) = index.get_mut(key) {
        ids.remove(&id);
        if ids.is_empty() {
            index.remove(key);
        }
    }
}

/// Opens subscriptions.
#[derive(Clone)]
pub struct Subscriptions {
    store: Events,
    publications: Arc<dyn PublicationEvents>,
    clock: Arc<dyn LevelClock>,
    cores: Arc<Mutex<Vec<Weak<Core>>>>,
    holders: Arc<Mutex<HashMap<RequestKey, Vec<Weak<Holder>>>>>,
    network: Option<Arc<Network>>,
    tasks: TaskTracker,
    stop: watch::Sender<bool>,
    #[cfg(test)]
    test_metrics: Arc<TestOwnerMetrics>,
}

#[cfg(test)]
#[derive(Default)]
struct TestOwnerMetrics {
    watches_opened: AtomicU64,
    reqs_opened: AtomicU64,
}

impl Subscriptions {
    /// Opens the one event level over the accepted Events and Publications owners.
    pub fn new<P: PublicationStore>(events: Events, publications: Publications<P>) -> Self {
        Self::with_clock(events, publications, SystemClock)
    }

    fn with_clock<P: PublicationStore, C: Clock>(
        events: Events,
        publications: Publications<P>,
        clock: C,
    ) -> Self {
        Self::with_owners(
            events,
            Arc::new(PublicationOwner(publications)),
            Arc::new(ClockOwner(clock)),
        )
    }

    fn with_owners(
        events: Events,
        publications: Arc<dyn PublicationEvents>,
        clock: Arc<dyn LevelClock>,
    ) -> Self {
        Self {
            store: events,
            publications,
            clock,
            cores: Arc::new(Mutex::new(Vec::new())),
            holders: Arc::new(Mutex::new(HashMap::new())),
            network: None,
            tasks: TaskTracker::new(),
            stop: watch::channel(false).0,
            #[cfg(test)]
            test_metrics: Arc::new(TestOwnerMetrics::default()),
        }
    }

    /// Asks `relays` for what subscriptions want, routed by `routing`.
    pub fn with_relays(mut self, routing: Option<Routing>, relays: RelayPool) -> Self {
        self.network = Some(Arc::new(Network { routing, relays }));
        self
    }

    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        self.subscribe_with(request, SubscribeOptions::default())
    }

    /// Reads the current one event level without retaining relay work.
    pub fn query(
        &self,
        filters: &[Filter],
        mut options: SubscribeOptions,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        options.relay_work = false;
        options.routing = false;
        let subscription = self.open(Request::new(filters.iter().cloned()), options, false)?;
        let mut records: Vec<_> = subscription
            .core()
            .results()
            .events
            .values()
            .cloned()
            .collect();
        records.sort_unstable_by(|left, right| left.event().cmp(right.event()));
        Ok(records)
    }

    /// Counts distinct current records without applying filter limits.
    pub fn count(
        &self,
        filters: &[Filter],
        options: SubscribeOptions,
    ) -> Result<u64, EventStoreError> {
        let filters = filters_without_limits(filters);
        Ok(self.query(&filters, options)?.len() as u64)
    }

    /// Retains a relay-free observation of the same event level as subscribe.
    pub fn watch(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        self.watch_with(request, SubscribeOptions::default())
    }

    /// Retains a relay-free observation with explicit cache and source policy.
    pub fn watch_with(
        &self,
        request: impl Into<Request>,
        mut options: SubscribeOptions,
    ) -> Result<Subscription, SubscribeError> {
        options.relay_work = false;
        options.routing = false;
        self.open(request.into(), options, true)
            .map_err(|error| SubscribeError::Store(error.to_string()))
    }

    pub fn subscribe_with(
        &self,
        request: impl Into<Request>,
        options: SubscribeOptions,
    ) -> Result<Subscription, SubscribeError> {
        self.open(request.into(), options, true)
            .map_err(|error| SubscribeError::Store(error.to_string()))
    }

    fn open(
        &self,
        mut request: Request,
        options: SubscribeOptions,
        retained: bool,
    ) -> Result<Subscription, EventStoreError> {
        for live_filter in &mut request.filters {
            live_filter.filter.search = None;
        }
        let key = request.key(&options);
        {
            let mut holders = self.holders.lock().expect("subscription holders poisoned");
            if let Some(bucket) = holders.get_mut(&key) {
                bucket.retain(|holder| holder.strong_count() != 0);
                if let Some(holder) = bucket
                    .iter()
                    .filter_map(Weak::upgrade)
                    .find(|holder| holder.matches(&request))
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
        self.test_metrics
            .watches_opened
            .fetch_add(1, Ordering::Relaxed);
        let mut publication_changes = self.publications.changes();
        let first_publications = self.publications.current();
        let (caller_watch, caller_opening) = self.store.watch_with_options(
            filters_without_limits(&applied.filters),
            WatchOptions {
                include_history: options.include_history,
                sources: None,
            },
        )?;
        let (support_watch, support_opening) = self.store.watch_with_options(
            support_filters(&first_publications.records),
            WatchOptions {
                include_history: true,
                sources: None,
            },
        )?;
        let mut publications = first_publications;
        if publication_changes.has_changed().unwrap_or(false) {
            // Register the edge before the first owner read. Only an observed
            // edge can require a second read during opening; later edges stay
            // pending for the Core's first sync.
            publication_changes.borrow_and_update();
            publications = self.publications.current();
            support_watch
                .refilter(support_filters(&publications.records))
                .map_err(|error| EventStoreError::new(std::io::Error::other(error)))?;
        }
        let initial_caller_changes = {
            let changes = caller_watch.live().changes();
            (!changes.is_closed()).then_some(changes)
        };
        let initial_support_changes = {
            let changes = support_watch.live().changes();
            (!changes.is_closed()).then_some(changes)
        };
        let initial_request_changes = Some(Live::derived(request.inputs(), || ()).changes())
            .filter(|changes| !changes.is_closed());
        let relay_view = Value::new(0_u64);
        let watch_changes = Value::new(0_u64);
        let mut inputs = request.inputs();
        inputs.push(Input::from(watch_changes.live()));
        inputs.push(Input::from(relay_view.live()));
        drop(caller_opening);
        drop(support_opening);
        let revisions = request.revisions();
        // No relay network, or this subscription resolves no relay work:
        // `Held::request_number` starts equal to `CoreState::request_number`
        // (below), so results read `eose == true` from the first read and
        // `run_network` is never spawned for it.
        let relay_work_resolved = self.network.is_some() && options.relay_work;
        let core = Arc::new(Core {
            store: Mutex::new(Some(self.store.clone())),
            publications: Mutex::new(Some(Arc::clone(&self.publications))),
            publication_changes: Mutex::new(publication_changes.clone()),
            clock: Arc::clone(&self.clock),
            request: request.clone(),
            options,
            inputs,
            relay_view,
            watch_changes,
            state: Mutex::new(CoreState {
                held: Held {
                    request_number: if relay_work_resolved { 0 } else { 1 },
                    route: None,
                    reqs: BTreeMap::new(),
                },
                reported: BTreeMap::new(),
                reported_closed: BTreeSet::new(),
                revisions,
                applied,
                request_number: 1,
                caller_watch,
                support_watch,
                publications,
                publications_dirty: true,
                level: None,
                expiration: None,
                shown: OrdMap::new(),
                readers: ReaderSlab::default(),
                initialized: false,
                error: None,
                #[cfg(test)]
                level_metrics: LevelMetrics {
                    request_materializations: 1,
                    ..LevelMetrics::default()
                },
            }),
            released: Notify::new(),
            #[cfg(test)]
            test_owner_metrics: Arc::clone(&self.test_metrics),
        });
        core.sync();
        let holder = Arc::new(Holder {
            core: Arc::clone(&core),
            holders: if retained {
                Arc::downgrade(&self.holders)
            } else {
                Weak::new()
            },
            key: key.clone(),
        });
        let holder = if retained {
            let mut holders = self.holders.lock().expect("subscription holders poisoned");
            let bucket = holders.entry(key).or_default();
            bucket.retain(|holder| holder.strong_count() != 0);
            if let Some(shared) = bucket
                .iter()
                .filter_map(Weak::upgrade)
                .find(|shared| shared.matches(&request))
            {
                shared
            } else {
                bucket.push(Arc::downgrade(&holder));
                Arc::clone(&holder)
            }
        } else {
            holder
        };
        if !Arc::ptr_eq(&holder.core, &core) {
            return Ok(Subscription {
                holder,
                reader: None,
            });
        }
        if retained {
            let mut cores = self.cores.lock().expect("subscriptions poisoned");
            cores.retain(|core| core.strong_count() != 0);
            cores.push(Arc::downgrade(&core));
        }
        if retained && !*self.stop.borrow() {
            self.tasks.spawn(run_watch(
                Arc::clone(&core),
                Arc::downgrade(&holder),
                self.stop.subscribe(),
                initial_caller_changes,
                initial_support_changes,
                publication_changes,
                initial_request_changes,
            ));
        }
        if retained
            && relay_work_resolved
            && let Some(network) = &self.network
            && !*self.stop.borrow()
        {
            self.tasks.spawn(run_network(
                core,
                Arc::downgrade(&holder),
                Arc::clone(network),
                self.stop.subscribe(),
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
            // Results stay readable; neither durable owner remains held.
            {
                let state = core.lock();
                state.caller_watch.close();
                state.support_watch.close();
            }
            let store = core
                .store
                .lock()
                .expect("subscription store poisoned")
                .take();
            let publications = core
                .publications
                .lock()
                .expect("subscription publications poisoned")
                .take();
            drop(store);
            drop(publications);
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
    held: Held,
    /// The relay view last handed to readers, for `Core::sync`'s diff.
    reported: BTreeMap<RelayUrl, RelayReply>,
    /// `ReqKey`s already reported `Closed`, pruned to the currently held set
    /// each sync so a reacquired REQ is reported again.
    reported_closed: BTreeSet<ReqKey>,
    revisions: Vec<u64>,
    applied: AppliedRequest,
    request_number: u64,
    caller_watch: Watch,
    support_watch: Watch,
    publications: PublicationLevel,
    publications_dirty: bool,
    level: Option<LevelIndex>,
    expiration: Option<Timestamp>,
    shown: OrdMap<EventId, EventRecord>,
    readers: ReaderSlab,
    initialized: bool,
    error: Option<String>,
    #[cfg(test)]
    level_metrics: LevelMetrics,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LevelMetrics {
    full_builds: u64,
    full_record_visits: u64,
    drained_added: u64,
    drained_removed: u64,
    incremental_record_visits: u64,
    expired_records: u64,
    support_refilters: u64,
    syncs_with_changes: u64,
    reader_pushes: u64,
    request_materializations: u64,
    derived_wakes: u64,
}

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
    view: OrdMap<EventId, EventRecord>,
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
                self.view.insert(event.event().id, event.clone());
            }
            Item::Removed(id) => {
                self.view.remove(id);
            }
            _ => {}
        }
    }

    fn push(&mut self, item: Item, tracks_view: bool) {
        let event_id = match &item {
            Item::Event(event) => Some(event.event().id),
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
            self.unread.remove(&event.event().id);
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
                Item::Event(event) => Some(event.event().id),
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
    publications: Mutex<Option<Arc<dyn PublicationEvents>>>,
    publication_changes: Mutex<watch::Receiver<u64>>,
    clock: Arc<dyn LevelClock>,
    request: Request,
    options: SubscribeOptions,
    /// Everything results depend on: live fields, owner watches, and the relay view.
    inputs: Vec<Input>,
    /// Bumped by `sync` whenever the relay view changed, waking `Live<Results>` holders.
    relay_view: Value<u64>,
    watch_changes: Value<u64>,
    state: Mutex<CoreState>,
    released: Notify,
    #[cfg(test)]
    test_owner_metrics: Arc<TestOwnerMetrics>,
}

/// Keeps a subscription's work alive while held.
struct Holder {
    core: Arc<Core>,
    holders: Weak<Mutex<HashMap<RequestKey, Vec<Weak<Holder>>>>>,
    key: RequestKey,
}

impl Holder {
    fn matches(&self, request: &Request) -> bool {
        self.core.request.same_live_inputs(request)
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        // Release relay demand here, synchronously: dropping `route` and
        // every held `Req` now, rather than depending on `run_network`
        // noticing and exiting, is what makes release happen with the last
        // holder and not wait on a background task (spec: "Dropping a
        // subscription releases its work"). A network task pass mid-install
        // sees `holder.strong_count() == 0` under this same lock and drops
        // what it built instead of installing it.
        let released = {
            let mut state = self.core.lock();
            state.held.route = None;
            std::mem::take(&mut state.held.reqs)
        };
        drop(released);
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

impl Core {
    fn lock(&self) -> std::sync::MutexGuard<'_, CoreState> {
        self.state.lock().expect("subscription state poisoned")
    }

    /// Brings results up to date with the current inputs, queueing an item
    /// for each change to every reader.
    fn sync(&self) {
        self.refresh_publications_on_edge();
        // Read live inputs before taking the lock: a derived input may compute
        // from another subscription. Applying their materialized request is
        // still one operation under this Core's lock.
        let revisions = self.request.revisions();
        let applied = (self.lock().revisions != revisions).then(|| self.request.current());
        #[cfg(test)]
        if applied.is_some() {
            self.lock().level_metrics.request_materializations += 1;
        }
        let mut state = self.lock();
        let hold_started = RECORD_SYNC_HOLDS.load(Ordering::Acquire).then(Instant::now);
        let mut wakers = Vec::with_capacity(state.readers.len());
        // Decision 3 (subscription-demand-composition): read the held REQs'
        // levels before advancing the combined event opening below, so a REQ
        // read as Eosed here is guaranteed to have its preceding Events
        // already drained by this same pass.
        let held_states = read_held_states(&state.held);
        let mut request_applied = false;
        if state.revisions != revisions
            && let Some(applied) = applied
        {
            match state
                .caller_watch
                .refilter(filters_without_limits(&applied.filters))
            {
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
        let caller = state.caller_watch.drain();
        let support = state.support_watch.drain();
        #[cfg(test)]
        {
            let mut added = 0_u64;
            let mut removed = 0_u64;
            for change in caller.changes.iter().chain(&support.changes) {
                match change {
                    Change::Added(_) => added += 1,
                    Change::Removed(_) => removed += 1,
                }
            }
            state.level_metrics.drained_added += added;
            state.level_metrics.drained_removed += removed;
        }
        let mut ephemeral = Vec::new();
        for change in &caller.changes {
            if let Change::Added(record) = change
                && record.event().kind.is_ephemeral()
                && self.options.sources.as_ref().is_none_or(|allowed| {
                    record
                        .sources()
                        .iter()
                        .any(|source| allowed.contains(source))
                })
            {
                ephemeral.push(Item::Event(record.clone()));
            }
        }
        let now = self.clock.now();
        let deadline_elapsed = state.expiration.is_some_and(|deadline| deadline <= now);
        let event_changed = !state.initialized
            || request_applied
            || state.publications_dirty
            || !caller.changes.is_empty()
            || !support.changes.is_empty()
            || deadline_elapsed;
        if !event_changed {
            let relay_changed = self.push_relay_items(&mut state, &held_states, &mut wakers);
            drop(state);
            if relay_changed {
                let next = *self.relay_view.snapshot() + 1;
                let _ = self.relay_view.set(next);
            }
            wake_all(wakers);
            if let Some(started) = hold_started {
                LONGEST_SYNC_HOLD_NANOS.fetch_max(
                    started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
                    Ordering::Relaxed,
                );
            }
            return;
        }
        let rebuild = !state.initialized || request_applied || state.publications_dirty;
        let items = if rebuild {
            let before = state.shown.clone();
            #[cfg(test)]
            {
                let record_visits =
                    caller.current.len() + support.current.len() + state.publications.records.len();
                state.level_metrics.full_builds += 1;
                state.level_metrics.full_record_visits += record_visits as u64;
            }
            let level = LevelIndex::new(
                &caller.current,
                &support.current,
                &state.publications.records,
                &state.applied.filters,
                self.options.sources.as_ref(),
                now,
            );
            state.shown = level.shown.clone();
            state.expiration = level.expiration();
            state.level = Some(level);
            state.publications_dirty = false;
            let affected: BTreeSet<_> = before
                .keys()
                .chain(state.shown.keys())
                .filter(|id| before.get(*id) != state.shown.get(*id))
                .copied()
                .collect();
            let mut items = Vec::with_capacity(affected.len());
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
            items
        } else {
            let mut changes = caller.changes;
            changes.extend(support.changes);
            let mut level = state
                .level
                .take()
                .expect("initialized subscription has a level index");
            let (items, _changed_count, _record_visits, _expired_count) = level.apply(
                &caller.current,
                &support.current,
                &state.publications.records,
                &changes,
                now,
            );
            state.shown = level.shown.clone();
            state.expiration = level.expiration();
            state.level = Some(level);
            #[cfg(test)]
            {
                state.level_metrics.incremental_record_visits += _record_visits as u64;
                state.level_metrics.expired_records += _expired_count as u64;
            }
            items
        };
        if !items.is_empty() {
            #[cfg(test)]
            {
                state.level_metrics.syncs_with_changes += 1;
                state.level_metrics.reader_pushes +=
                    (state.readers.len().saturating_mul(items.len())) as u64;
            }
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
        let relay_changed = self.push_relay_items(&mut state, &held_states, &mut wakers);
        drop(state);
        if relay_changed {
            let next = *self.relay_view.snapshot() + 1;
            let _ = self.relay_view.set(next);
        }
        if let Some(started) = hold_started {
            LONGEST_SYNC_HOLD_NANOS.fetch_max(
                started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
                Ordering::Relaxed,
            );
        }
        wake_all(wakers);
    }

    /// Decision 3: queues `RelayAdded`/`RelayRemoved`/`Eose` per relay and
    /// `Closed` per `ReqKey` from the difference between `state.reported`
    /// and the fold of `held_states`, then replaces `state.reported`.
    /// Returns whether the relay view changed.
    fn push_relay_items(
        &self,
        state: &mut CoreState,
        held_states: &BTreeMap<ReqKey, ReqState>,
        wakers: &mut Vec<Waker>,
    ) -> bool {
        let routing_pending = state.held.request_number != state.request_number;
        let current = fold_relays(&state.held, held_states, routing_pending);
        let mut items = Vec::new();
        // Added, then Removed, then Eose: a request change holds every
        // wanted REQ before releasing the unwanted ones, so a relay the new
        // request adds is reported before one it drops or one that settles
        // again once routing has caught up.
        for (relay, reply) in &current {
            if !state.reported.contains_key(relay) {
                items.push(Item::RelayAdded {
                    relay: relay.clone(),
                    filters: reply.filters.clone(),
                });
            }
        }
        for relay in state.reported.keys() {
            if !current.contains_key(relay) {
                items.push(Item::RelayRemoved(relay.clone()));
            }
        }
        for (relay, reply) in &current {
            let was_eosed = state
                .reported
                .get(relay)
                .is_some_and(|reported| reported.eosed);
            if reply.eosed && !was_eosed {
                items.push(Item::Eose(relay.clone()));
            }
        }
        // While routing is pending, a REQ reading Closed answers the
        // previous request; folded as Asked above, and not reported here
        // either, so it is reported once routing catches up.
        let mut reported_closed: BTreeSet<ReqKey> = state
            .reported_closed
            .iter()
            .filter(|key| state.held.reqs.contains_key(*key))
            .cloned()
            .collect();
        if !routing_pending {
            for (key, req_state) in held_states {
                if let ReqPhase::Closed(message) = &req_state.phase
                    && !reported_closed.contains(key)
                    && let Some(held_req) = state.held.reqs.get(key)
                {
                    items.push(Item::Closed {
                        relay: held_req.relay.clone(),
                        message: message.clone(),
                    });
                    reported_closed.insert(key.clone());
                }
            }
        }
        let changed = !items.is_empty() || current != state.reported;
        if !items.is_empty() {
            for reader in state.readers.values_mut() {
                for item in &items {
                    if let Some(waker) = reader.push(item.clone(), false, false) {
                        wakers.push(waker);
                    }
                }
            }
        }
        state.reported = current;
        state.reported_closed = reported_closed;
        changed
    }

    fn refresh_publications(&self) {
        let owner = self
            .publications
            .lock()
            .expect("subscription publications poisoned")
            .as_ref()
            .cloned();
        let Some(owner) = owner else {
            return;
        };
        let publications = owner.current();
        self.apply_publications(publications);
    }

    fn apply_publications(&self, publications: PublicationLevel) {
        let mut state = self.lock();
        if publications.revision <= state.publications.revision {
            return;
        }
        if publications.records == state.publications.records {
            state.publications.revision = publications.revision;
            return;
        }
        if let Err(reason) = state
            .support_watch
            .refilter(support_filters(&publications.records))
        {
            state.error = Some(reason);
            return;
        }
        #[cfg(test)]
        {
            state.level_metrics.support_refilters += 1;
        }
        state.publications = publications;
        state.publications_dirty = true;
        state.error = None;
    }

    fn refresh_publications_on_edge(&self) {
        let observed = *self
            .publication_changes
            .lock()
            .expect("publication changes poisoned")
            .borrow_and_update();
        let applied = self.lock().publications.revision;
        if observed > applied {
            self.refresh_publications();
        }
    }

    fn expiration(&self) -> Option<Timestamp> {
        self.lock().expiration
    }

    #[cfg(test)]
    fn level_metrics(&self) -> LevelMetrics {
        self.lock().level_metrics
    }

    fn results(&self) -> Results {
        self.sync();
        let state = self.lock();
        let held_states = read_held_states(&state.held);
        let routing_pending = state.held.request_number != state.request_number;
        let relays = fold_relays(&state.held, &held_states, routing_pending);
        let eose = results_eose(routing_pending, &relays);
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
        let held_states = read_held_states(&state.held);
        let routing_pending = state.held.request_number != state.request_number;
        let relays = fold_relays(&state.held, &held_states, routing_pending);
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
            if reply.eosed {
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

    fn current_caller_changes(&self) -> Option<fava_live::Changes> {
        let changes = self.lock().caller_watch.live().changes();
        (!changes.is_closed()).then_some(changes)
    }

    fn current_support_changes(&self) -> Option<fava_live::Changes> {
        let changes = self.lock().support_watch.live().changes();
        (!changes.is_closed()).then_some(changes)
    }

    fn notify_watch_change(&self) {
        let next = *self.watch_changes.snapshot() + 1;
        let _ = self.watch_changes.set(next);
    }
}

/// design.md Decision 2, task 1.2's mapping: every held REQ on a relay
/// `Closed` folds to `RelayStatus::Closed` (the last message, in `states`'
/// order), not eosed; of the rest (not `Closed`), all `Pending` folds to
/// `Pending`, any other mix folds to `Active`, and the relay has eosed when
/// every open REQ has.
/// `states` is never empty: callers only fold a relay with at least one held REQ.
fn relay_status(states: &[ReqState]) -> (RelayStatus, bool) {
    let open: Vec<&ReqState> = states
        .iter()
        .filter(|state| !matches!(state.phase, ReqPhase::Closed(_)))
        .collect();
    if open.is_empty() {
        let message = states
            .iter()
            .rev()
            .find_map(|state| match &state.phase {
                ReqPhase::Closed(message) => Some(message.clone()),
                _ => None,
            })
            .expect("a relay with no open REQ has at least one closed REQ");
        return (RelayStatus::Closed(message), false);
    }
    let eosed = open.iter().all(|state| state.eosed);
    if open
        .iter()
        .all(|state| matches!(state.phase, ReqPhase::Pending))
    {
        return (RelayStatus::Pending, eosed);
    }
    (RelayStatus::Active, eosed)
}

fn whole_subscription_eose<'a>(
    routing_pending: bool,
    relays: impl IntoIterator<Item = &'a RelayReply>,
) -> bool {
    !routing_pending
        && relays
            .into_iter()
            .all(|reply| reply.eosed || matches!(reply.status, RelayStatus::Closed(_)))
}

#[cfg(test)]
fn one_level_reference(
    caller: &OrdMap<EventId, EventRecord>,
    support: &OrdMap<EventId, EventRecord>,
    publications: &OrdMap<EventId, EventRecord>,
    filters: &[Filter],
    sources: Option<&BTreeSet<Source>>,
    now: Timestamp,
) -> OrdMap<EventId, EventRecord> {
    // Deliberately straightforward test oracle: do not call the production
    // reducer or its source/coordinate helpers.
    let mut accepted = BTreeMap::<EventId, Vec<EventRecord>>::new();
    for record in caller.values().chain(support.values()) {
        accepted
            .entry(record.event().id)
            .or_default()
            .push(record.clone());
    }
    let mut level = BTreeMap::<EventId, EventRecord>::new();
    for (id, copies) in accepted {
        let mut all_sources = BTreeSet::new();
        for copy in &copies {
            all_sources.extend(copy.sources().iter().cloned());
        }
        if let Some(publication) = publications.get(&id) {
            all_sources.extend(publication.sources().iter().cloned());
        }
        level.insert(id, EventRecord::new(copies[0].event_arc(), all_sources));
    }
    for (id, publication) in publications {
        level.entry(*id).or_insert_with(|| publication.clone());
    }
    level.retain(|_, record| {
        !record.event().is_expired_at(now)
            && sources.is_none_or(|allowed| {
                record
                    .sources()
                    .iter()
                    .any(|source| allowed.contains(source))
            })
    });

    let deletions: Vec<_> = level
        .values()
        .filter(|record| record.event().kind == Kind::EventDeletion)
        .cloned()
        .collect();
    let deleted: BTreeSet<_> = level
        .values()
        .filter(|record| {
            deletions
                .iter()
                .any(|deletion| deletes(deletion.event(), record.event()))
        })
        .map(|record| record.event().id)
        .collect();
    level.retain(|id, _| !deleted.contains(id));

    let mut by_coordinate = BTreeMap::<(PublicKey, Kind, String), Vec<EventId>>::new();
    for record in level.values() {
        let event = record.event();
        let key = if event.kind.is_replaceable() {
            Some((event.pubkey, event.kind, String::new()))
        } else if event.kind.is_addressable() {
            Some((
                event.pubkey,
                event.kind,
                event.tags.identifier().unwrap_or_default().to_owned(),
            ))
        } else {
            None
        };
        if let Some(key) = key {
            by_coordinate.entry(key).or_default().push(event.id);
        }
    }
    for ids in by_coordinate.values() {
        let winner = ids
            .iter()
            .filter_map(|id| level.get(id))
            .min_by(|left, right| left.event().cmp(right.event()))
            .map(|record| record.event().id);
        for id in ids {
            if Some(*id) != winner {
                level.remove(id);
            }
        }
    }

    let output_ids: BTreeSet<_> = caller.keys().chain(publications.keys()).copied().collect();
    let mut selected = BTreeSet::new();
    for filter in filters {
        let mut matches: Vec<_> = level
            .values()
            .filter(|record| {
                output_ids.contains(&record.event().id)
                    && filter.match_event(record.event(), Default::default())
            })
            .collect();
        matches.sort_unstable_by(|left, right| left.event().cmp(right.event()));
        selected.extend(
            matches
                .into_iter()
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(|record| record.event().id),
        );
    }
    level
        .into_iter()
        .filter(|(id, _)| selected.contains(id))
        .collect()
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
            {
                self.core().lock().level_metrics.derived_wakes += 1;
            }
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
        f: impl Fn(&EventRecord) -> I + Send + Sync + 'static,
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
                        counted.replace(current.event().id, values);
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

/// A relay and a filter's identity as a map key: the filter's fields are
/// ordered sets, so equal filters print alike.
type ReqKey = (RelayUrl, String);

/// One relay-and-filter pair's demand: holding `req` is the demand, and its
/// state is read from it, never mirrored.
struct HeldReq {
    relay: RelayUrl,
    /// The route's narrowed filters, reported as `RelayReply::filters`
    /// without recomputation.
    filters: Vec<Filter>,
    req: Req,
}

/// A subscription's relay demand: one route for the applied request and one
/// REQ per relay-and-filter pair that request wants. Release is this value's
/// own drop (`Holder::drop`), not a background task's cleanup.
struct Held {
    /// The applied request this demand was built for.
    request_number: u64,
    route: Option<Route>,
    reqs: BTreeMap<ReqKey, HeldReq>,
}

/// Reads every held REQ's current state, once per fold (design.md Decision 3).
fn read_held_states(held: &Held) -> BTreeMap<ReqKey, ReqState> {
    held.reqs
        .iter()
        .map(|(key, held_req)| (key.clone(), (*held_req.req.state().snapshot()).clone()))
        .collect()
}

/// design.md Decision 2: a relay's status and reply is the fold of the
/// states of the REQs this subscription holds on it. `states` must hold
/// every current state for every `ReqKey` in `held.reqs`.
///
/// While `held.request_number` has not caught up with the applied request
/// (`routing_pending`), an `Eosed` or `Closed` state is a settled answer to
/// the *previous* request, not the one results now show: it folds as active
/// and not eosed here, so a relay never reads settled for a request it has not yet run.
fn fold_relays(
    held: &Held,
    states: &BTreeMap<ReqKey, ReqState>,
    routing_pending: bool,
) -> BTreeMap<RelayUrl, RelayReply> {
    let mut by_relay: BTreeMap<RelayUrl, Vec<(&HeldReq, ReqState)>> = BTreeMap::new();
    for (key, held_req) in &held.reqs {
        let mut state = states
            .get(key)
            .expect("read_held_states covers every held REQ")
            .clone();
        if routing_pending && (state.eosed || matches!(state.phase, ReqPhase::Closed(_))) {
            state = ReqState {
                phase: ReqPhase::Active,
                eosed: false,
            };
        }
        by_relay
            .entry(held_req.relay.clone())
            .or_default()
            .push((held_req, state));
    }
    by_relay
        .into_iter()
        .map(|(relay, entries)| {
            let filters = entries
                .iter()
                .flat_map(|(held_req, _)| held_req.filters.iter().cloned())
                .collect();
            let states: Vec<ReqState> = entries.iter().map(|(_, state)| state.clone()).collect();
            let (status, eosed) = relay_status(&states);
            let closed = states.iter().rev().find_map(|state| match &state.phase {
                ReqPhase::Closed(message) => Some(message.clone()),
                _ => None,
            });
            (
                relay,
                RelayReply {
                    filters,
                    status,
                    eosed,
                    closed,
                },
            )
        })
        .collect()
}

/// design.md Decision 1: `Results::eose` is settled routing (the held demand
/// matches the applied request) with every relay Eosed or Closed.
fn results_eose(routing_pending: bool, relays: &BTreeMap<RelayUrl, RelayReply>) -> bool {
    whole_subscription_eose(routing_pending, relays.values())
}

/// Bridges the currently installed Events watch into the stable subscription
/// input set, replacing that watch whenever a live request field changes.
async fn run_watch(
    core: Arc<Core>,
    holder: Weak<Holder>,
    mut stop: watch::Receiver<bool>,
    mut caller_changes: Option<fava_live::Changes>,
    mut support_changes: Option<fava_live::Changes>,
    mut publication_changes: watch::Receiver<u64>,
    mut request_changes: Option<fava_live::Changes>,
) {
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        let expiration = core.expiration();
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
                caller_changes = core.current_caller_changes();
            }
            closed = changed(&mut caller_changes) => {
                core.sync();
                core.notify_watch_change();
                // Keep the same cursor after an ordinary wake. Reattaching at
                // the latest revision here can miss a delivery that lands
                // between `sync` draining the watch and creating the new
                // cursor. Request changes replace the watch and install a new
                // cursor in their own branch above.
                if closed {
                    caller_changes = None;
                }
            }
            closed = changed(&mut support_changes) => {
                core.sync();
                core.notify_watch_change();
                if closed {
                    support_changes = None;
                }
            }
            publication = publication_changes.changed() => {
                if publication.is_ok() {
                    publication_changes.borrow_and_update();
                    core.sync();
                    core.notify_watch_change();
                    support_changes = core.current_support_changes();
                }
            }
            _ = wait_for_expiration(Arc::clone(&core.clock), expiration) => {
                core.sync();
                core.notify_watch_change();
            }
        }
    }
}

async fn wait_for_expiration(clock: Arc<dyn LevelClock>, expiration: Option<Timestamp>) {
    match expiration {
        Some(expiration) => clock.wait_until(expiration).await,
        None => std::future::pending().await,
    }
}

/// design.md Decision 5: reconciles held demand with the applied request
/// each pass - moving still-wanted REQs, taking a new one for each new
/// `ReqKey`, reusing the route when the applied filters did not change - then
/// waits for whatever would change that decision. Release is `Held`'s own
/// drop, driven by `Holder::drop`; this loop never aborts or closes anything
/// itself.
async fn run_network(
    core: Arc<Core>,
    holder: Weak<Holder>,
    network: Arc<Network>,
    mut stop: watch::Receiver<bool>,
) {
    // Filters the currently held route was built from, to decide whether to
    // reuse it (Decision 5 step 3). Holds no demand of its own.
    let mut applied_route_filters: Option<Vec<Filter>> = None;
    // A request with no live field never changes: its cursor is closed.
    let mut wanted_changes = Some(Live::derived(core.request.inputs(), || ()).changes())
        .filter(|changes| !changes.is_closed());
    loop {
        if holder.strong_count() == 0 {
            break;
        }
        core.sync();
        // The filters and number come from one applied request level under
        // the Core lock.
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
        let mut previous_route = core.lock().held.route.clone();
        let route: Option<Route> = if routed && !filters.is_empty() {
            network.routing.as_ref().map(|routing| {
                if applied_route_filters.as_ref() == Some(&filters)
                    && let Some(reused) = previous_route.take()
                {
                    reused
                } else {
                    let references = RoutedRead::with_event_references(
                        core.request.event_references.iter().cloned(),
                    );
                    applied_route_filters = Some(filters.clone());
                    routing.route(RouteRequest::read(filters.clone(), &references))
                }
            })
        } else {
            applied_route_filters = None;
            None
        };
        // A clone of a route that was not reused would retain its registration
        // while parked.
        drop(previous_route);
        // Created before the destinations are read, so a route change in
        // between still wakes this pass.
        let mut route_changes = route
            .as_ref()
            .map(|route| route.live().changes())
            .filter(|changes| !changes.is_closed());
        if let Some(current) = &route {
            for destination in current.snapshot().destinations() {
                for filter in destination.filters() {
                    want(destination.relay(), filter);
                }
            }
        }
        if core.options.relay_work {
            for relay in &core.options.on_relays {
                for filter in &filters {
                    want(relay, filter);
                }
            }
        }

        // Add-before-release, no window: every wanted REQ is held in the
        // next `Held` before the previous one - holding what is no longer
        // wanted - drops outside the lock.
        enum Pass {
            Installed,
            Stale,
            Released,
        }
        let outcome = {
            let mut state = core.lock();
            if holder.strong_count() == 0 {
                Pass::Released
            } else if state.request_number != number {
                Pass::Stale
            } else {
                let mut next_reqs: BTreeMap<ReqKey, HeldReq> = BTreeMap::new();
                for (key, (relay, filter)) in &wanted {
                    if let Some(existing) = state.held.reqs.remove(key) {
                        next_reqs.insert(key.clone(), existing);
                    } else {
                        let relay_handle = network
                            .relays
                            .relay_for(relay.clone(), core.options.account);
                        let req = relay_handle.req([filter.clone()]);
                        #[cfg(test)]
                        core.test_owner_metrics
                            .reqs_opened
                            .fetch_add(1, Ordering::Relaxed);
                        next_reqs.insert(
                            key.clone(),
                            HeldReq {
                                relay: relay.clone(),
                                filters: vec![filter.clone()],
                                req,
                            },
                        );
                    }
                }
                let previous_held = std::mem::replace(
                    &mut state.held,
                    Held {
                        request_number: number,
                        route: route.clone(),
                        reqs: next_reqs,
                    },
                );
                drop(state);
                drop(previous_held);
                Pass::Installed
            }
        };
        // Cursors are created before the post-install sync so a change after
        // this point wakes them and a change before it is seen by the sync.
        match outcome {
            Pass::Released => break,
            Pass::Stale => continue,
            Pass::Installed => {}
        }
        // A wake here is the only thing a REQ state change needs (Decision 5).
        let mut held_changes = {
            let state = core.lock();
            let states: Vec<Input> = state
                .held
                .reqs
                .values()
                .map(|held_req| Input::from(held_req.req.state()))
                .collect();
            (!states.is_empty())
                .then(|| Live::derived(states, || ()).changes())
                .filter(|changes| !changes.is_closed())
        };
        // The pass's own clone would keep the route registration alive past
        // the last holder; only `Held` may hold it while parked.
        drop(route);
        core.sync();
        tokio::select! {
            biased;
            _ = stopped(&mut stop) => break,
            _ = core.released.notified() => {}
            closed = changed(&mut wanted_changes) => if closed { wanted_changes = None },
            // A closed route cursor is not waited on again: the next pass
            // filters it out and keeps the relays already routed.
            _ = changed(&mut route_changes) => {}
            _ = changed(&mut held_changes) => {}
        }
    }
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

    use fava_accounts::Accounts;
    use fava_event_model::{ManualClock, Retention, VerifiedEvent};
    use fava_event_store::{EventStore, EventStoreError};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_publications::{MemoryPublicationStore, Publications, PublishOptions};
    use fava_relay::{Relay, channel_transport::ChannelTransport};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Signature, Tag};

    use super::*;

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    struct TestEvents {
        events: Events,
        path: PathBuf,
    }

    struct TestPublicationEvents {
        level: Mutex<PublicationLevel>,
        changes: watch::Sender<u64>,
        reads: AtomicU64,
        after_read: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl TestPublicationEvents {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                level: Mutex::new(PublicationLevel {
                    revision: 0,
                    records: OrdMap::new(),
                }),
                changes: watch::channel(0).0,
                reads: AtomicU64::new(0),
                after_read: Mutex::new(None),
            })
        }

        fn after_next_read(&self, action: impl FnOnce() + Send + 'static) {
            *self.after_read.lock().unwrap() = Some(Box::new(action));
        }

        fn replace(&self, records: OrdMap<EventId, EventRecord>, notify: bool) {
            let revision = {
                let mut level = self.level.lock().unwrap();
                level.revision = level.revision.wrapping_add(1);
                level.records = records;
                level.revision
            };
            if notify {
                self.changes.send_replace(revision);
            }
        }
    }

    impl PublicationEvents for TestPublicationEvents {
        fn current(&self) -> PublicationLevel {
            self.reads.fetch_add(1, Ordering::Relaxed);
            let level = self.level.lock().unwrap().clone();
            let action = self.after_read.lock().unwrap().take();
            if let Some(action) = action {
                action();
            }
            level
        }

        fn changes(&self) -> watch::Receiver<u64> {
            self.changes.subscribe()
        }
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

    fn subscriptions(events: Events) -> Subscriptions {
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            events.clone(),
        )
        .unwrap();
        Subscriptions::new(events, publications)
    }

    fn subscriptions_with_test_publications(
        events: Events,
        publications: Arc<TestPublicationEvents>,
    ) -> Subscriptions {
        Subscriptions::with_owners(events, publications, Arc::new(ClockOwner(SystemClock)))
    }

    fn subscriptions_with_clock(
        events: Events,
        clock: ManualClock,
    ) -> (Subscriptions, Publications<MemoryPublicationStore>) {
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            events.clone(),
        )
        .unwrap();
        (
            Subscriptions::with_clock(events, publications.clone(), clock),
            publications,
        )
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

    fn invalid_signature(event: &Event) -> Event {
        Event::new(
            event.id,
            event.pubkey,
            event.created_at,
            event.kind,
            event.tags.clone(),
            event.content.clone(),
            Signature::from_byte_array([1; 64]),
        )
    }

    fn id(index: u64) -> EventId {
        let mut bytes = [0_u8; 32];
        bytes[24..].copy_from_slice(&index.to_be_bytes());
        EventId::from_byte_array(bytes)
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
        let signed = record(event(&Keys::generate(), Kind::TextNote, 1, "one"));
        let id = signed.event().id;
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
        let records: Vec<_> = (0_u64..50)
            .map(|index| {
                record(event(
                    &Keys::generate(),
                    Kind::TextNote,
                    index.saturating_add(1),
                    "queued",
                ))
            })
            .collect();
        let mut queue = ReaderQueue::default();
        let mut current = OrdMap::new();
        let mut seed = 0x9e37_79b9_u64;
        for step in 0..1_000 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let matched = records[(seed as usize) % records.len()].clone();
            let id = matched.event().id;
            if step % 3 == 0 {
                current.remove(&id);
                queue.push(Item::Removed(id), true);
            } else {
                current.insert(id, matched.clone());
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
        let records: Vec<_> = (0_u64..100)
            .map(|index| {
                record(event(
                    &Keys::generate(),
                    Kind::TextNote,
                    index.saturating_add(1),
                    "queued",
                ))
            })
            .collect();
        let mut readers: Vec<_> = (0..1_000).map(|_| ReaderQueue::default()).collect();
        for step in 0..5_000 {
            let matched = records[step % records.len()].clone();
            for reader in &mut readers {
                reader.push(Item::Event(matched.clone()), true);
            }
        }
        assert!(
            readers
                .iter()
                .all(|reader| reader.len == 100 && reader.unread.len() == 100)
        );
    }

    #[test]
    fn production_level_uses_nostr_tie_order_for_replacements_and_limits() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let keys = Keys::generate();
        let first = event(&keys, Kind::Metadata, 7, "a");
        let second = event(&keys, Kind::Metadata, 7, "b");
        let (winner, loser) = if first.id < second.id {
            (first, second)
        } else {
            (second, first)
        };
        accept(&owner.events, loser);
        publications.replace(
            [(winner.id, record(winner.clone()))].into_iter().collect(),
            false,
        );
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        assert_eq!(
            subscriptions
                .query(
                    &[Filter::new().kind(Kind::Metadata)],
                    SubscribeOptions::default(),
                )
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [winner.id]
        );

        let first = event(&Keys::generate(), Kind::TextNote, 8, "a");
        let second = event(&Keys::generate(), Kind::TextNote, 8, "b");
        let (winner, loser) = if EventRank::of(&first) < EventRank::of(&second) {
            (first, second)
        } else {
            (second, first)
        };
        accept(&owner.events, loser);
        publications.replace(
            [(winner.id, record(winner.clone()))].into_iter().collect(),
            true,
        );
        assert_eq!(
            subscriptions
                .query(
                    &[Filter::new().kind(Kind::TextNote).limit(1)],
                    SubscribeOptions::default(),
                )
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [winner.id]
        );
    }

    #[tokio::test]
    async fn query_count_watch_and_subscribe_observe_the_same_level() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "accepted");
        accept(&owner.events, note.clone());
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let queued = event(&Keys::generate(), Kind::TextNote, 2, "queued");
        let _queued = publications
            .publish(invalid_signature(&queued), PublishOptions::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications);
        let filters = [Filter::new().kind(Kind::TextNote)];

        let query = subscriptions
            .query(&filters, SubscribeOptions::default())
            .unwrap();
        assert_eq!(
            query
                .iter()
                .map(|record| record.event().id)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([note.id, queued.id])
        );
        assert_eq!(
            subscriptions
                .count(&filters, SubscribeOptions::default())
                .unwrap(),
            2
        );
        let watch = subscriptions.watch(filters.to_vec()).unwrap();
        let subscribe = subscriptions.subscribe(filters.to_vec()).unwrap();
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([note.id, queued.id])
        );
        assert_eq!(
            subscribe
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([note.id, queued.id])
        );
        assert!(watch.live().snapshot().eose);
        assert!(subscribe.live().snapshot().eose);
    }

    #[tokio::test]
    async fn relay_list_replacement_and_older_late_events_agree_across_all_operations() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_old = event(&alice, Kind::RelayList, 1, "accepted old");
        let alice_new = event(&alice, Kind::RelayList, 3, "queued new");
        let bob_old = event(&bob, Kind::RelayList, 1, "queued old");
        let bob_new = event(&bob, Kind::RelayList, 3, "accepted new");
        accept(&owner.events, alice_old.clone());
        let bob_old_handle = publications
            .publish(invalid_signature(&bob_old), PublishOptions::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let filters = [Filter::new().kind(Kind::RelayList)];
        let watch = subscriptions.watch(filters.to_vec()).unwrap();
        let mut subscribe = subscriptions.subscribe(filters.to_vec()).unwrap();
        let mut initial = BTreeSet::new();
        for _ in 0..2 {
            let Some(Item::Event(record)) = subscribe.next().await else {
                panic!("opening relay-list entries must be events");
            };
            initial.insert(record.event().id);
        }
        assert_eq!(initial, BTreeSet::from([alice_old.id, bob_old.id]));

        let alice_new_handle = publications
            .publish(invalid_signature(&alice_new), PublishOptions::default())
            .unwrap();
        let Some(Item::Event(alice_current)) = subscribe.next().await else {
            panic!("new queued relay list must enter the stream");
        };
        assert_eq!(alice_current.event().id, alice_new.id);
        assert_eq!(alice_current.event().content, alice_new.content);
        assert_eq!(alice_current.sources(), &BTreeSet::from([Source::Local]));
        assert_eq!(subscribe.next().await, Some(Item::Removed(alice_old.id)));

        accept(&owner.events, bob_new.clone());
        assert_eq!(
            subscribe.next().await,
            Some(Item::Event(record(bob_new.clone())))
        );
        assert_eq!(subscribe.next().await, Some(Item::Removed(bob_old.id)));
        let expected = BTreeSet::from([alice_new.id, bob_new.id]);

        let assert_level = |expected: &BTreeSet<EventId>| {
            assert_eq!(
                subscriptions
                    .query(&filters, SubscribeOptions::default())
                    .unwrap()
                    .iter()
                    .map(|record| record.event().id)
                    .collect::<BTreeSet<_>>(),
                *expected
            );
            assert_eq!(
                subscriptions
                    .count(&filters, SubscribeOptions::default())
                    .unwrap(),
                2
            );
            assert_eq!(
                watch
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<BTreeSet<_>>(),
                *expected
            );
            assert_eq!(
                subscribe
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<BTreeSet<_>>(),
                *expected
            );
        };
        assert_level(&expected);

        accept(
            &owner.events,
            event(&alice, Kind::RelayList, 2, "accepted late older"),
        );
        let bob_late = event(&bob, Kind::RelayList, 2, "queued late older");
        let bob_late_handle = publications
            .publish(invalid_signature(&bob_late), PublishOptions::default())
            .unwrap();
        assert_level(&expected);
        assert!(
            tokio::time::timeout(Duration::from_millis(20), subscribe.next())
                .await
                .is_err(),
            "older late events must not displace either current winner"
        );
        assert_eq!([bob_old_handle, alice_new_handle, bob_late_handle].len(), 3);
    }

    #[tokio::test]
    async fn live_filter_levels_match_query_count_watch_and_subscribe() {
        let owner = test_events();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_note = event(&alice, Kind::TextNote, 1, "alice");
        let bob_note = event(&bob, Kind::TextNote, 2, "bob");
        accept(&owner.events, alice_note.clone());
        accept(&owner.events, bob_note.clone());
        let subscriptions = subscriptions(owner.events.clone());
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let request = LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live());
        let watch = subscriptions.watch(request.clone()).unwrap();
        let subscribe = subscriptions.subscribe(request).unwrap();

        let assert_level = |author: PublicKey, expected: EventId| {
            let fixed = [Filter::new().kind(Kind::TextNote).author(author)];
            assert_eq!(
                subscriptions
                    .query(&fixed, SubscribeOptions::default())
                    .unwrap()
                    .iter()
                    .map(|record| record.event().id)
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(
                subscriptions
                    .count(&fixed, SubscribeOptions::default())
                    .unwrap(),
                1
            );
            assert_eq!(
                watch
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(
                subscribe
                    .live()
                    .snapshot()
                    .events
                    .keys()
                    .copied()
                    .collect::<Vec<_>>(),
                [expected]
            );
        };
        assert_level(alice.public_key(), alice_note.id);

        authors.set(BTreeSet::from([bob.public_key()])).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if watch.live().snapshot().events.contains_key(&bob_note.id)
                    && subscribe
                        .live()
                        .snapshot()
                        .events
                        .contains_key(&bob_note.id)
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_level(bob.public_key(), bob_note.id);
    }

    #[test]
    fn cache_on_support_affects_a_publication_but_only_caller_matches_enter_output() {
        let owner = test_events();
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, "queued old");
        let newer = event(&keys, Kind::Metadata, 2, "accepted newer");
        accept(&owner.events, newer.clone());
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let _old = publications
            .publish(invalid_signature(&old), PublishOptions::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications);

        assert!(
            subscriptions
                .query(&[Filter::new().id(old.id)], SubscribeOptions::default())
                .unwrap()
                .is_empty(),
            "support-only winner must hide the queued loser without entering output"
        );
        let broad = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata)],
                SubscribeOptions::default(),
            )
            .unwrap();
        assert_eq!(broad.len(), 1);
        assert_eq!(broad[0].event().id, newer.id);
    }

    #[test]
    fn accepted_equal_id_body_controls_public_filtering_and_unites_sources() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let relay = RelayUrl::parse("wss://accepted-body.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "accepted body");
        let malformed = Event::new(
            accepted.id,
            accepted.pubkey,
            accepted.created_at,
            Kind::Metadata,
            accepted.tags.clone(),
            "queued body",
            Signature::from_byte_array([1; 64]),
        );
        publications.replace(
            [(accepted.id, record(malformed))].into_iter().collect(),
            false,
        );
        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications);

        assert!(
            subscriptions
                .query(
                    &[Filter::new().kind(Kind::Metadata)],
                    SubscribeOptions::default(),
                )
                .unwrap()
                .is_empty(),
            "the accepted body, not a malformed retained copy, controls filtering"
        );

        let actual = subscriptions
            .query(
                &[Filter::new().kind(Kind::TextNote)],
                SubscribeOptions::default(),
            )
            .unwrap();
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].event(), &accepted);
        assert_eq!(actual[0].event().content, "accepted body");
        assert_eq!(
            actual[0].sources(),
            &BTreeSet::from([Source::Local, Source::Relay(relay)])
        );
    }

    #[tokio::test]
    async fn one_stream_uses_event_record_for_accepted_and_queued_notes() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://stream-union.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "accepted");
        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let queued = event(&Keys::generate(), Kind::TextNote, 2, "queued");
        let _queued = publications
            .publish(invalid_signature(&queued), PublishOptions::default())
            .unwrap();
        let mut subscription = Subscriptions::new(owner.events.clone(), publications)
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();

        let mut ids = BTreeSet::new();
        for _ in 0..2 {
            let Some(Item::Event(record)) = subscription.next().await else {
                panic!("both paths must yield Item::Event(EventRecord)");
            };
            ids.insert(record.event().id);
        }
        assert_eq!(ids, BTreeSet::from([accepted.id, queued.id]));
    }

    #[test]
    fn query_and_count_do_not_require_a_tokio_runtime() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "synchronous");
        accept(&owner.events, note.clone());
        let subscriptions = subscriptions(owner.events.clone());
        let filters = [Filter::new().kind(Kind::TextNote)];

        assert_eq!(
            subscriptions
                .query(&filters, SubscribeOptions::default())
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [note.id]
        );
        assert_eq!(
            subscriptions
                .count(&filters, SubscribeOptions::default())
                .unwrap(),
            1
        );
    }

    #[test]
    fn opening_reads_publications_once_when_no_owner_edge_is_raised() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let local = event(&Keys::generate(), Kind::TextNote, 1, "delayed signal");
        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            false,
        );
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());

        let actual = subscriptions
            .query(&[Filter::new().id(local.id)], SubscribeOptions::default())
            .unwrap();
        assert_eq!(
            actual
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [local.id]
        );
        assert_eq!(publications.reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn opening_edges_reread_exact_coordinate_and_deletion_support() {
        enum Case {
            Exact,
            Coordinate,
            Deletion,
        }

        for case in [Case::Exact, Case::Coordinate, Case::Deletion] {
            let owner = test_events();
            let publications = TestPublicationEvents::new();
            let keys = Keys::generate();
            let relay = RelayUrl::parse("wss://opening-edge.example").unwrap();
            let (local, support) = match case {
                Case::Exact => {
                    let accepted = event(&keys, Kind::TextNote, 1, "accepted body");
                    let malformed = Event::new(
                        accepted.id,
                        accepted.pubkey,
                        accepted.created_at,
                        Kind::Metadata,
                        accepted.tags.clone(),
                        "retained body",
                        Signature::from_byte_array([1; 64]),
                    );
                    (malformed, accepted)
                }
                Case::Coordinate => (
                    event(&keys, Kind::Metadata, 1, "local old"),
                    event(&keys, Kind::Metadata, 2, "accepted newer"),
                ),
                Case::Deletion => {
                    let local = event(&keys, Kind::TextNote, 1, "local");
                    let support = EventBuilder::new(Kind::EventDeletion, "")
                        .tag(Tag::event(local.id))
                        .custom_created_at(Timestamp::from_secs(2))
                        .finalize(&keys)
                        .unwrap();
                    (local, support)
                }
            };
            let edge_publications = Arc::clone(&publications);
            let edge_events = owner.events.clone();
            let edge_local = local.clone();
            let edge_relay = relay.clone();
            publications.after_next_read(move || {
                edge_publications.replace(
                    [(edge_local.id, record(edge_local))].into_iter().collect(),
                    true,
                );
                assert!(matches!(
                    edge_events.accept([support], Source::Relay(edge_relay))[..],
                    [Ok(())]
                ));
            });
            let subscriptions =
                subscriptions_with_test_publications(owner.events.clone(), publications.clone());
            let actual = subscriptions
                .query(&[Filter::new().id(local.id)], SubscribeOptions::default())
                .unwrap();

            match case {
                Case::Exact => {
                    assert_eq!(actual.len(), 1);
                    assert_eq!(actual[0].event().id, local.id);
                    assert_eq!(actual[0].event().content, "accepted body");
                    assert_eq!(
                        actual[0].sources(),
                        &BTreeSet::from([Source::Local, Source::Relay(relay)])
                    );
                }
                Case::Coordinate | Case::Deletion => assert!(actual.is_empty()),
            }
            assert_eq!(publications.reads.load(Ordering::Relaxed), 2);
        }
    }

    #[tokio::test]
    async fn shared_query_refreshes_one_publication_edge_and_never_polls_the_owner() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let filter = Filter::new().kind(Kind::TextNote);
        let watch = subscriptions.watch(filter.clone()).unwrap();
        let opening_reads = publications.reads.load(Ordering::Relaxed);

        for _ in 0..20 {
            assert!(watch.live().snapshot().events.is_empty());
            assert!(
                subscriptions
                    .query(std::slice::from_ref(&filter), SubscribeOptions::default())
                    .unwrap()
                    .is_empty()
            );
        }
        assert_eq!(publications.reads.load(Ordering::Relaxed), opening_reads);

        let local = event(&Keys::generate(), Kind::TextNote, 2, "edge");
        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            true,
        );
        // No await occurs between the owner edge and this synchronous read, so
        // the retained watch task cannot be what makes the query current.
        let actual = subscriptions
            .query(std::slice::from_ref(&filter), SubscribeOptions::default())
            .unwrap();
        assert_eq!(
            actual
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [local.id]
        );
        assert_eq!(
            publications.reads.load(Ordering::Relaxed),
            opening_reads + 1
        );
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [local.id]
        );
        assert_eq!(
            publications.reads.load(Ordering::Relaxed),
            opening_reads + 1
        );
    }

    #[tokio::test]
    async fn publication_progress_only_edge_skips_refilter_and_full_level_scan() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let local = event(&Keys::generate(), Kind::TextNote, 1, "retained");
        let records = [(local.id, record(local.clone()))].into_iter().collect();
        publications.replace(records, false);
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let watch = subscriptions
            .watch(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let live = watch.live();
        assert_eq!(
            live.snapshot().events.keys().copied().collect::<Vec<_>>(),
            [local.id]
        );
        let before = watch.core().level_metrics();
        let reads = publications.reads.load(Ordering::Relaxed);

        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            true,
        );
        watch.core().sync();
        assert_eq!(
            live.snapshot().events.keys().copied().collect::<Vec<_>>(),
            [local.id]
        );
        let after = watch.core().level_metrics();

        assert_eq!(publications.reads.load(Ordering::Relaxed), reads + 1);
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.full_record_visits, before.full_record_visits);
        assert_eq!(after.support_refilters, before.support_refilters);
    }

    #[tokio::test]
    async fn an_older_publication_snapshot_cannot_overwrite_a_newer_revision() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications);
        let watch = subscriptions.watch(Filter::new()).unwrap();
        let current = event(&Keys::generate(), Kind::TextNote, 2, "newer");
        let stale = event(&Keys::generate(), Kind::TextNote, 1, "older");

        watch.core().apply_publications(PublicationLevel {
            revision: 2,
            records: [(current.id, record(current.clone()))]
                .into_iter()
                .collect(),
        });
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [current.id]
        );

        watch.core().apply_publications(PublicationLevel {
            revision: 1,
            records: [(stale.id, record(stale))].into_iter().collect(),
        });
        assert_eq!(
            watch
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [current.id]
        );
    }

    #[tokio::test]
    async fn a_query_only_core_is_never_reused_as_a_retained_watch() {
        let owner = test_events();
        let publications = TestPublicationEvents::new();
        let subscriptions =
            subscriptions_with_test_publications(owner.events.clone(), publications.clone());
        let filter = Filter::new().kind(Kind::TextNote);

        assert!(
            subscriptions
                .query(std::slice::from_ref(&filter), SubscribeOptions::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(subscriptions.holder_count(), 0);

        let watch = subscriptions.watch(filter).unwrap();
        assert_eq!(subscriptions.holder_count(), 1);
        let local = event(&Keys::generate(), Kind::TextNote, 1, "live");
        publications.replace(
            [(local.id, record(local.clone()))].into_iter().collect(),
            true,
        );
        let live = watch.live();
        let mut changes = live.changes();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !live.snapshot().events.contains_key(&local.id) {
                changes.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn ephemeral_delivery_obeys_exclusive_sources() {
        let owner = test_events();
        let allowed = RelayUrl::parse("wss://allowed.example").unwrap();
        let rejected = RelayUrl::parse("wss://rejected.example").unwrap();
        let subscriptions = subscriptions(owner.events.clone());
        let mut subscription = subscriptions
            .watch_with(
                Filter::new().kind(Kind::Custom(20_001)),
                SubscribeOptions {
                    include_history: false,
                    sources: Some(BTreeSet::from([Source::Relay(allowed.clone())])),
                    ..SubscribeOptions::default()
                },
            )
            .unwrap();

        let rejected_event = event(&Keys::generate(), Kind::Custom(20_001), 1, "rejected");
        owner
            .events
            .accept([rejected_event], Source::Relay(rejected))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(50), subscription.next())
                .await
                .is_err()
        );

        let allowed_event = event(&Keys::generate(), Kind::Custom(20_001), 2, "allowed");
        owner
            .events
            .accept([allowed_event.clone()], Source::Relay(allowed))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), subscription.next())
                .await
                .unwrap(),
            Some(Item::Event(EventRecord::new(
                Arc::new(allowed_event),
                [Source::Relay(
                    RelayUrl::parse("wss://allowed.example").unwrap()
                )]
            )))
        );
    }

    #[tokio::test]
    async fn cache_free_source_admission_is_uniform_across_operations() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let relay = RelayUrl::parse("wss://exclusive.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "both");
        let malformed = Event::new(
            accepted.id,
            accepted.pubkey,
            accepted.created_at,
            accepted.kind,
            accepted.tags.clone(),
            accepted.content.clone(),
            Signature::from_byte_array([1; 64]),
        );
        let _publication = publications
            .publish(malformed, PublishOptions::default())
            .unwrap();
        let filters = [Filter::new().kind(Kind::TextNote)];
        let options = SubscribeOptions {
            include_history: false,
            sources: Some(BTreeSet::from([Source::Relay(relay.clone())])),
            ..SubscribeOptions::default()
        };
        let watch = subscriptions
            .watch_with(filters.to_vec(), options.clone())
            .unwrap();
        let subscribe = subscriptions
            .subscribe_with(filters.to_vec(), options.clone())
            .unwrap();

        assert!(
            subscriptions
                .query(&filters, options.clone())
                .unwrap()
                .is_empty()
        );
        assert_eq!(subscriptions.count(&filters, options.clone()).unwrap(), 0);
        assert!(watch.live().snapshot().events.is_empty());
        assert!(subscribe.live().snapshot().events.is_empty());
        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();

        let query = subscriptions.query(&filters, options.clone()).unwrap();
        assert_eq!(query.len(), 1);
        assert_eq!(
            query[0].sources(),
            &BTreeSet::from([Source::Local, Source::Relay(relay)])
        );
        assert_eq!(subscriptions.count(&filters, options.clone()).unwrap(), 1);
        assert_eq!(watch.live().snapshot().events.len(), 1);
        assert_eq!(subscribe.live().snapshot().events.len(), 1);
    }

    #[tokio::test]
    async fn active_watch_delivers_equal_id_source_enrichment() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let relay = RelayUrl::parse("wss://enrichment.example").unwrap();
        let accepted = event(&Keys::generate(), Kind::TextNote, 1, "enriched");
        let _publication = publications
            .publish(invalid_signature(&accepted), PublishOptions::default())
            .unwrap();
        let mut watch = subscriptions.watch(Filter::new().id(accepted.id)).unwrap();
        assert!(
            matches!(watch.next().await, Some(Item::Event(record)) if record.sources() == &BTreeSet::from([Source::Local]))
        );

        owner
            .events
            .accept([accepted.clone()], Source::Relay(relay.clone()))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();

        let enriched = tokio::time::timeout(Duration::from_secs(1), watch.next())
            .await
            .unwrap();
        assert!(
            matches!(enriched, Some(Item::Event(record)) if record.event().id == accepted.id
                && record.sources() == &BTreeSet::from([Source::Local, Source::Relay(relay)]))
        );
    }

    #[tokio::test]
    async fn retained_expiration_uses_one_deadline_and_emits_one_removal() {
        let owner = test_events();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let (subscriptions, publications) =
            subscriptions_with_clock(owner.events.clone(), clock.clone());
        let expiring = EventBuilder::new(Kind::TextNote, "expires")
            .tags([Tag::expiration(Timestamp::from_secs(101))])
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap();
        let _publication = publications
            .publish(expiring.clone(), PublishOptions::default())
            .unwrap();
        let filter = Filter::new().id(expiring.id);
        let mut watch = subscriptions.watch(filter.clone()).unwrap();
        let mut subscribe = subscriptions.subscribe(filter.clone()).unwrap();
        assert!(
            matches!(watch.next().await, Some(Item::Event(record)) if record.event().id == expiring.id)
        );
        assert!(
            matches!(subscribe.next().await, Some(Item::Event(record)) if record.event().id == expiring.id)
        );

        clock.set(Timestamp::from_secs(101));
        tokio::task::yield_now().await;
        assert_eq!(watch.live().snapshot().events.len(), 1);
        clock.set(Timestamp::from_secs(102));
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), watch.next())
                .await
                .unwrap(),
            Some(Item::Removed(expiring.id))
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), subscribe.next())
                .await
                .unwrap(),
            Some(Item::Removed(expiring.id))
        );
        assert!(
            subscriptions
                .query(std::slice::from_ref(&filter), SubscribeOptions::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            subscriptions
                .count(std::slice::from_ref(&filter), SubscribeOptions::default())
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn cache_free_support_hides_deleted_and_replaced_publications() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let alice = Keys::generate();

        let note = event(&alice, Kind::TextNote, 1, "deleted");
        accept(&owner.events, note.clone());
        let unrelated = event(&Keys::generate(), Kind::TextNote, 1, "caller history");
        accept(&owner.events, unrelated);
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(note.id))
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&alice)
            .unwrap();
        accept(&owner.events, deletion);
        let _note_publication = publications
            .publish(invalid_signature(&note), PublishOptions::default())
            .unwrap();

        let old = event(&alice, Kind::Metadata, 3, "old");
        let winner = event(&alice, Kind::Metadata, 4, "winner");
        accept(&owner.events, winner);
        let _old_publication = publications
            .publish(invalid_signature(&old), PublishOptions::default())
            .unwrap();

        let options = SubscribeOptions {
            include_history: false,
            ..SubscribeOptions::default()
        };
        assert!(
            subscriptions
                .query(
                    &[
                        Filter::new().kind(Kind::TextNote),
                        Filter::new().kind(Kind::Metadata),
                    ],
                    options,
                )
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn cache_free_query_still_reads_a_retained_publication() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let local = event(&Keys::generate(), Kind::TextNote, 1, "retained local");
        let _local = publications
            .publish(invalid_signature(&local), PublishOptions::default())
            .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications);

        let actual = subscriptions
            .query(
                &[Filter::new().id(local.id)],
                SubscribeOptions {
                    include_history: false,
                    ..SubscribeOptions::default()
                },
            )
            .unwrap();
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].event().id, local.id);
    }

    #[tokio::test]
    async fn cache_free_filter_expansion_skips_caller_history_while_publication_support_grows() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let historical_note = event(&bob, Kind::TextNote, 1, "must not backfill");
        let old_profile = event(&bob, Kind::Metadata, 2, "queued loser");
        let winning_profile = event(&bob, Kind::Metadata, 3, "support winner");
        accept(&owner.events, historical_note);
        accept(&owner.events, winning_profile);
        let authors = Value::new(BTreeSet::from([alice.public_key()]));
        let request = Request::new([
            LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()),
            LiveFilter::from(Filter::new().kind(Kind::Metadata).author(bob.public_key())),
        ]);
        let watch = Subscriptions::new(owner.events.clone(), publications.clone())
            .watch_with(
                request,
                SubscribeOptions {
                    include_history: false,
                    ..SubscribeOptions::default()
                },
            )
            .unwrap();
        assert!(watch.live().snapshot().events.is_empty());

        let _old_profile = publications
            .publish(invalid_signature(&old_profile), PublishOptions::default())
            .unwrap();
        assert!(
            watch.live().snapshot().events.is_empty(),
            "accepted support must hide the queued coordinate loser"
        );
        authors.set(BTreeSet::from([bob.public_key()])).unwrap();
        assert!(
            watch.live().snapshot().events.is_empty(),
            "expanding a cache-free caller filter must not backfill accepted history"
        );
        assert!(watch.live().snapshot().error.is_none());

        let future_note = event(&bob, Kind::TextNote, 4, "future live note");
        accept(&owner.events, future_note.clone());
        let snapshot = watch.live().snapshot();
        assert!(snapshot.error.is_none());
        assert_eq!(
            snapshot.events.keys().copied().collect::<Vec<_>>(),
            [future_note.id],
            "the expanded cache-free filter must admit future matches without backfilling history"
        );
    }

    #[tokio::test]
    async fn queued_deletion_and_replacement_reduce_before_limits() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let alice = Keys::generate();
        let older = event(&alice, Kind::TextNote, 1, "older");
        let newer = event(&alice, Kind::TextNote, 2, "newer");
        accept(&owner.events, older.clone());
        accept(&owner.events, newer.clone());
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(newer.id))
            .custom_created_at(Timestamp::from_secs(3))
            .finalize(&alice)
            .unwrap();
        let _deletion = publications
            .publish(invalid_signature(&deletion), PublishOptions::default())
            .unwrap();

        let notes = subscriptions
            .query(
                &[Filter::new().kind(Kind::TextNote).limit(1)],
                SubscribeOptions::default(),
            )
            .unwrap();
        assert_eq!(
            notes
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [older.id]
        );

        let old_profile = event(&alice, Kind::Metadata, 4, "old profile");
        let local_profile = event(&alice, Kind::Metadata, 5, "local profile");
        accept(&owner.events, old_profile);
        let _replacement = publications
            .publish(invalid_signature(&local_profile), PublishOptions::default())
            .unwrap();
        let profiles = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata).limit(1)],
                SubscribeOptions::default(),
            )
            .unwrap();
        assert_eq!(
            profiles
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [local_profile.id]
        );
    }

    #[tokio::test]
    async fn retained_ephemeral_publication_is_current() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let ephemeral = event(&Keys::generate(), Kind::Custom(20_001), 1, "retained");
        assert!(ephemeral.kind.is_ephemeral());
        let _publication = publications
            .publish(ephemeral.clone(), PublishOptions::default())
            .unwrap();

        let records = subscriptions
            .query(
                &[Filter::new().id(ephemeral.id)],
                SubscribeOptions::default(),
            )
            .unwrap();
        assert_eq!(
            records
                .iter()
                .map(|record| record.event().id)
                .collect::<Vec<_>>(),
            [ephemeral.id]
        );
        assert_eq!(
            subscriptions
                .count(
                    &[Filter::new().id(ephemeral.id)],
                    SubscribeOptions::default(),
                )
                .unwrap(),
            1
        );
        assert!(
            subscriptions
                .watch(Filter::new().id(ephemeral.id))
                .unwrap()
                .live()
                .snapshot()
                .events
                .contains_key(&ephemeral.id)
        );
        assert!(
            subscriptions
                .subscribe(Filter::new().id(ephemeral.id))
                .unwrap()
                .live()
                .snapshot()
                .events
                .contains_key(&ephemeral.id)
        );
    }

    #[tokio::test]
    async fn duplicate_failed_and_stopped_publications_keep_one_current_winner() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let alice = Keys::generate();
        let old = event(&alice, Kind::Metadata, 1, "old");
        let local = event(&alice, Kind::Metadata, 2, "local");
        accept(&owner.events, old);
        let malformed = invalid_signature(&local);
        let first = publications
            .publish(malformed.clone(), PublishOptions::default())
            .unwrap();
        let second = publications
            .publish(malformed, PublishOptions::default())
            .unwrap();
        first.stop().unwrap();
        second.stop().unwrap();

        let records = subscriptions
            .query(
                &[Filter::new().kind(Kind::Metadata)],
                SubscribeOptions::default(),
            )
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].event().id, local.id);
    }

    #[tokio::test]
    async fn sharing_is_scoped_to_the_events_and_publications_owner_pair() {
        let owner = test_events();
        let first_publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let first_owner = Subscriptions::new(owner.events.clone(), first_publications);
        let first = first_owner.watch(Filter::new()).unwrap();
        let shared = first_owner.watch(Filter::new()).unwrap();
        assert!(Arc::ptr_eq(first.core(), shared.core()));

        let second_publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let second_owner = Subscriptions::new(owner.events.clone(), second_publications);
        let separate = second_owner.watch(Filter::new()).unwrap();
        assert!(!Arc::ptr_eq(first.core(), separate.core()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn forty_gap_free_openings_cover_exact_coordinate_and_deletion_support_races() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(owner.events.clone(), publications.clone());
        let cases: Vec<_> = (0_u64..80)
            .map(|index| {
                let keys = Keys::generate();
                let base = index * 10 + 1;
                let exact = event(&keys, Kind::TextNote, base, "exact collision");
                let coordinate_old = event(&keys, Kind::Metadata, base + 1, "old coordinate");
                let coordinate_new = event(&keys, Kind::Metadata, base + 2, "new coordinate");
                let deleted = event(&keys, Kind::TextNote, base + 3, "deleted publication");
                let deletion = EventBuilder::new(Kind::EventDeletion, "")
                    .tag(Tag::event(deleted.id))
                    .custom_created_at(Timestamp::from_secs(base + 4))
                    .finalize(&keys)
                    .unwrap();
                (exact, coordinate_old, coordinate_new, deleted, deletion)
            })
            .collect();
        let expected: BTreeSet<_> = cases
            .iter()
            .flat_map(|(exact, _, coordinate_new, _, _)| [exact.id, coordinate_new.id])
            .collect();
        let writer_events = owner.events.clone();
        let writer_publications = publications.clone();
        let writer = std::thread::spawn(move || {
            let mut retained = Vec::new();
            for (index, (exact, old, new, deleted, deletion)) in cases.into_iter().enumerate() {
                if index % 2 == 0 {
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&exact), PublishOptions::default())
                            .unwrap(),
                    );
                    accept(&writer_events, exact);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&old), PublishOptions::default())
                            .unwrap(),
                    );
                    accept(&writer_events, new);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&deleted), PublishOptions::default())
                            .unwrap(),
                    );
                    accept(&writer_events, deletion);
                } else {
                    accept(&writer_events, exact.clone());
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&exact), PublishOptions::default())
                            .unwrap(),
                    );
                    accept(&writer_events, new);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&old), PublishOptions::default())
                            .unwrap(),
                    );
                    accept(&writer_events, deletion);
                    retained.push(
                        writer_publications
                            .publish(invalid_signature(&deleted), PublishOptions::default())
                            .unwrap(),
                    );
                }
                std::thread::yield_now();
            }
            retained
        });

        let observations: Vec<_> = (0..40)
            .map(|_| {
                subscriptions
                    .watch_with(
                        vec![
                            Filter::new().kind(Kind::TextNote),
                            Filter::new().kind(Kind::Metadata),
                        ],
                        SubscribeOptions {
                            account: Some(Keys::generate().public_key()),
                            ..SubscribeOptions::default()
                        },
                    )
                    .unwrap()
            })
            .collect();
        let retained = writer.join().unwrap();

        for observation in observations {
            let live = observation.live();
            let mut changes = live.changes();
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let actual: BTreeSet<_> = live.snapshot().events.keys().copied().collect();
                    if actual == expected {
                        break;
                    }
                    changes.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
        }
        assert_eq!(retained.len(), 240);
    }

    #[tokio::test]
    async fn ten_thousand_results_recompute_one_id_and_clone_in_constant_time() {
        let owner = test_events();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            owner.events.clone(),
        )
        .unwrap();
        let keys = Keys::generate();
        for base in (0_u64..10_000).step_by(30) {
            for index in base..(base + 30).min(10_000) {
                accept(
                    &owner.events,
                    event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
                );
            }
        }
        let retained = event(&Keys::generate(), Kind::Metadata, 20_000, "retained");
        let _retained = publications
            .publish(invalid_signature(&retained), PublishOptions::default())
            .unwrap();
        let subscription = Subscriptions::new(owner.events.clone(), publications)
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert_eq!(subscription.live().snapshot().events.len(), 10_000);
        let before = subscription.core().level_metrics();

        accept(
            &owner.events,
            event(&Keys::generate(), Kind::TextNote, 20_000, "one change"),
        );
        assert_eq!(subscription.live().snapshot().events.len(), 10_001);
        let after = subscription.core().level_metrics();
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.full_record_visits, before.full_record_visits);
        assert_eq!(after.drained_added - before.drained_added, 1);
        assert_eq!(after.drained_removed, before.drained_removed);
        assert!(after.incremental_record_visits - before.incremental_record_visits <= 2);

        let first = subscription.live().snapshot();
        let second = subscription.live().snapshot();
        assert!(OrdMap::ptr_eq(&first.events, &second.events));
    }

    #[tokio::test]
    async fn repeated_results_share_the_persistent_event_map() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "cached");
        accept(&owner.events, note);
        let subscription = subscriptions(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let first = subscription.live().snapshot();
        let second = subscription.live().snapshot();
        assert!(OrdMap::ptr_eq(&first.events, &second.events));
    }

    #[tokio::test]
    async fn unchanged_reads_skip_request_materialization() {
        let owner = test_events();
        let subscription = subscriptions(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        assert_eq!(
            subscription.core().level_metrics().request_materializations,
            1
        );
        for _ in 0..100 {
            let _ = subscription.live().snapshot();
        }
        assert_eq!(
            subscription.core().level_metrics().request_materializations,
            1
        );
    }

    #[tokio::test]
    async fn a_reader_reuses_one_changes_cursor_for_one_thousand_items() {
        let owner = test_events();
        let keys = Keys::generate();
        for index in 0_u64..1_000 {
            accept(
                &owner.events,
                event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
            );
        }
        let mut subscription = subscriptions(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        for _ in 0..1_000 {
            assert!(matches!(subscription.next().await, Some(Item::Event(_))));
        }
        assert_eq!(subscription.core().level_metrics().derived_wakes, 1);
    }

    #[tokio::test]
    async fn flat_map_empties_its_unread_index() {
        let owner = test_events();
        let keys = Keys::generate();
        for index in 0_u64..1_000 {
            accept(
                &owner.events,
                event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
            );
        }
        let subscription = subscriptions(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let core = Arc::clone(subscription.core());
        let mapped = subscription.flat_map(|matched| [matched.event().id]);
        assert_eq!(mapped.snapshot().len(), 1_000);
        let state = core.lock();
        let reader = state.readers.values().next().expect("flat-map reader");
        assert_eq!(reader.queue.len, 0);
        assert!(reader.queue.unread.is_empty());
    }

    #[tokio::test]
    async fn ongoing_production_index_matches_oracle_for_add_remove_limit_source_replace_and_expiry()
     {
        let owner = test_events();
        let allowed = RelayUrl::parse("wss://allowed-index.example").unwrap();
        let rejected = RelayUrl::parse("wss://rejected-index.example").unwrap();
        let allowed_source = Source::Relay(allowed.clone());
        let sources = BTreeSet::from([allowed_source.clone()]);
        let keys = Keys::generate();
        for index in 1..=50 {
            let note = event(&Keys::generate(), Kind::TextNote, index, "seed");
            assert!(matches!(
                owner.events.accept([note], allowed_source.clone())[..],
                [Ok(())]
            ));
        }

        let expiration = Timestamp::now().as_secs().saturating_add(1_000);
        let clock = ManualClock::new(Timestamp::from_secs(expiration - 1));
        let (subscriptions, publications) =
            subscriptions_with_clock(owner.events.clone(), clock.clone());
        let target = event(&keys, Kind::TextNote, 1_000, "deleted after opening");
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(target.id))
            .custom_created_at(Timestamp::from_secs(1_001))
            .finalize(&keys)
            .unwrap();
        let old_profile = event(&keys, Kind::Metadata, 60, "retained old profile");
        let expiring = EventBuilder::new(Kind::TextNote, "expiring")
            .tag(Tag::expiration(Timestamp::from_secs(expiration)))
            .custom_created_at(Timestamp::from_secs(expiration - 10))
            .finalize(&Keys::generate())
            .unwrap();
        let mut retained = Vec::new();
        for local in [&deletion, &old_profile, &expiring] {
            retained.push(
                publications
                    .publish(invalid_signature(local), PublishOptions::default())
                    .unwrap(),
            );
        }
        for accepted in [&old_profile, &expiring] {
            assert!(matches!(
                owner
                    .events
                    .accept([accepted.clone()], allowed_source.clone())[..],
                [Ok(())]
            ));
        }

        let filters = [
            Filter::new().kind(Kind::TextNote).limit(2),
            Filter::new().kind(Kind::Metadata),
        ];
        let options = SubscribeOptions {
            sources: Some(sources.clone()),
            ..SubscribeOptions::default()
        };
        let subscription = subscriptions
            .subscribe_with(filters.to_vec(), options)
            .unwrap();
        let core = subscription.core();
        let assert_reference = || {
            core.sync();
            let state = core.lock();
            assert_eq!(
                state.shown,
                one_level_reference(
                    &state.caller_watch.current(),
                    &state.support_watch.current(),
                    &state.publications.records,
                    &state.applied.filters,
                    Some(&sources),
                    clock.now(),
                ),
                "production incremental state diverged from the independent oracle"
            );
        };
        assert_reference();
        let before = core.level_metrics();

        assert!(matches!(
            owner
                .events
                .accept([target.clone()], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();
        assert!(matches!(
            owner.events.accept([deletion], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();

        let new_profile = event(&keys, Kind::Metadata, 70, "accepted new profile");
        assert!(matches!(
            owner
                .events
                .accept([new_profile.clone()], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();
        let older_late = event(&keys, Kind::Metadata, 65, "accepted late old profile");
        assert!(matches!(
            owner.events.accept([older_late], allowed_source.clone())[..],
            [Ok(())]
        ));
        assert_reference();

        for timestamp in [1_002, 1_003] {
            let note = event(
                &Keys::generate(),
                Kind::TextNote,
                timestamp,
                "limit displacement",
            );
            assert!(matches!(
                owner.events.accept([note], allowed_source.clone())[..],
                [Ok(())]
            ));
            assert_reference();
        }
        let wrong_source = event(&Keys::generate(), Kind::TextNote, 2_000, "wrong source");
        assert!(matches!(
            owner.events.accept([wrong_source], Source::Relay(rejected))[..],
            [Ok(())]
        ));
        assert_reference();

        clock.set(Timestamp::from_secs(expiration + 1));
        assert_reference();
        let after = core.level_metrics();
        assert_eq!(after.full_builds, before.full_builds);
        assert_eq!(after.full_record_visits, before.full_record_visits);
        assert!(after.drained_added > before.drained_added);
        assert!(after.drained_removed >= before.drained_removed + 2);
        assert!(after.expired_records > before.expired_records);
        assert!(
            after.incremental_record_visits - before.incremental_record_visits < 40,
            "incremental work must stay bounded by affected groups, not the 50-record corpus"
        );
        assert_eq!(retained.len(), 3);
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
        for index in 0_u64..10_000 {
            accept(
                &owner.events,
                event(&keys, Kind::TextNote, index.saturating_add(1), "seed"),
            );
        }
        let subscription = subscriptions(owner.events.clone())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let core = subscription.core();
        assert_eq!(core.results().events.len(), 10_000);

        let (caller, support, publications, filters) = {
            let state = core.lock();
            (
                state.caller_watch.current(),
                state.support_watch.current(),
                state.publications.records.clone(),
                state.applied.filters.clone(),
            )
        };
        let before: Vec<_> = (0..100)
            .map(|_| {
                let started = std::time::Instant::now();
                assert_eq!(
                    one_level_reference(
                        &caller,
                        &support,
                        &publications,
                        &filters,
                        None,
                        SystemClock.now(),
                    )
                    .len(),
                    10_000
                );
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
            "subscription one_level_reference p50={before_p50:?}, incremental update p99={update_p99:?}, results read p99={read_p99:?}"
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
        let subscriptions = subscriptions(events.clone());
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
        let owner = test_events();
        let subscriptions = subscriptions(owner.events.clone());
        let fixed = Filter::new().kind(Kind::TextNote);
        let first = subscriptions.subscribe(fixed.clone()).unwrap();
        let second = subscriptions.subscribe(fixed).unwrap();
        assert!(Arc::ptr_eq(first.core(), second.core()));
        assert_eq!(
            subscriptions
                .test_metrics
                .watches_opened
                .load(Ordering::Relaxed),
            1
        );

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
        assert_eq!(
            subscriptions
                .test_metrics
                .watches_opened
                .load(Ordering::Relaxed),
            3
        );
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
        let subscriptions = subscriptions(owner.events.clone());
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
        let base = subscriptions(owner.events.clone());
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
    }

    #[tokio::test]
    async fn sharing_seeds_each_reader_without_changing_an_existing_reader() {
        let owner = test_events();
        let note = event(&Keys::generate(), Kind::TextNote, 1, "cached");
        accept(&owner.events, note.clone());
        let subscriptions = subscriptions(owner.events.clone());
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
        assert_eq!(second.next().await, Some(Item::Event(record(note))));
        assert_eq!(first.core().lock().readers[&first_reader].queue.len, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn k_identical_subscriptions_apply_one_change_once() {
        for count in [1_usize, 100, 10_000] {
            let owner = test_events();
            let subscriptions = subscriptions(owner.events.clone());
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
            let before = core.level_metrics();
            let note = event(&Keys::generate(), Kind::TextNote, 1, "shared");
            let id = note.id;
            accept(&owner.events, note);
            while let Some(result) = readers.join_next().await {
                assert_eq!(
                    result.unwrap(),
                    Some(Item::Event(core.results().events[&id].clone()))
                );
            }
            let after = core.level_metrics();
            assert_eq!(
                subscriptions
                    .test_metrics
                    .watches_opened
                    .load(Ordering::Relaxed),
                1,
                "k={count}"
            );
            assert_eq!(
                after.syncs_with_changes - before.syncs_with_changes,
                1,
                "k={count}"
            );
            assert_eq!(
                after.reader_pushes - before.reader_pushes,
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
        assert_eq!(left.key(&options), right.key(&options));
        assert!(left.same_live_inputs(&right));

        let referenced = right
            .clone()
            .event_references([Nip19Event::new(EventId::from_byte_array([0; 32]))]);
        assert_ne!(right.key(&options), referenced.key(&options));
    }

    fn relay_backed(events: &Events) -> (Subscriptions, fava_relay::channel_transport::Control) {
        let (transport, control) = ChannelTransport::new();
        let relay_events = events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        (
            subscriptions(events.clone()).with_relays(None, pool),
            control,
        )
    }

    fn explicit(relay: &RelayUrl) -> SubscribeOptions {
        SubscribeOptions {
            on_relays: BTreeSet::from([relay.clone()]),
            routing: false,
            ..SubscribeOptions::default()
        }
    }

    async fn wait_until(mut check: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while !check() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("condition never held");
    }

    #[tokio::test]
    async fn results_never_read_the_reported_view() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://stale.example").unwrap();
        let (subscriptions, _control) = relay_backed(&owner.events);
        let subscription = subscriptions
            .subscribe_with(
                Request::new([Filter::new().kind(Kind::TextNote)]),
                explicit(&relay),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| core.results().relays.contains_key(&relay)).await;
        let before = core.results();
        {
            let mut state = core.lock();
            state.reported.clear();
            state.reported.insert(
                RelayUrl::parse("wss://never-asked.example").unwrap(),
                RelayReply::default(),
            );
            state
                .reported_closed
                .insert((relay.clone(), "stale".into()));
        }
        assert_eq!(core.results().relays, before.relays);
        assert_eq!(core.results().eose, before.eose);
    }

    #[tokio::test]
    async fn dropping_the_last_holder_releases_every_req_at_once() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://release.example").unwrap();
        let (subscriptions, _control) = relay_backed(&owner.events);
        let subscription = subscriptions
            .subscribe_with(
                Request::new([Filter::new().kind(Kind::TextNote)]),
                explicit(&relay),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| !core.lock().held.reqs.is_empty()).await;
        drop(subscription);
        // No await: release must not depend on the network task running again.
        let state = core.lock();
        assert!(state.held.reqs.is_empty());
        assert!(state.held.route.is_none());
    }

    struct FixedRouter(RelayUrl);

    struct FixedWork(RelayUrl, RouteRequest);

    impl fava_routing::Router for FixedRouter {
        fn open(&self, request: &RouteRequest) -> Box<dyn fava_routing::RouterWork> {
            Box::new(FixedWork(self.0.clone(), request.clone()))
        }
    }

    impl fava_routing::RouterWork for FixedWork {
        fn routes(&self, _: &[fava_routing::Destination]) -> Vec<fava_routing::Destination> {
            let filters = self
                .1
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default();
            vec![fava_routing::Destination {
                relay: self.0.clone(),
                filters,
                covers: BTreeSet::new(),
            }]
        }
    }

    #[tokio::test]
    async fn dropping_the_last_holder_releases_the_route_registration_at_once() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://routed-release.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let relay_events = owner.events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        let routing = Routing::new();
        routing
            .install(fava_routing::Routers::new().with(FixedRouter(relay.clone())))
            .unwrap();
        let subscriptions = subscriptions(owner.events.clone()).with_relays(Some(routing), pool);
        let subscription = subscriptions
            .subscribe(
                Filter::new()
                    .kind(Kind::TextNote)
                    .author(Keys::generate().public_key()),
            )
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| !core.lock().held.reqs.is_empty()).await;
        let weak = core.lock().held.route.as_ref().expect("routed").downgrade();
        assert!(weak.upgrade().is_some());
        drop(subscription);
        // No await: the network task must not be what releases the route.
        assert!(
            weak.upgrade().is_none(),
            "the route registration outlived the last holder"
        );
        assert!(core.lock().held.reqs.is_empty());
    }

    #[tokio::test]
    async fn a_route_replaced_by_a_request_change_is_released_with_the_last_holder() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://routed-replace.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let relay_events = owner.events.clone();
        let pool =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        let routing = Routing::new();
        routing
            .install(fava_routing::Routers::new().with(FixedRouter(relay.clone())))
            .unwrap();
        let subscriptions = subscriptions(owner.events.clone()).with_relays(Some(routing), pool);
        let (alice, bob) = (Keys::generate().public_key(), Keys::generate().public_key());
        let authors = Value::new(BTreeSet::from([alice]));
        let subscription = subscriptions
            .subscribe(LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors.live()))
            .unwrap();
        let core = Arc::clone(subscription.core());
        wait_until(|| core.lock().held.route.is_some()).await;
        let old = core.lock().held.route.as_ref().unwrap().downgrade();
        authors.set(BTreeSet::from([bob])).unwrap();
        wait_until(|| {
            let state = core.lock();
            state.held.request_number == state.request_number && state.held.request_number > 1
        })
        .await;
        let new = core.lock().held.route.as_ref().unwrap().downgrade();
        drop(subscription);
        assert!(
            old.upgrade().is_none(),
            "the replaced route outlived the last holder"
        );
        assert!(new.upgrade().is_none());
    }

    #[tokio::test]
    async fn relayless_subscriptions_read_complete_and_start_no_relay_task() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://relayless.example").unwrap();
        let filter = Request::new([Filter::new().kind(Kind::TextNote)]);

        let plain = subscriptions(owner.events.clone());
        let none = plain.subscribe(filter.clone()).unwrap();
        let results = none.core().results();
        assert!(results.relays.is_empty() && results.eose);

        let (backed, _control) = relay_backed(&owner.events);
        let disabled = backed
            .subscribe_with(
                filter.clone(),
                SubscribeOptions {
                    relay_work: false,
                    ..explicit(&relay)
                },
            )
            .unwrap();
        let results = disabled.core().results();
        assert!(results.relays.is_empty() && results.eose);
        tokio::task::yield_now().await;
        assert_eq!(backed.test_metrics.reqs_opened.load(Ordering::Relaxed), 0);

        let enabled = backed
            .subscribe_with(filter.clone(), explicit(&relay))
            .unwrap();
        assert!(
            !enabled.core().results().eose,
            "reads false until the first pass"
        );
        wait_until(|| enabled.core().results().relays.contains_key(&relay)).await;

        let after_shutdown = backed.shutdown();
        after_shutdown.await;
        let late = backed
            .subscribe_with(
                filter,
                SubscribeOptions {
                    relay_work: false,
                    ..explicit(&relay)
                },
            )
            .unwrap();
        let results = late.core().results();
        assert!(results.relays.is_empty() && results.eose);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn simultaneous_identical_subscribes_converge_on_one_core() {
        let owner = test_events();
        let relay = RelayUrl::parse("wss://race.example").unwrap();
        let (transport, _control) = ChannelTransport::new();
        let events = owner.events.clone();
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let subscriptions = subscriptions(owner.events.clone()).with_relays(None, pool);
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
        assert!(
            subscriptions
                .test_metrics
                .watches_opened
                .load(Ordering::Relaxed)
                <= 2
        );
        tokio::time::timeout(Duration::from_secs(1), async {
            while subscriptions
                .test_metrics
                .reqs_opened
                .load(Ordering::Relaxed)
                != 1
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the winning Core did not open its REQ");
        assert_eq!(
            subscriptions
                .test_metrics
                .reqs_opened
                .load(Ordering::Relaxed),
            1
        );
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
        let subscriptions = subscriptions(owner.events.clone());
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
        let req = |phase, eosed| ReqState { phase, eosed };
        let pending = req(ReqPhase::Pending, false);
        let active = req(ReqPhase::Active, false);
        let eosed = req(ReqPhase::Active, true);
        let closed = req(ReqPhase::Closed("restricted".into()), false);
        // Every held REQ Pending -> Pending, not eosed.
        assert_eq!(
            relay_status(&[pending.clone()]),
            (RelayStatus::Pending, false)
        );
        // Every held REQ Active -> Active, not eosed.
        assert_eq!(
            relay_status(&[active.clone()]),
            (RelayStatus::Active, false)
        );
        // Every held REQ eosed -> Active and eosed.
        assert_eq!(relay_status(&[eosed.clone()]), (RelayStatus::Active, true));
        // A mix of non-Closed states -> Active, not eosed.
        assert_eq!(
            relay_status(&[eosed.clone(), pending]),
            (RelayStatus::Active, false)
        );
        assert_eq!(
            relay_status(&[eosed.clone(), active]),
            (RelayStatus::Active, false)
        );
        // Every held REQ Closed -> Closed with the last message, not eosed.
        assert_eq!(
            relay_status(&[closed.clone()]),
            (RelayStatus::Closed("restricted".into()), false)
        );
        // A Closed REQ beside an open one is ignored for the fold.
        assert_eq!(relay_status(&[eosed, closed]), (RelayStatus::Active, true));
    }

    #[test]
    fn whole_subscription_eose_is_derived_from_all_current_relay_statuses() {
        let reply = |status, eosed| RelayReply {
            status,
            eosed,
            ..RelayReply::default()
        };
        let eosed = reply(RelayStatus::Active, true);
        let closed = reply(RelayStatus::Closed("done".into()), false);
        let active = reply(RelayStatus::Active, false);
        assert!(whole_subscription_eose(false, [&eosed, &closed]));
        assert!(!whole_subscription_eose(false, [&eosed, &active]));
        assert!(!whole_subscription_eose(false, [&active]));
        assert!(!whole_subscription_eose(true, std::iter::empty()));
    }

    #[test]
    fn event_records_match_filters_through_their_event() {
        let alice = Keys::generate();
        let bob = Keys::generate().public_key();
        let signed = EventBuilder::new(Kind::TextNote, "Hello Nostr")
            .tags([Tag::public_key(bob), Tag::hashtag("fava")])
            .custom_created_at(Timestamp::from_secs(100))
            .finalize(&alice)
            .unwrap();
        let record = record(signed.clone());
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
        ];
        for filter in filters {
            assert_eq!(
                filter.match_event(record.event(), Default::default()),
                filter.match_event(&signed, Default::default()),
                "{filter:?}"
            );
        }
    }
}
