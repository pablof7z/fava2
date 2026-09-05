//! Retained raw-event subscriptions derived from Events complete levels.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::sync::{Arc, Mutex, RwLock, Weak};

use fava_accounts::{Accounts, AccountsRevision, AccountsSnapshot};
use fava_events::{
    ChangesSince, Clock, EventRecord, EventStore, Events, EventsSnapshot, RelayUrl, Revision,
    SystemClock,
};
use fava_publications::{PendingProjection, PublicationStore, Publications};
use nostr::prelude::{EventId, Filter, Kind, PublicKey};
use tokio::sync::watch;

/// Current relay identity supplied by the Relay owner.  Subscriptions only
/// reads this complete level and reacts to its wake; it never loads or owns a
/// relay document.
pub trait RelayAuthorSource: Send + Sync + 'static {
    fn author(&self, relay: &RelayUrl) -> Option<PublicKey>;
    fn subscribe_changes(&self) -> watch::Receiver<u64>;
}

struct NoRelayAuthors {
    signal: watch::Sender<u64>,
}

impl NoRelayAuthors {
    fn new() -> Self {
        let (signal, _) = watch::channel(0);
        Self { signal }
    }
}

impl RelayAuthorSource for NoRelayAuthors {
    fn author(&self, _: &RelayUrl) -> Option<PublicKey> {
        None
    }

    fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.signal.subscribe()
    }
}

/// Explicit local result semantics. Neither variant creates relay work here.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReadRelays {
    /// Routing is intentionally only a declarative source mode in this slice.
    /// It preserves local-result semantics while later relay work supplies its Route.
    Routed,
    From(BTreeSet<RelayUrl>),
    OnlyFrom(BTreeSet<RelayUrl>),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventSelection {
    filters: Vec<Filter>,
    read_relays: ReadRelays,
    relay_author: Option<RelayUrl>,
}

/// Future relay acquisition identity, intentionally distinct from local result identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AcquisitionKey {
    Routed {
        filters: Vec<Filter>,
    },
    Explicit {
        filters: Vec<Filter>,
        relays: BTreeSet<RelayUrl>,
    },
}

impl EventSelection {
    pub fn new(
        filters: impl IntoIterator<Item = Filter>,
        read_relays: ReadRelays,
    ) -> Result<Self, QueryError> {
        let mut filters: Vec<_> = filters.into_iter().collect();
        if filters.is_empty() {
            return Err(QueryError::EmptyFilters);
        }
        if filters.iter().any(|filter| filter.search.is_some()) {
            return Err(QueryError::UnsupportedSearch);
        }
        filters.sort();
        filters.dedup();
        Ok(Self {
            filters,
            read_relays,
            relay_author: None,
        })
    }

    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    pub fn read_relays(&self) -> &ReadRelays {
        &self.read_relays
    }

    pub fn acquisition_key(&self) -> AcquisitionKey {
        match &self.read_relays {
            ReadRelays::Routed => AcquisitionKey::Routed {
                filters: self.filters.clone(),
            },
            ReadRelays::From(relays) | ReadRelays::OnlyFrom(relays) => AcquisitionKey::Explicit {
                filters: self.filters.clone(),
                relays: relays.clone(),
            },
        }
    }

    /// Require an event author to equal this relay's current NIP-11 `self`
    /// key when producing a bound typed result. Raw event matches remain
    /// visible independently of this predicate.
    pub fn authored_by_relay(mut self, relay: RelayUrl) -> Self {
        self.relay_author = Some(relay);
        self
    }
}

/// Immutable normalized raw-event query plan.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Query {
    selections: Vec<EventSelection>,
}

impl Query {
    pub fn new(selections: impl IntoIterator<Item = EventSelection>) -> Result<Self, QueryError> {
        let mut selections: Vec<_> = selections.into_iter().collect();
        if selections.is_empty() {
            return Err(QueryError::EmptySelections);
        }
        selections.sort();
        selections.dedup();
        Ok(Self { selections })
    }

    pub fn from(
        filters: impl IntoIterator<Item = Filter>,
        relays: impl IntoIterator<Item = RelayUrl>,
    ) -> Result<Self, QueryError> {
        Self::new([EventSelection::new(
            filters,
            ReadRelays::From(relays.into_iter().collect()),
        )?])
    }

    pub fn only_from(
        filters: impl IntoIterator<Item = Filter>,
        relays: impl IntoIterator<Item = RelayUrl>,
    ) -> Result<Self, QueryError> {
        Self::new([EventSelection::new(
            filters,
            ReadRelays::OnlyFrom(relays.into_iter().collect()),
        )?])
    }

    pub fn routed(filters: impl IntoIterator<Item = Filter>) -> Result<Self, QueryError> {
        Self::new([EventSelection::new(filters, ReadRelays::Routed)?])
    }

    pub fn selections(&self) -> &[EventSelection] {
        &self.selections
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryError {
    EmptySelections,
    EmptyFilters,
    UnsupportedSearch,
    InvalidValueSchema,
    IncompatibleValueSchemas,
    InvalidBinding,
}

/// Monotonic within one normalized Subscription node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SubscriptionRevision(u64);

impl SubscriptionRevision {
    pub const fn get(self) -> u64 {
        self.0
    }

    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// One complete current raw-event Subscription level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionState {
    revision: SubscriptionRevision,
    events_revision: Revision,
    events: Arc<[EventRecord]>,
}

/// Semantic relay work derived from a retained explicit selection.
///
/// This is a complete level read for assembly, not a wire request. Relays may
/// batch compatible values, retain a socket, or replace a request without
/// changing this demand identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadDemand {
    pub id: u64,
    pub relay: RelayUrl,
    pub filter: Filter,
    pub contributors: BTreeSet<u64>,
    pub relay_author_qualified: bool,
}

impl SubscriptionState {
    pub fn revision(&self) -> SubscriptionRevision {
        self.revision
    }

    pub fn events_revision(&self) -> Revision {
        self.events_revision
    }

    pub fn events(&self) -> &[EventRecord] {
        &self.events
    }
}

struct Node<S: EventStore, C: Clock> {
    query: Query,
    read_demand: Vec<ReadDemand>,
    state: RwLock<SubscriptionState>,
    signal: watch::Sender<SubscriptionRevision>,
    _owner: Arc<Owner<S, C>>,
}

struct Owner<S: EventStore, C: Clock> {
    accounts: Accounts,
    events: Events<S, C>,
    relay_authors: Arc<dyn RelayAuthorSource>,
    registry: Mutex<Registry<S, C>>,
    demand_signal: watch::Sender<u64>,
}

struct Registry<S: EventStore, C: Clock> {
    cursor: Revision,
    nodes: BTreeMap<Query, Weak<Node<S, C>>>,
    closed_nodes: BTreeMap<ClosedQuery, Weak<ClosedNode<S, C>>>,
    reverse: BTreeMap<EventId, BTreeSet<Query>>,
    by_id: BTreeMap<EventId, BTreeSet<Query>>,
    by_author: BTreeMap<PublicKey, BTreeSet<Query>>,
    by_kind: BTreeMap<Kind, BTreeSet<Query>>,
    wildcard: BTreeSet<Query>,
    next_read_demand: u64,
}

impl<S: EventStore, C: Clock> Registry<S, C> {
    fn new(cursor: Revision) -> Self {
        Self {
            cursor,
            nodes: BTreeMap::new(),
            closed_nodes: BTreeMap::new(),
            reverse: BTreeMap::new(),
            by_id: BTreeMap::new(),
            by_author: BTreeMap::new(),
            by_kind: BTreeMap::new(),
            wildcard: BTreeSet::new(),
            next_read_demand: 1,
        }
    }

    fn register_matchers(&mut self, query: &Query) {
        for selection in query.selections() {
            for filter in selection.filters() {
                if let Some(ids) = &filter.ids {
                    for id in ids {
                        self.by_id.entry(*id).or_default().insert(query.clone());
                    }
                } else if let Some(authors) = &filter.authors {
                    for author in authors {
                        self.by_author
                            .entry(*author)
                            .or_default()
                            .insert(query.clone());
                    }
                } else if let Some(kinds) = &filter.kinds {
                    for kind in kinds {
                        self.by_kind.entry(*kind).or_default().insert(query.clone());
                    }
                } else {
                    self.wildcard.insert(query.clone());
                }
            }
        }
    }

    fn add_membership(&mut self, query: &Query, result: &[EventRecord]) {
        for record in result {
            self.reverse
                .entry(record.event().id)
                .or_default()
                .insert(query.clone());
        }
    }

    fn replace_membership(
        &mut self,
        query: &Query,
        old: &BTreeSet<EventId>,
        new: &BTreeSet<EventId>,
    ) {
        for id in old.difference(new) {
            if let Some(queries) = self.reverse.get_mut(id) {
                queries.remove(query);
                if queries.is_empty() {
                    self.reverse.remove(id);
                }
            }
        }
        for id in new.difference(old) {
            self.reverse.entry(*id).or_default().insert(query.clone());
        }
    }

    fn candidates(&self, snapshot: &EventsSnapshot, changes: ChangesSince) -> BTreeSet<Query> {
        let ChangesSince::Changes(changes) = changes else {
            return self.nodes.keys().cloned().collect();
        };
        let mut candidates = BTreeSet::new();
        for id in changes.iter().flat_map(|change| change.affected_ids.iter()) {
            if let Some(queries) = self.reverse.get(id) {
                candidates.extend(queries.iter().cloned());
            }
            if let Some(queries) = self.by_id.get(id) {
                candidates.extend(queries.iter().cloned());
            }
            if let Some(record) = snapshot.record(id) {
                if let Some(queries) = self.by_author.get(&record.event().pubkey) {
                    candidates.extend(queries.iter().cloned());
                }
                if let Some(queries) = self.by_kind.get(&record.event().kind) {
                    candidates.extend(queries.iter().cloned());
                }
                candidates.extend(self.wildcard.iter().cloned());
            }
        }
        candidates
    }

    fn cleanup(&mut self) {
        self.nodes.retain(|_, node| node.strong_count() > 0);
        self.closed_nodes.retain(|_, node| node.strong_count() > 0);
        let live: BTreeSet<Query> = self.nodes.keys().cloned().collect();
        self.reverse.retain(|_, queries| {
            queries.retain(|query| live.contains(query));
            !queries.is_empty()
        });
        self.by_id.retain(|_, queries| {
            queries.retain(|query| live.contains(query));
            !queries.is_empty()
        });
        self.by_author.retain(|_, queries| {
            queries.retain(|query| live.contains(query));
            !queries.is_empty()
        });
        self.by_kind.retain(|_, queries| {
            queries.retain(|query| live.contains(query));
            !queries.is_empty()
        });
        self.wildcard.retain(|query| live.contains(query));
    }
}

impl<S: EventStore, C: Clock> Owner<S, C> {
    fn consume_change(&self) {
        let mut registry = self.registry.lock().expect("subscriptions map poisoned");
        let snapshot = match self.events.current() {
            Ok(snapshot) => snapshot,
            Err(_) => return,
        };
        if snapshot.revision() == registry.cursor {
            return;
        }
        registry.cleanup();
        let changes = snapshot.changes_since(registry.cursor);
        let candidates = registry.candidates(&snapshot, changes);
        registry.cursor = snapshot.revision();

        for query in candidates {
            let Some(node) = registry.nodes.get(&query).and_then(Weak::upgrade) else {
                continue;
            };
            let result = evaluate(&snapshot, &query);
            let mut state = node.state.write().expect("subscription state poisoned");
            let old_ids: BTreeSet<_> = state
                .events
                .iter()
                .map(|record| record.event().id)
                .collect();
            let new_ids: BTreeSet<_> = result.iter().map(|record| record.event().id).collect();
            if state.events.as_ref() == result.as_slice() {
                continue;
            }
            let revision = state.revision.next();
            *state = SubscriptionState {
                revision,
                events_revision: snapshot.revision(),
                events: result.into(),
            };
            drop(state);
            registry.replace_membership(&query, &old_ids, &new_ids);
            node.signal.send_replace(revision);
        }
    }
}

/// Owner of normalized retained raw-event result nodes.
pub struct Subscriptions<S: EventStore, C: Clock = SystemClock> {
    owner: Arc<Owner<S, C>>,
}

impl<S: EventStore, C: Clock> Clone for Subscriptions<S, C> {
    fn clone(&self) -> Self {
        Self {
            owner: Arc::clone(&self.owner),
        }
    }
}

impl<S: EventStore, C: Clock> Subscriptions<S, C> {
    pub fn new(events: Events<S, C>) -> Self {
        Self::with_accounts(events, Accounts::new())
    }

    /// Assemble retained queries against the application's Accounts owner.
    /// `Fava` uses this constructor; `new` is retained for Events-only owners.
    pub fn with_accounts(events: Events<S, C>, accounts: Accounts) -> Self {
        Self::with_accounts_and_relay_authors(events, accounts, Arc::new(NoRelayAuthors::new()))
    }

    /// Assemble against an external Relay-owned NIP-11 identity level.
    pub fn with_accounts_and_relay_authors(
        events: Events<S, C>,
        accounts: Accounts,
        relay_authors: Arc<dyn RelayAuthorSource>,
    ) -> Self {
        let mut events_signal = events.subscribe_changes();
        let cursor = *events_signal.borrow_and_update();
        let (demand_signal, _) = watch::channel(0);
        let owner = Arc::new(Owner {
            accounts,
            events,
            relay_authors,
            registry: Mutex::new(Registry::new(cursor)),
            demand_signal,
        });
        let weak = Arc::downgrade(&owner);
        tokio::spawn(async move {
            loop {
                if events_signal.changed().await.is_err() {
                    return;
                }
                let Some(owner) = weak.upgrade() else {
                    return;
                };
                owner.consume_change();
            }
        });
        Self { owner }
    }

    /// Synchronous and finite: attach first, then read and commit the initial level.
    pub fn subscribe(&self, query: Query) -> Result<Subscription<S, C>, S::Error> {
        let mut registry = self
            .owner
            .registry
            .lock()
            .expect("subscriptions map poisoned");
        registry.cleanup();
        if let Some(node) = registry.nodes.get(&query).and_then(Weak::upgrade) {
            return Ok(Subscription::new(node));
        }

        let snapshot = self.owner.events.current()?;
        let result = evaluate(&snapshot, &query);
        let (signal, _) = watch::channel(SubscriptionRevision::default());
        let read_demand = registry.read_demand(&query);
        let node = Arc::new(Node {
            query: query.clone(),
            read_demand,
            state: RwLock::new(SubscriptionState {
                revision: SubscriptionRevision::default(),
                events_revision: snapshot.revision(),
                events: result.into(),
            }),
            signal,
            _owner: Arc::clone(&self.owner),
        });
        registry.register_matchers(&query);
        registry.add_membership(&query, &node.current_events());
        registry.nodes.insert(query, Arc::downgrade(&node));
        self.owner.signal_demand_change();
        Ok(Subscription::new(node))
    }

    /// Wake-only notification for a change to the complete semantic read
    /// demand level. Assembly must reread [`Self::read_demand`].
    pub fn subscribe_demand_changes(&self) -> watch::Receiver<u64> {
        self.owner.demand_signal.subscribe()
    }

    /// Current semantic read demand for all retained explicit subscriptions.
    pub fn read_demand(&self) -> Vec<ReadDemand> {
        self.owner.read_demand()
    }

    pub fn active_nodes(&self) -> usize {
        self.owner
            .registry
            .lock()
            .expect("subscriptions map poisoned")
            .nodes
            .values()
            .filter(|node| node.strong_count() > 0)
            .count()
    }

    pub fn active_closed_nodes(&self) -> usize {
        let mut registry = self
            .owner
            .registry
            .lock()
            .expect("subscriptions map poisoned");
        registry.cleanup();
        registry.closed_nodes.len()
    }
}

impl<S: EventStore, C: Clock> Node<S, C> {
    fn current_events(&self) -> Vec<EventRecord> {
        self.state
            .read()
            .expect("subscription state poisoned")
            .events
            .to_vec()
    }
}

impl<S: EventStore, C: Clock> Owner<S, C> {
    fn signal_demand_change(&self) {
        let next = (*self.demand_signal.borrow()).saturating_add(1);
        self.demand_signal
            .send_replace(next);
    }

    fn read_demand(&self) -> Vec<ReadDemand> {
        self.registry
            .lock()
            .expect("subscriptions map poisoned")
            .nodes
            .values()
            .filter(|node| node.strong_count() > 0)
            .filter_map(Weak::upgrade)
            .flat_map(|node| node.read_demand.clone())
            .collect()
    }
}

impl<S: EventStore, C: Clock> Registry<S, C> {
    fn read_demand(&mut self, query: &Query) -> Vec<ReadDemand> {
        let mut demand = Vec::new();
        for selection in query.selections() {
            let relays = match selection.read_relays() {
                ReadRelays::Routed => continue,
                ReadRelays::From(relays) | ReadRelays::OnlyFrom(relays) => relays,
            };
            for relay in relays {
                for filter in selection.filters() {
                    let id = self.next_read_demand;
                    self.next_read_demand += 1;
                    demand.push(ReadDemand {
                        id,
                        relay: relay.clone(),
                        filter: filter.clone(),
                        contributors: BTreeSet::from([id]),
                        relay_author_qualified: selection.relay_author.as_ref() == Some(relay),
                    });
                }
            }
        }
        demand
    }
}

/// A retained handle to one immutable query and latest complete level.
pub struct Subscription<S: EventStore, C: Clock = SystemClock> {
    node: Arc<Node<S, C>>,
    receiver: tokio::sync::Mutex<watch::Receiver<SubscriptionRevision>>,
}

impl<S: EventStore, C: Clock> Subscription<S, C> {
    fn new(node: Arc<Node<S, C>>) -> Self {
        let receiver = node.signal.subscribe();
        Self {
            node,
            receiver: tokio::sync::Mutex::new(receiver),
        }
    }

    pub fn query(&self) -> &Query {
        &self.node.query
    }

    pub fn current(&self) -> SubscriptionState {
        self.node
            .state
            .read()
            .expect("subscription state poisoned")
            .clone()
    }

    /// Wake-only edge. The caller must reread `current()` for state.
    pub async fn changed(&self) -> bool {
        self.receiver.lock().await.changed().await.is_ok()
    }
}

impl<S: EventStore, C: Clock> Drop for Subscription<S, C> {
    fn drop(&mut self) {
        if Arc::strong_count(&self.node) == 1 {
            self.node._owner.signal_demand_change();
        }
    }
}

/// A complete local-first query result.  `events` are Events-owned verified
/// records; `pending` contains only unverified publication projections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFirstSubscriptionState {
    events: Arc<[EventRecord]>,
    pending: Arc<[PendingProjection]>,
}

impl LocalFirstSubscriptionState {
    pub fn events(&self) -> &[EventRecord] {
        &self.events
    }
    pub fn pending(&self) -> &[PendingProjection] {
        &self.pending
    }
}

/// Composes retained Events results with Publications' durable pending facts.
/// It copies neither owner: every `current` read derives from their complete
/// levels, and its wake is only a reread hint.
#[derive(Clone)]
pub struct LocalFirstSubscriptions<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    raw: Subscriptions<S, C>,
    publications: Publications<P, S, C>,
}

impl<P: PublicationStore, S: EventStore, C: Clock> LocalFirstSubscriptions<P, S, C> {
    pub fn new(raw: Subscriptions<S, C>, publications: Publications<P, S, C>) -> Self {
        Self { raw, publications }
    }

    pub fn subscribe(&self, query: Query) -> Result<LocalFirstSubscription<P, S, C>, S::Error> {
        let raw = self.raw.subscribe(query)?;
        let publication_receiver = self.publications.subscribe_changes();
        Ok(LocalFirstSubscription {
            raw,
            publications: self.publications.clone(),
            publication_receiver: tokio::sync::Mutex::new(publication_receiver),
        })
    }
}

pub struct LocalFirstSubscription<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    raw: Subscription<S, C>,
    publications: Publications<P, S, C>,
    publication_receiver: tokio::sync::Mutex<watch::Receiver<u64>>,
}

impl<P: PublicationStore, S: EventStore, C: Clock> LocalFirstSubscription<P, S, C> {
    pub fn query(&self) -> &Query {
        self.raw.query()
    }

    pub fn current(&self) -> LocalFirstSubscriptionState {
        let raw = self.raw.current();
        let visible_ids: BTreeSet<_> = raw
            .events()
            .iter()
            .map(|record| record.event().id)
            .collect();
        let pending = self
            .publications
            .current()
            .publications()
            .filter_map(|publication| publication.pending_projection_data())
            .filter(|projection| {
                !projection
                    .event_id()
                    .is_some_and(|id| visible_ids.contains(&id))
            })
            .filter(|projection| pending_matches(self.raw.query(), projection))
            .collect::<Vec<_>>();
        LocalFirstSubscriptionState {
            events: raw.events().to_vec().into(),
            pending: pending.into(),
        }
    }

    /// Wake-only edge from either owner.  Callers must reread `current`.
    pub async fn changed(&self) -> bool {
        let mut publication_receiver = self.publication_receiver.lock().await;
        tokio::select! {
            changed = self.raw.changed() => changed,
            changed = publication_receiver.changed() => changed.is_ok(),
        }
    }
}

fn pending_matches(query: &Query, projection: &PendingProjection) -> bool {
    query.selections().iter().any(|selection| {
        !matches!(selection.read_relays(), ReadRelays::OnlyFrom(_))
            && selection
                .filters()
                .iter()
                .any(|filter| pending_matches_filter(filter, projection))
    })
}

fn pending_matches_filter(filter: &Filter, projection: &PendingProjection) -> bool {
    if filter
        .ids
        .as_ref()
        .is_some_and(|ids| !projection.event_id().is_some_and(|id| ids.contains(&id)))
    {
        return false;
    }
    if filter
        .authors
        .as_ref()
        .is_some_and(|authors| !authors.contains(&projection.author()))
    {
        return false;
    }
    if filter
        .kinds
        .as_ref()
        .is_some_and(|kinds| !kinds.contains(&projection.kind()))
    {
        return false;
    }
    if filter.since.is_some_and(|since| {
        projection
            .created_at()
            .is_none_or(|created_at| created_at < since)
    }) {
        return false;
    }
    if filter.until.is_some_and(|until| {
        projection
            .created_at()
            .is_none_or(|created_at| created_at > until)
    }) {
        return false;
    }
    filter.generic_tags.iter().all(|(name, values)| {
        projection.tags().iter().any(|tag| {
            tag.kind() == name.as_char().to_string()
                && (values.is_empty()
                    || tag
                        .as_slice()
                        .iter()
                        .skip(1)
                        .any(|value| values.contains(value)))
        })
    })
}

/// A scalar which can cross the closed query-plan boundary.
///
/// Protocol packages build richer values by preserving scalar fields together in
/// `QueryValue::Row`; they cannot inject arbitrary evaluation code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QueryValue {
    Text(String),
    PublicKey(PublicKey),
    Relay(RelayUrl),
    Row(BTreeMap<String, QueryValue>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScalarKind {
    Text,
    PublicKey,
    Relay,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum ValueSchema {
    Scalar(ScalarKind),
    Row(BTreeMap<String, ScalarKind>),
}

/// An inspectable scalar field in a complete reactive value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ValueField {
    name: String,
    kind: ScalarKind,
}

impl ValueField {
    pub fn new(name: impl Into<String>, kind: ScalarKind) -> Self {
        Self {
            name: name.into(),
            kind,
        }
    }

    /// The one field of a scalar `ValueSet`.
    pub fn scalar(kind: ScalarKind) -> Self {
        Self::new("$", kind)
    }
}

impl QueryValue {
    fn field(&self, field: &ValueField) -> Option<&QueryValue> {
        match self {
            Self::Row(row) => row.get(&field.name),
            value if field.name == "$" => Some(value),
            _ => None,
        }
    }
}

/// One lossless correlation between a materialized selection value and an
/// Events-owned record. A record may occur more than once with distinct values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundMatch {
    value: QueryValue,
    record: EventRecord,
}

impl BoundMatch {
    pub fn value(&self) -> &QueryValue {
        &self.value
    }

    pub fn record(&self) -> &EventRecord {
        &self.record
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum ValuePlan {
    CurrentAccount,
    Extract {
        family: Arc<SelectionFamily>,
        tag: String,
        fields: Vec<(ValueField, usize)>,
    },
    Union(Arc<ValuePlan>, Arc<ValuePlan>),
    Intersection(Arc<ValuePlan>, Arc<ValuePlan>),
    Difference(Arc<ValuePlan>, Arc<ValuePlan>),
}

/// A closed reactive value expression. It is inert until a final `ClosedQuery`
/// containing one of its selection families is opened.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ValueSet {
    plan: Arc<ValuePlan>,
    schema: ValueSchema,
}

impl ValueSet {
    pub fn current_account() -> Self {
        Self {
            plan: Arc::new(ValuePlan::CurrentAccount),
            schema: ValueSchema::Scalar(ScalarKind::PublicKey),
        }
    }

    /// Tolerantly extracts one typed scalar from each usable tag row.
    pub fn tag_scalar(
        family: SelectionFamily,
        tag: impl Into<String>,
        index: usize,
        kind: ScalarKind,
    ) -> Self {
        let field = ValueField::scalar(kind);
        Self {
            plan: Arc::new(ValuePlan::Extract {
                family: Arc::new(family),
                tag: tag.into(),
                fields: vec![(field, index)],
            }),
            schema: ValueSchema::Scalar(kind),
        }
    }

    /// Tolerantly extracts several typed fields from the *same* tag row.
    pub fn tag_row(
        family: SelectionFamily,
        tag: impl Into<String>,
        fields: impl IntoIterator<Item = (ValueField, usize)>,
    ) -> Result<Self, QueryError> {
        let fields: Vec<_> = fields.into_iter().collect();
        if fields.is_empty()
            || fields.iter().any(|(field, _)| field.name == "$")
            || fields
                .iter()
                .map(|(field, _)| &field.name)
                .collect::<BTreeSet<_>>()
                .len()
                != fields.len()
        {
            return Err(QueryError::InvalidValueSchema);
        }
        let schema = ValueSchema::Row(
            fields
                .iter()
                .map(|(field, _)| (field.name.clone(), field.kind))
                .collect(),
        );
        Ok(Self {
            plan: Arc::new(ValuePlan::Extract {
                family: Arc::new(family),
                tag: tag.into(),
                fields,
            }),
            schema,
        })
    }

    pub fn union(self, other: Self) -> Result<Self, QueryError> {
        self.combine(other, ValuePlan::Union)
    }

    pub fn intersection(self, other: Self) -> Result<Self, QueryError> {
        self.combine(other, ValuePlan::Intersection)
    }

    pub fn difference(self, other: Self) -> Result<Self, QueryError> {
        self.combine(other, ValuePlan::Difference)
    }

    fn combine(
        self,
        other: Self,
        combine: fn(Arc<ValuePlan>, Arc<ValuePlan>) -> ValuePlan,
    ) -> Result<Self, QueryError> {
        if self.schema != other.schema {
            return Err(QueryError::IncompatibleValueSchemas);
        }
        Ok(Self {
            plan: Arc::new(combine(self.plan, other.plan)),
            schema: self.schema,
        })
    }

    pub fn select(&self, template: EventSelectionTemplate) -> Result<SelectionFamily, QueryError> {
        template.validate_against(&self.schema)?;
        Ok(SelectionFamily {
            values: self.clone(),
            template,
        })
    }
}

/// The only source forms permitted in an event-selection template.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TemplateReadRelays {
    Routed,
    From(ValueField),
    OnlyFrom(ValueField),
}

/// A closed template which is instantiated once for every complete input value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventSelectionTemplate {
    filters: Vec<Filter>,
    author: Option<ValueField>,
    tag: Option<(char, ValueField)>,
    read_relays: TemplateReadRelays,
    relay_author: Option<ValueField>,
}

impl EventSelectionTemplate {
    pub fn new(filters: impl IntoIterator<Item = Filter>) -> Result<Self, QueryError> {
        let selection = EventSelection::new(filters, ReadRelays::Routed)?;
        Ok(Self {
            filters: selection.filters,
            author: None,
            tag: None,
            read_relays: TemplateReadRelays::Routed,
            relay_author: None,
        })
    }

    pub fn author(mut self, field: ValueField) -> Self {
        self.author = Some(field);
        self
    }

    pub fn tag_value(mut self, tag: char, field: ValueField) -> Self {
        self.tag = Some((tag, field));
        self
    }

    pub fn from(mut self, field: ValueField) -> Self {
        self.read_relays = TemplateReadRelays::From(field);
        self
    }

    pub fn only_from(mut self, field: ValueField) -> Self {
        self.read_relays = TemplateReadRelays::OnlyFrom(field);
        self
    }

    /// Structural relay-author qualification for the relay field in this
    /// complete value.  The Relay owner supplies the current NIP-11 key.
    pub fn authored_by_relay(mut self, field: ValueField) -> Self {
        self.relay_author = Some(field);
        self
    }

    fn validate_against(&self, schema: &ValueSchema) -> Result<(), QueryError> {
        for field in self
            .author
            .iter()
            .chain(self.tag.iter().map(|(_, field)| field))
            .chain(match &self.read_relays {
                TemplateReadRelays::Routed => None,
                TemplateReadRelays::From(field) | TemplateReadRelays::OnlyFrom(field) => {
                    Some(field)
                }
            })
            .chain(self.relay_author.iter())
        {
            let actual = match schema {
                ValueSchema::Scalar(kind) if field.name == "$" => Some(*kind),
                ValueSchema::Row(fields) => fields.get(&field.name).copied(),
                _ => None,
            };
            if actual != Some(field.kind) {
                return Err(QueryError::InvalidBinding);
            }
        }
        if self
            .author
            .as_ref()
            .is_some_and(|field| field.kind != ScalarKind::PublicKey)
            || self
                .read_relays
                .field()
                .is_some_and(|field| field.kind != ScalarKind::Relay)
            || self
                .relay_author
                .as_ref()
                .is_some_and(|field| field.kind != ScalarKind::Relay)
        {
            return Err(QueryError::InvalidBinding);
        }
        Ok(())
    }

    fn materialize(&self, value: &QueryValue) -> Option<EventSelection> {
        let mut filters = self.filters.clone();
        if let Some(field) = &self.author {
            let QueryValue::PublicKey(author) = value.field(field)? else {
                return None;
            };
            for filter in &mut filters {
                filter.authors = Some(BTreeSet::from([*author]));
            }
        }
        if let Some((tag, field)) = &self.tag {
            let QueryValue::Text(tag_value) = value.field(field)? else {
                return None;
            };
            let tag = nostr::prelude::SingleLetterTag::from_char(*tag).ok()?;
            for filter in &mut filters {
                filter
                    .generic_tags
                    .insert(tag, BTreeSet::from([tag_value.clone()]));
            }
        }
        let read_relays = match &self.read_relays {
            TemplateReadRelays::Routed => ReadRelays::Routed,
            TemplateReadRelays::From(field) => {
                let QueryValue::Relay(relay) = value.field(field)? else {
                    return None;
                };
                ReadRelays::From(BTreeSet::from([relay.clone()]))
            }
            TemplateReadRelays::OnlyFrom(field) => {
                let QueryValue::Relay(relay) = value.field(field)? else {
                    return None;
                };
                ReadRelays::OnlyFrom(BTreeSet::from([relay.clone()]))
            }
        };
        let relay_author = self.relay_author.as_ref().and_then(|field| {
            let QueryValue::Relay(relay) = value.field(field)? else {
                return None;
            };
            Some(relay.clone())
        });
        if self.relay_author.is_some() && relay_author.is_none() {
            return None;
        }
        EventSelection::new(filters, read_relays)
            .ok()
            .map(|selection| match relay_author {
                Some(relay) => selection.authored_by_relay(relay),
                None => selection,
            })
    }
}

impl TemplateReadRelays {
    fn field(&self) -> Option<&ValueField> {
        match self {
            Self::Routed => None,
            Self::From(field) | Self::OnlyFrom(field) => Some(field),
        }
    }
}

/// A per-value materialized event-selection family.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectionFamily {
    values: ValueSet,
    template: EventSelectionTemplate,
}

impl SelectionFamily {
    pub fn tag_scalar(&self, tag: impl Into<String>, index: usize, kind: ScalarKind) -> ValueSet {
        ValueSet::tag_scalar(self.clone(), tag, index, kind)
    }

    pub fn tag_row(
        &self,
        tag: impl Into<String>,
        fields: impl IntoIterator<Item = (ValueField, usize)>,
    ) -> Result<ValueSet, QueryError> {
        ValueSet::tag_row(self.clone(), tag, fields)
    }
}

/// Immutable, acyclic final reactive plan. Its static selections preserve raw
/// matches while each family retains all value-to-record correlations.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClosedQuery {
    selections: Vec<EventSelection>,
    families: Vec<SelectionFamily>,
}

impl ClosedQuery {
    pub fn new(
        selections: impl IntoIterator<Item = EventSelection>,
        families: impl IntoIterator<Item = SelectionFamily>,
    ) -> Result<Self, QueryError> {
        let mut selections: Vec<_> = selections.into_iter().collect();
        selections.sort();
        selections.dedup();
        let mut families: Vec<_> = families.into_iter().collect();
        families.sort();
        families.dedup();
        if selections.is_empty() && families.is_empty() {
            return Err(QueryError::EmptySelections);
        }
        Ok(Self {
            selections,
            families,
        })
    }

    pub fn project<T, P>(self, projection: P) -> ProjectedQuery<T>
    where
        P: Projection<T>,
    {
        ProjectedQuery {
            query: self,
            projection: Arc::new(projection),
        }
    }

    fn depends_on_accounts(&self) -> bool {
        self.families
            .iter()
            .any(|family| value_depends_on_accounts(&family.values.plan))
    }
}

/// Pure output mapping. It receives authoritative bound matches only; it has
/// no owner, source policy, acquisition or mutation capability.
pub trait Projection<T>: Send + Sync + 'static {
    fn project(&self, matches: &[BoundMatch]) -> Vec<T>;
}

impl<T, F> Projection<T> for F
where
    F: Fn(&[BoundMatch]) -> Vec<T> + Send + Sync + 'static,
{
    fn project(&self, matches: &[BoundMatch]) -> Vec<T> {
        self(matches)
    }
}

impl<T: 'static> Projection<T> for Arc<dyn Projection<T>> {
    fn project(&self, matches: &[BoundMatch]) -> Vec<T> {
        (**self).project(matches)
    }
}

pub struct ProjectedQuery<T> {
    query: ClosedQuery,
    projection: Arc<dyn Projection<T>>,
}

/// One complete typed current level. Raw matches remain available beside the
/// projection so malformed or unrecognised records never disappear.
#[derive(Debug, Clone)]
pub struct ClosedSubscriptionState<T> {
    revision: SubscriptionRevision,
    accounts_revision: AccountsRevision,
    events_revision: Revision,
    matches: Arc<[EventRecord]>,
    bound_matches: Arc<[BoundMatch]>,
    result: Arc<[T]>,
}

impl<T> ClosedSubscriptionState<T> {
    pub fn revision(&self) -> SubscriptionRevision {
        self.revision
    }
    pub fn accounts_revision(&self) -> AccountsRevision {
        self.accounts_revision
    }
    pub fn events_revision(&self) -> Revision {
        self.events_revision
    }
    pub fn matches(&self) -> &[EventRecord] {
        &self.matches
    }
    pub fn bound_matches(&self) -> &[BoundMatch] {
        &self.bound_matches
    }
    pub fn result(&self) -> &[T] {
        &self.result
    }
}

struct ClosedNodeState {
    revision: SubscriptionRevision,
    accounts_revision: AccountsRevision,
    events_revision: Revision,
    matches: Arc<[EventRecord]>,
    bound_matches: Arc<[BoundMatch]>,
}

struct ClosedNode<S: EventStore, C: Clock> {
    query: ClosedQuery,
    state: RwLock<ClosedNodeState>,
    signal: watch::Sender<SubscriptionRevision>,
    owner: Arc<Owner<S, C>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl<S: EventStore, C: Clock> Drop for ClosedNode<S, C> {
    fn drop(&mut self) {
        if let Some(task) = self.task.get_mut().expect("closed task poisoned").take() {
            task.abort();
        }
    }
}

struct ClosedProjection<T> {
    _node: Arc<dyn std::any::Any + Send + Sync>,
    projection: Arc<dyn Projection<T>>,
    state: RwLock<ClosedSubscriptionState<T>>,
    signal: watch::Sender<SubscriptionRevision>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl<T> Drop for ClosedProjection<T> {
    fn drop(&mut self) {
        if let Some(task) = self.task.get_mut().expect("closed task poisoned").take() {
            task.abort();
        }
    }
}

/// Retained synchronous handle for one closed typed plan.
pub struct ClosedSubscription<T> {
    node: Arc<ClosedProjection<T>>,
    receiver: tokio::sync::Mutex<watch::Receiver<SubscriptionRevision>>,
}

impl<T> ClosedSubscription<T> {
    pub fn current(&self) -> ClosedSubscriptionState<T>
    where
        T: Clone,
    {
        self.node
            .state
            .read()
            .expect("subscription state poisoned")
            .clone()
    }

    pub async fn changed(&self) -> bool {
        self.receiver.lock().await.changed().await.is_ok()
    }
}

impl<S: EventStore, C: Clock> Subscriptions<S, C> {
    /// Attach to Accounts and Events before sampling their complete levels, then
    /// return the initial result synchronously. Each later wake follows a fully
    /// recomputed dependent result revision.
    pub fn subscribe_closed<T, P>(
        &self,
        query: ClosedQuery,
        projection: P,
    ) -> Result<ClosedSubscription<T>, S::Error>
    where
        T: Clone + Send + Sync + 'static,
        P: Projection<T>,
    {
        let node = self.subscribe_closed_node(query)?;
        let projection: Arc<dyn Projection<T>> = Arc::new(projection);
        let (signal, _) = watch::channel(SubscriptionRevision::default());
        let raw = node.current();
        let result_values = projection.project(&raw.bound_matches);
        let projection_node = Arc::new(ClosedProjection {
            _node: node.clone(),
            projection,
            state: RwLock::new(ClosedSubscriptionState {
                revision: raw.revision,
                accounts_revision: raw.accounts_revision,
                events_revision: raw.events_revision,
                matches: raw.matches,
                bound_matches: raw.bound_matches,
                result: result_values.into(),
            }),
            signal,
            task: Mutex::new(None),
        });
        let result = ClosedSubscription {
            node: Arc::clone(&projection_node),
            receiver: tokio::sync::Mutex::new(projection_node.signal.subscribe()),
        };
        let weak_projection = Arc::downgrade(&projection_node);
        let mut closed_signal = node.signal.subscribe();
        let weak_node = Arc::downgrade(&node);
        let task = tokio::spawn(async move {
            while closed_signal.changed().await.is_ok() {
                let (Some(projection), Some(node)) =
                    (weak_projection.upgrade(), weak_node.upgrade())
                else {
                    return;
                };
                projection.update(node.current());
            }
        });
        *projection_node.task.lock().expect("closed task poisoned") = Some(task);
        Ok(result)
    }

    pub fn subscribe_projected<T>(
        &self,
        query: ProjectedQuery<T>,
    ) -> Result<ClosedSubscription<T>, S::Error>
    where
        T: Clone + Send + Sync + 'static,
    {
        self.subscribe_closed(query.query, query.projection)
    }

    fn subscribe_closed_node(&self, query: ClosedQuery) -> Result<Arc<ClosedNode<S, C>>, S::Error> {
        let mut registry = self
            .owner
            .registry
            .lock()
            .expect("subscriptions map poisoned");
        registry.cleanup();
        if let Some(node) = registry.closed_nodes.get(&query).and_then(Weak::upgrade) {
            return Ok(node);
        }

        let mut accounts_signal = self.owner.accounts.subscribe_changes();
        let mut events_signal = self.owner.events.subscribe_changes();
        let mut relay_authors_signal = self.owner.relay_authors.subscribe_changes();
        let accounts = self.owner.accounts.current();
        let events = self.owner.events.current()?;
        let evaluated = evaluate_closed(
            &accounts,
            &events,
            &query,
            self.owner.relay_authors.as_ref(),
        );
        let (signal, _) = watch::channel(SubscriptionRevision::default());
        let node = Arc::new(ClosedNode {
            query: query.clone(),
            state: RwLock::new(ClosedNodeState {
                revision: SubscriptionRevision::default(),
                accounts_revision: accounts.revision(),
                events_revision: events.revision(),
                matches: evaluated.matches.into(),
                bound_matches: evaluated.bound_matches.into(),
            }),
            signal,
            owner: Arc::clone(&self.owner),
            task: Mutex::new(None),
        });
        registry.closed_nodes.insert(query, Arc::downgrade(&node));
        let weak_node = Arc::downgrade(&node);
        let task = tokio::spawn(async move {
            loop {
                let Some(node) = weak_node.upgrade() else {
                    return;
                };
                let watch_accounts = node.query.depends_on_accounts();
                drop(node);
                let accounts_changed = tokio::select! {
                    changed = accounts_signal.changed(), if watch_accounts => {
                        if changed.is_err() { return; }
                        true
                    }
                    changed = events_signal.changed() => {
                        if changed.is_err() { return; }
                        false
                    }
                    changed = relay_authors_signal.changed() => {
                        if changed.is_err() { return; }
                        true
                    }
                };
                let Some(node) = weak_node.upgrade() else {
                    return;
                };
                let accounts = node.owner.accounts.current();
                let Ok(events) = node.owner.events.current() else {
                    continue;
                };
                if !accounts_changed && !closed_events_changed(&node, &accounts, &events) {
                    continue;
                }
                node.update(accounts, events);
            }
        });
        *node.task.lock().expect("closed task poisoned") = Some(task);
        Ok(node)
    }
}

impl<S: EventStore, C: Clock> ClosedNode<S, C> {
    fn current(&self) -> ClosedNodeState {
        let state = self
            .state
            .read()
            .expect("closed subscription state poisoned");
        ClosedNodeState {
            revision: state.revision,
            accounts_revision: state.accounts_revision,
            events_revision: state.events_revision,
            matches: Arc::clone(&state.matches),
            bound_matches: Arc::clone(&state.bound_matches),
        }
    }

    fn update(&self, accounts: AccountsSnapshot, events: EventsSnapshot) {
        let evaluated = evaluate_closed(
            &accounts,
            &events,
            &self.query,
            self.owner.relay_authors.as_ref(),
        );
        let mut state = self
            .state
            .write()
            .expect("closed subscription state poisoned");
        if state.matches.as_ref() == evaluated.matches.as_slice()
            && state.bound_matches.as_ref() == evaluated.bound_matches.as_slice()
        {
            return;
        }
        let revision = state.revision.next();
        *state = ClosedNodeState {
            revision,
            accounts_revision: accounts.revision(),
            events_revision: events.revision(),
            matches: evaluated.matches.into(),
            bound_matches: evaluated.bound_matches.into(),
        };
        drop(state);
        self.signal.send_replace(revision);
    }
}

impl<T: 'static> ClosedProjection<T> {
    fn update(&self, raw: ClosedNodeState) {
        let result = self.projection.project(&raw.bound_matches);
        let mut state = self
            .state
            .write()
            .expect("closed subscription state poisoned");
        *state = ClosedSubscriptionState {
            revision: raw.revision,
            accounts_revision: raw.accounts_revision,
            events_revision: raw.events_revision,
            matches: raw.matches,
            bound_matches: raw.bound_matches,
            result: result.into(),
        };
        drop(state);
        self.signal.send_replace(raw.revision);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Contributor {
    Account(AccountsRevision),
    Event(EventId),
}

type Contributions = BTreeMap<QueryValue, BTreeSet<Contributor>>;

fn evaluate_values(
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
    plan: &ValuePlan,
) -> Contributions {
    match plan {
        ValuePlan::CurrentAccount => accounts.current().map_or_else(BTreeMap::new, |key| {
            BTreeMap::from([(
                QueryValue::PublicKey(key),
                BTreeSet::from([Contributor::Account(accounts.revision())]),
            )])
        }),
        ValuePlan::Extract {
            family,
            tag,
            fields,
        } => {
            let mut values = BTreeMap::new();
            for bound in evaluate_family(accounts, events, family, None) {
                for row in bound.record.event().tags.iter().map(|tag| tag.as_slice()) {
                    if row.first() != Some(tag) {
                        continue;
                    }
                    let parsed: Option<Vec<_>> = fields
                        .iter()
                        .map(|(field, index)| {
                            row.get(*index)
                                .and_then(|raw| parse_scalar(raw, field.kind))
                                .map(|value| (field, value))
                        })
                        .collect();
                    let Some(parsed) = parsed else { continue };
                    let value = if fields.len() == 1 && fields[0].0.name == "$" {
                        parsed.into_iter().next().expect("one scalar field").1
                    } else {
                        QueryValue::Row(
                            parsed
                                .into_iter()
                                .map(|(field, value)| (field.name.clone(), value))
                                .collect(),
                        )
                    };
                    values
                        .entry(value)
                        .or_insert_with(BTreeSet::new)
                        .insert(Contributor::Event(bound.record.event().id));
                }
            }
            values
        }
        ValuePlan::Union(left, right) => {
            let mut result = evaluate_values(accounts, events, left);
            for (value, contributors) in evaluate_values(accounts, events, right) {
                result.entry(value).or_default().extend(contributors);
            }
            result
        }
        ValuePlan::Intersection(left, right) => {
            let left = evaluate_values(accounts, events, left);
            let right = evaluate_values(accounts, events, right);
            left.into_iter()
                .filter_map(|(value, mut contributors)| {
                    right.get(&value).map(|other| {
                        contributors.extend(other.iter().cloned());
                        (value, contributors)
                    })
                })
                .collect()
        }
        ValuePlan::Difference(left, right) => {
            let left = evaluate_values(accounts, events, left);
            let right = evaluate_values(accounts, events, right);
            left.into_iter()
                .filter(|(value, _)| !right.contains_key(value))
                .collect()
        }
    }
}

fn value_depends_on_accounts(plan: &ValuePlan) -> bool {
    match plan {
        ValuePlan::CurrentAccount => true,
        ValuePlan::Extract { family, .. } => value_depends_on_accounts(&family.values.plan),
        ValuePlan::Union(left, right)
        | ValuePlan::Intersection(left, right)
        | ValuePlan::Difference(left, right) => {
            value_depends_on_accounts(left) || value_depends_on_accounts(right)
        }
    }
}

fn parse_scalar(raw: &str, kind: ScalarKind) -> Option<QueryValue> {
    match kind {
        ScalarKind::Text => Some(QueryValue::Text(raw.to_owned())),
        ScalarKind::PublicKey => PublicKey::from_str(raw).ok().map(QueryValue::PublicKey),
        ScalarKind::Relay => RelayUrl::parse(raw).ok().map(QueryValue::Relay),
    }
}

fn evaluate_family(
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
    family: &SelectionFamily,
    relay_authors: Option<&dyn RelayAuthorSource>,
) -> Vec<BoundMatch> {
    let mut matches = Vec::new();
    for value in evaluate_values(accounts, events, &family.values.plan).into_keys() {
        let Some(selection) = family.template.materialize(&value) else {
            continue;
        };
        for record in evaluate_selection(events, &selection)
            .into_iter()
            .filter(|record| {
                selection.relay_author.as_ref().is_none_or(|relay| {
                    relay_authors
                        .is_some_and(|source| source.author(relay) == Some(record.event().pubkey))
                })
            })
        {
            matches.push(BoundMatch {
                value: value.clone(),
                record,
            });
        }
    }
    matches.sort_by_key(|bound| (bound.record.event().id, bound.value.clone()));
    matches
}

struct ClosedEvaluation {
    matches: Vec<EventRecord>,
    bound_matches: Vec<BoundMatch>,
}

fn evaluate_closed(
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
    query: &ClosedQuery,
    relay_authors: &dyn RelayAuthorSource,
) -> ClosedEvaluation {
    let mut matches = BTreeMap::new();
    for selection in &query.selections {
        for record in evaluate_selection(events, selection) {
            matches.insert(record.event().id, record);
        }
    }
    let mut bound_matches = Vec::new();
    for family in &query.families {
        collect_value_matches(accounts, events, &family.values.plan, &mut matches);
        for bound in evaluate_family(accounts, events, family, Some(relay_authors)) {
            matches
                .entry(bound.record.event().id)
                .or_insert_with(|| bound.record.clone());
            bound_matches.push(bound);
        }
    }
    bound_matches.sort_by_key(|bound| (bound.record.event().id, bound.value.clone()));
    let mut matches: Vec<_> = matches.into_values().collect();
    matches.sort_by_key(|record| {
        (
            std::cmp::Reverse(record.event().created_at),
            record.event().id,
        )
    });
    ClosedEvaluation {
        matches,
        bound_matches,
    }
}

/// Events change descriptions are only a candidate index. A missing history
/// window falls back to a complete level; a named prior member or current
/// materialized selection makes this node dirty.
fn closed_events_changed<S: EventStore, C: Clock>(
    node: &ClosedNode<S, C>,
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
) -> bool {
    let state = node.state.read().expect("subscription state poisoned");
    let previous = state.events_revision;
    let prior_members: BTreeSet<_> = state
        .matches
        .iter()
        .map(|record| record.event().id)
        .collect();
    drop(state);
    let ChangesSince::Changes(changes) = events.changes_since(previous) else {
        return true;
    };
    let selections = materialized_selections(accounts, events, &node.query);
    changes
        .iter()
        .flat_map(|change| &change.affected_ids)
        .any(|id| {
            prior_members.contains(id)
                || events.record(id).is_some_and(|record| {
                    selections.iter().any(|selection| {
                        evaluate_selection(events, selection)
                            .iter()
                            .any(|candidate| candidate.event().id == record.event().id)
                    })
                })
        })
}

fn materialized_selections(
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
    query: &ClosedQuery,
) -> Vec<EventSelection> {
    let mut selections = query.selections.clone();
    for family in &query.families {
        collect_materialized_value_selections(
            accounts,
            events,
            &family.values.plan,
            &mut selections,
        );
        for value in evaluate_values(accounts, events, &family.values.plan).into_keys() {
            if let Some(selection) = family.template.materialize(&value) {
                selections.push(selection);
            }
        }
    }
    selections.sort();
    selections.dedup();
    selections
}

fn collect_materialized_value_selections(
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
    plan: &ValuePlan,
    selections: &mut Vec<EventSelection>,
) {
    match plan {
        ValuePlan::CurrentAccount => {}
        ValuePlan::Extract { family, .. } => {
            collect_materialized_value_selections(
                accounts,
                events,
                &family.values.plan,
                selections,
            );
            for value in evaluate_values(accounts, events, &family.values.plan).into_keys() {
                if let Some(selection) = family.template.materialize(&value) {
                    selections.push(selection);
                }
            }
        }
        ValuePlan::Union(left, right)
        | ValuePlan::Intersection(left, right)
        | ValuePlan::Difference(left, right) => {
            collect_materialized_value_selections(accounts, events, left, selections);
            collect_materialized_value_selections(accounts, events, right, selections);
        }
    }
}

fn collect_value_matches(
    accounts: &AccountsSnapshot,
    events: &EventsSnapshot,
    plan: &ValuePlan,
    matches: &mut BTreeMap<EventId, EventRecord>,
) {
    match plan {
        ValuePlan::CurrentAccount => {}
        ValuePlan::Extract { family, .. } => {
            collect_value_matches(accounts, events, &family.values.plan, matches);
            for bound in evaluate_family(accounts, events, family, None) {
                matches
                    .entry(bound.record.event().id)
                    .or_insert(bound.record);
            }
        }
        ValuePlan::Union(left, right)
        | ValuePlan::Intersection(left, right)
        | ValuePlan::Difference(left, right) => {
            collect_value_matches(accounts, events, left, matches);
            collect_value_matches(accounts, events, right, matches);
        }
    }
}

fn evaluate_selection(snapshot: &EventsSnapshot, selection: &EventSelection) -> Vec<EventRecord> {
    match &selection.read_relays {
        ReadRelays::Routed | ReadRelays::From(_) => snapshot.query(&selection.filters, None),
        ReadRelays::OnlyFrom(relays) => snapshot.query(&selection.filters, Some(relays)),
    }
}

fn evaluate(snapshot: &EventsSnapshot, query: &Query) -> Vec<EventRecord> {
    let mut result = BTreeMap::<EventId, EventRecord>::new();
    for selection in &query.selections {
        let matches = match &selection.read_relays {
            ReadRelays::Routed | ReadRelays::From(_) => snapshot.query(&selection.filters, None),
            ReadRelays::OnlyFrom(relays) => snapshot.query(&selection.filters, Some(relays)),
        };
        for record in matches {
            result.insert(record.event().id, record);
        }
    }
    let mut result: Vec<_> = result.into_values().collect();
    result.sort_by_key(|record| {
        (
            std::cmp::Reverse(record.event().created_at),
            record.event().id,
        )
    });
    result
}
