//! Inert typed query descriptions and accepted query results.
//!
//! A [`Query<T>`] is data plus pure callbacks. Constructing or cloning one
//! reads no input, opens no subscription, performs no I/O, and starts no task.

use std::any::Any;
use std::collections::{BTreeSet, hash_map::DefaultHasher};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fava_events::{EventRecord, RelayUrl};
use fava_live::{Changes, Live};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{Event, Filter, PublicKey};
use serde_json::Value as JsonValue;

static NEXT_OPAQUE_ID: AtomicU64 = AtomicU64::new(1);

fn opaque_id() -> u64 {
    NEXT_OPAQUE_ID.fetch_add(1, Ordering::Relaxed)
}

/// Stable identity of one query description or captured input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QueryId(u64);

impl QueryId {
    /// Returns the process-local numeric identity.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Routing-only context captured by a routed event leaf.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoutedRead {
    event_references: BTreeSet<Nip19Event>,
}

impl RoutedRead {
    /// Captures event references whose relay hints are available to routers.
    pub fn with_event_references(event_references: impl IntoIterator<Item = Nip19Event>) -> Self {
        Self {
            event_references: event_references.into_iter().collect(),
        }
    }

    /// Returns the captured NIP-19 event references.
    pub fn event_references(&self) -> &BTreeSet<Nip19Event> {
        &self.event_references
    }
}

/// Captured source choice for one event-query leaf.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventSource {
    /// Let the installed routers select relay acquisition.
    Routed(RoutedRead),
    /// Acquire from these relays but include every locally accepted match.
    From(BTreeSet<RelayUrl>),
    /// Acquire from and require a factual occurrence at one of these relays.
    OnlyFrom(BTreeSet<RelayUrl>),
}

/// One materialized native-filter read requested by a query evaluation.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventRequest {
    query: QueryId,
    filters: Arc<[Filter]>,
    source: EventSource,
}

impl EventRequest {
    /// Identity of the event leaf that produced this request.
    pub fn query(&self) -> QueryId {
        self.query
    }

    /// Native filters, including fields unsupported by a particular executor.
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    /// Captured source choice for this leaf.
    pub fn source(&self) -> &EventSource {
        &self.source
    }
}

/// A relay document value read through ordinary query execution.
#[derive(Debug, Clone, PartialEq)]
pub struct RelayDocument {
    relay: RelayUrl,
    fields: JsonValue,
    self_key: Option<PublicKey>,
}

impl RelayDocument {
    /// Creates a value from the Relays owner's public document snapshot.
    #[doc(hidden)]
    pub fn new(relay: RelayUrl, fields: JsonValue, self_key: Option<PublicKey>) -> Self {
        Self {
            relay,
            fields,
            self_key,
        }
    }

    /// Returns the relay whose document supplied this value.
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }

    /// Returns the retained native NIP-11 document fields.
    pub fn fields(&self) -> &JsonValue {
        &self.fields
    }

    /// Returns the usable NIP-11 `self` key, if present.
    pub fn self_key(&self) -> Option<PublicKey> {
        self.self_key
    }
}

/// Factual origin retained beside one accepted query value.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueAssociation {
    /// An Events-owned accepted record contributed the value.
    Accepted { query: QueryId, record: EventRecord },
    /// A caller-supplied fixed value contributed the value.
    Fixed { input: QueryId },
    /// A caller-controlled live value and revision contributed the value.
    Live { input: QueryId, revision: u64 },
    /// A Relays-owned public document operation contributed the value.
    Document { input: QueryId, relay: RelayUrl },
}

impl ValueAssociation {
    /// Returns the accepted record when this association came from Events.
    pub fn accepted_record(&self) -> Option<&EventRecord> {
        match self {
            Self::Accepted { record, .. } => Some(record),
            Self::Fixed { .. } | Self::Live { .. } | Self::Document { .. } => None,
        }
    }

    /// Returns the query or input identity that contributed the value.
    pub fn input(&self) -> QueryId {
        match self {
            Self::Accepted { query, .. } => *query,
            Self::Fixed { input } | Self::Live { input, .. } | Self::Document { input, .. } => {
                *input
            }
        }
    }
}

/// One immutable typed value and all of its contributing associations.
pub struct QueryValue<T> {
    value: Arc<T>,
    associations: Arc<[ValueAssociation]>,
}

impl<T> Clone for QueryValue<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            associations: Arc::clone(&self.associations),
        }
    }
}

impl<T: PartialEq> PartialEq for QueryValue<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value && self.associations == other.associations
    }
}

impl<T: Eq> Eq for QueryValue<T> {}

impl<T> QueryValue<T> {
    /// Returns the shared typed value without requiring `T: Clone`.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// Clones the immutable shared value handle.
    pub fn value_arc(&self) -> Arc<T> {
        Arc::clone(&self.value)
    }

    /// Returns every factual association retained for this value.
    pub fn associations(&self) -> &[ValueAssociation] {
        &self.associations
    }

    fn with_value<U>(&self, value: U) -> QueryValue<U> {
        QueryValue {
            value: Arc::new(value),
            associations: Arc::clone(&self.associations),
        }
    }

    #[doc(hidden)]
    pub fn accepted(value: Arc<T>, query: QueryId, record: EventRecord) -> Self {
        Self {
            value,
            associations: Arc::from([ValueAssociation::Accepted { query, record }]),
        }
    }

    #[doc(hidden)]
    pub fn document(value: T, input: QueryId, relay: RelayUrl) -> Self {
        Self {
            value: Arc::new(value),
            associations: Arc::from([ValueAssociation::Document { input, relay }]),
        }
    }
}

/// Kind of factual input represented by one source record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceKind {
    Store,
    Relay { relay: RelayUrl },
    Fixed,
    Live,
    Document { relay: RelayUrl },
}

/// Actual initial-response state for a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitialResponse {
    NotApplicable,
    Pending,
    Processed {
        /// Physical response provider, not a newly attached logical consumer.
        provider: u64,
        /// Exact provider filters which produced this response boundary.
        filters: Arc<[Filter]>,
        attempt: u64,
        accepted_events: u64,
        invalid_events: u64,
        outcome: InitialResponseOutcome,
    },
}

/// Outcome of processing one real initial-response boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitialResponseOutcome {
    Succeeded,
    AcceptanceFailed { reason: String },
    AcceptanceIndeterminate { reason: String },
}

/// A later fact that does not overwrite a processed initial response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInterruption {
    pub attempt: u64,
    pub reason: String,
}

/// Explicit source failure; successful emptiness has no failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceFailure {
    Store { reason: String },
    Refused { reason: String },
    LocalAcceptance { reason: String },
    Document { reason: String },
    UnsupportedNativeConstraint { field: &'static str },
}

/// One factual source/input outcome retained in a [`QueryResult`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRecord {
    input: QueryId,
    revision: u64,
    kind: SourceKind,
    initial_response: InitialResponse,
    interruption: Option<SourceInterruption>,
    failure: Option<SourceFailure>,
    closed: bool,
}

impl SourceRecord {
    /// Creates a complete factual source record.
    #[doc(hidden)]
    pub fn new(
        input: QueryId,
        revision: u64,
        kind: SourceKind,
        initial_response: InitialResponse,
        interruption: Option<SourceInterruption>,
        failure: Option<SourceFailure>,
        closed: bool,
    ) -> Self {
        Self {
            input,
            revision,
            kind,
            initial_response,
            interruption,
            failure,
            closed,
        }
    }

    /// Returns the query/input identity represented by this record.
    pub fn input(&self) -> QueryId {
        self.input
    }

    /// Returns the input or operation-attempt revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns the factual source kind.
    pub fn kind(&self) -> &SourceKind {
        &self.kind
    }

    /// Returns the actual initial-response state.
    pub fn initial_response(&self) -> &InitialResponse {
        &self.initial_response
    }

    /// Returns a later interruption without replacing initial-response history.
    pub fn interruption(&self) -> Option<&SourceInterruption> {
        self.interruption.as_ref()
    }

    /// Returns the explicit failure, if one occurred.
    pub fn failure(&self) -> Option<&SourceFailure> {
        self.failure.as_ref()
    }

    /// Reports producer/operation closure independently of prior success.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Reports whether this source still lacks a processed initial response.
    pub fn is_unfinished(&self) -> bool {
        matches!(self.initial_response, InitialResponse::Pending) && self.failure.is_none()
    }
}

/// Immutable accepted values and factual source outcomes from ordinary query execution.
pub struct QueryResult<T> {
    values: Arc<[QueryValue<T>]>,
    sources: Arc<[SourceRecord]>,
}

/// Type-erased query value used only to retain heterogeneous typed router
/// inputs through the ordinary subscription executor.
#[doc(hidden)]
#[derive(Clone)]
pub struct ErasedValue(Arc<dyn Any + Send + Sync>);

impl ErasedValue {
    fn new<T: Send + Sync + 'static>(value: Arc<T>) -> Self {
        Self(value)
    }

    fn downcast<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        Arc::clone(&self.0).downcast().ok()
    }
}

impl<T> Clone for QueryResult<T> {
    fn clone(&self) -> Self {
        Self {
            values: Arc::clone(&self.values),
            sources: Arc::clone(&self.sources),
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for QueryResult<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("QueryResult")
            .field(
                "values",
                &self
                    .values
                    .iter()
                    .map(QueryValue::value)
                    .collect::<Vec<_>>(),
            )
            .field("sources", &self.sources)
            .finish()
    }
}

impl<T: PartialEq> PartialEq for QueryResult<T> {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values && self.sources == other.sources
    }
}

impl<T: Eq> Eq for QueryResult<T> {}

impl<T> Default for QueryResult<T> {
    fn default() -> Self {
        Self {
            values: Arc::from([]),
            sources: Arc::from([]),
        }
    }
}

impl<T> QueryResult<T> {
    /// Creates an immutable result from already evaluated values and sources.
    #[doc(hidden)]
    pub fn new(values: Vec<QueryValue<T>>, sources: Vec<SourceRecord>) -> Self {
        Self {
            values: values.into(),
            sources: sources.into(),
        }
    }

    /// Returns accepted/fixed/live/document values in query evaluation order.
    pub fn values(&self) -> &[QueryValue<T>] {
        &self.values
    }

    /// Iterates accepted values without cloning their bodies.
    pub fn iter(&self) -> impl Iterator<Item = &QueryValue<T>> {
        self.values.iter()
    }

    /// Returns all factual source/input records, including failed or unfinished ones.
    pub fn sources(&self) -> &[SourceRecord] {
        &self.sources
    }

    /// Erases only the value type while preserving result order, source facts,
    /// and every accepted-value association.
    #[doc(hidden)]
    pub fn erase(&self) -> QueryResult<ErasedValue>
    where
        T: Send + Sync + 'static,
    {
        QueryResult {
            values: self
                .values
                .iter()
                .map(|value| QueryValue {
                    value: Arc::new(ErasedValue::new(value.value_arc())),
                    associations: Arc::clone(&value.associations),
                })
                .collect(),
            sources: Arc::clone(&self.sources),
        }
    }
}

impl QueryResult<ErasedValue> {
    /// Restores the typed result hidden by [`Query::erase`].
    #[doc(hidden)]
    pub fn downcast<T: Send + Sync + 'static>(&self) -> Option<QueryResult<T>> {
        let values = self
            .values
            .iter()
            .map(|value| {
                Some(QueryValue {
                    value: value.value.downcast()?,
                    associations: Arc::clone(&value.associations),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(QueryResult {
            values: values.into(),
            sources: Arc::clone(&self.sources),
        })
    }
}

/// A live dependency discovered while interpreting a query.
#[doc(hidden)]
#[derive(Clone)]
pub struct InputDependency {
    id: QueryId,
    changes: Changes,
    current: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl InputDependency {
    pub fn id(&self) -> QueryId {
        self.id
    }

    pub fn changes(&self) -> Changes {
        self.changes.clone()
    }

    pub fn is_current(&self) -> bool {
        (self.current)()
    }
}

/// One pure interpretation result used by the ordinary subscription owner.
#[doc(hidden)]
pub struct Evaluation<T> {
    pub values: Vec<QueryValue<T>>,
    pub sources: Vec<SourceRecord>,
    pub inputs: Vec<InputDependency>,
}

impl<T> Default for Evaluation<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            sources: Vec::new(),
            inputs: Vec::new(),
        }
    }
}

impl<T> Evaluation<T> {
    fn extend(&mut self, other: Evaluation<T>) {
        self.values.extend(other.values);
        self.sources.extend(other.sources);
        self.inputs.extend(other.inputs);
    }
}

/// Pure data-access boundary implemented only by ordinary query execution.
#[doc(hidden)]
pub trait EvaluationEnvironment {
    fn events(&self, request: &EventRequest) -> Evaluation<Event>;
    fn document(&self, input: QueryId, relay: &RelayUrl) -> Evaluation<RelayDocument>;
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum QueryKey {
    Events {
        filters: Arc<[Filter]>,
        source: EventSource,
        authors: Arc<[Arc<QueryKey>]>,
    },
    Fixed(u64),
    Live(u64),
    Document {
        relay: RelayUrl,
    },
    FilterMap {
        input: Arc<QueryKey>,
        callback: u64,
    },
    FlatMap {
        input: Arc<QueryKey>,
        callback: u64,
    },
    QueryMap {
        input: Arc<QueryKey>,
        callback: u64,
    },
    CollectMap {
        input: Arc<QueryKey>,
        callback: u64,
    },
    Union(Arc<[Arc<QueryKey>]>),
    RelayAuthor {
        input: Arc<QueryKey>,
        relay: RelayUrl,
    },
}

fn key_id(key: &QueryKey) -> QueryId {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    QueryId(hasher.finish())
}

type Evaluate<T> = dyn Fn(&dyn EvaluationEnvironment) -> Evaluation<T> + Send + Sync;
type EventLeaf = (Arc<[Filter]>, EventSource, Arc<[Query<PublicKey>]>);

/// One inert typed query language used by apps, protocol helpers, subscriptions, and routers.
pub struct Query<T> {
    key: Arc<QueryKey>,
    evaluate: Arc<Evaluate<T>>,
    event_leaf: Option<EventLeaf>,
    marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Query<T> {
    fn clone(&self) -> Self {
        Self {
            key: Arc::clone(&self.key),
            evaluate: Arc::clone(&self.evaluate),
            event_leaf: self.event_leaf.clone(),
            marker: PhantomData,
        }
    }
}

impl<T> fmt::Debug for Query<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Query")
            .field("id", &self.id())
            .field("description", &self.key)
            .finish()
    }
}

impl<T> PartialEq for Query<T> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl<T> Eq for Query<T> {}
impl<T> PartialOrd for Query<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for Query<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key.cmp(&other.key)
    }
}
impl<T> Hash for Query<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

impl<T> Query<T> {
    /// Returns the stable identity of this description. Clones retain it.
    pub fn id(&self) -> QueryId {
        key_id(&self.key)
    }

    /// Erases only the value type while preserving each value association and
    /// every factual source outcome. Routing uses this bridge privately so one
    /// retained executor can hold heterogeneous router inputs.
    #[doc(hidden)]
    pub fn erase(self) -> Query<ErasedValue>
    where
        T: Send + Sync + 'static,
    {
        let key = Arc::clone(&self.key);
        Query {
            key,
            evaluate: Arc::new(move |environment| {
                let input = (self.evaluate)(environment);
                Evaluation {
                    values: input
                        .values
                        .into_iter()
                        .map(|value| QueryValue {
                            value: Arc::new(ErasedValue::new(value.value)),
                            associations: value.associations,
                        })
                        .collect(),
                    sources: input.sources,
                    inputs: input.inputs,
                }
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Returns event sources from statically declared leaves in this query.
    /// Runtime values produced by `query_map` are intentionally absent.
    #[doc(hidden)]
    pub fn declared_event_sources(&self) -> Vec<EventSource> {
        fn collect(key: &QueryKey, sources: &mut Vec<EventSource>) {
            match key {
                QueryKey::Events {
                    source, authors, ..
                } => {
                    sources.push(source.clone());
                    for author in authors.iter() {
                        collect(author, sources);
                    }
                }
                QueryKey::FilterMap { input, .. }
                | QueryKey::FlatMap { input, .. }
                | QueryKey::QueryMap { input, .. }
                | QueryKey::CollectMap { input, .. }
                | QueryKey::RelayAuthor { input, .. } => collect(input, sources),
                QueryKey::Union(inputs) => {
                    for input in inputs.iter() {
                        collect(input, sources);
                    }
                }
                QueryKey::Fixed(_) | QueryKey::Live(_) | QueryKey::Document { .. } => {}
            }
        }

        let mut sources = Vec::new();
        collect(&self.key, &mut sources);
        sources
    }

    /// Creates a caller-supplied fixed value query.
    pub fn fixed(value: T) -> Self
    where
        T: Send + Sync + 'static,
    {
        let key = Arc::new(QueryKey::Fixed(opaque_id()));
        let id = key_id(&key);
        let value = Arc::new(value);
        Self {
            key,
            evaluate: Arc::new(move |_| Evaluation {
                values: vec![QueryValue {
                    value: Arc::clone(&value),
                    associations: Arc::from([ValueAssociation::Fixed { input: id }]),
                }],
                sources: vec![SourceRecord::new(
                    id,
                    0,
                    SourceKind::Fixed,
                    InitialResponse::NotApplicable,
                    None,
                    None,
                    false,
                )],
                inputs: Vec::new(),
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Creates a retained caller-controlled live value query.
    pub fn live(value: Live<T>) -> Self
    where
        T: Send + Sync + 'static,
    {
        let key = Arc::new(QueryKey::Live(opaque_id()));
        let id = key_id(&key);
        Self {
            key,
            evaluate: Arc::new(move |_| {
                let changes = value.changes();
                let level = value.level();
                let revision = level.revision();
                let closed = level.is_closed();
                let current = value.clone();
                Evaluation {
                    values: vec![QueryValue {
                        value: level.value_arc(),
                        associations: Arc::from([ValueAssociation::Live {
                            input: id,
                            revision,
                        }]),
                    }],
                    sources: vec![SourceRecord::new(
                        id,
                        revision,
                        SourceKind::Live,
                        InitialResponse::NotApplicable,
                        None,
                        None,
                        closed,
                    )],
                    inputs: vec![InputDependency {
                        id,
                        changes,
                        current: Arc::new(move || {
                            let level = current.level();
                            level.revision() == revision && level.is_closed() == closed
                        }),
                    }],
                }
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Preserves zero-or-one callback output and every input association.
    pub fn filter_map<U, F>(self, callback: F) -> Query<U>
    where
        T: 'static,
        U: Send + Sync + 'static,
        F: Fn(&T) -> Option<U> + Send + Sync + 'static,
    {
        let callback = Arc::new(callback);
        let key = Arc::new(QueryKey::FilterMap {
            input: Arc::clone(&self.key),
            callback: opaque_id(),
        });
        Query {
            key,
            evaluate: Arc::new(move |environment| {
                let input = (self.evaluate)(environment);
                let values = input
                    .values
                    .iter()
                    .filter_map(|value| callback(value.value()).map(|next| value.with_value(next)))
                    .collect();
                Evaluation {
                    values,
                    sources: input.sources,
                    inputs: input.inputs,
                }
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Preserves zero-or-many callback outputs and every input association.
    pub fn flat_map<U, F, I>(self, callback: F) -> Query<U>
    where
        T: 'static,
        U: Send + Sync + 'static,
        F: Fn(&T) -> I + Send + Sync + 'static,
        I: IntoIterator<Item = U>,
    {
        let callback = Arc::new(callback);
        let key = Arc::new(QueryKey::FlatMap {
            input: Arc::clone(&self.key),
            callback: opaque_id(),
        });
        Query {
            key,
            evaluate: Arc::new(move |environment| {
                let input = (self.evaluate)(environment);
                let values = input
                    .values
                    .iter()
                    .flat_map(|value| {
                        callback(value.value())
                            .into_iter()
                            .map(|next| value.with_value(next))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                Evaluation {
                    values,
                    sources: input.sources,
                    inputs: input.inputs,
                }
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Evaluates one nested query per current input value.
    ///
    /// Each returned query retains its own captured source choices.
    pub fn query_map<U, F>(self, callback: F) -> Query<U>
    where
        T: 'static,
        U: Send + Sync + 'static,
        F: Fn(&T) -> Query<U> + Send + Sync + 'static,
    {
        let callback = Arc::new(callback);
        let key = Arc::new(QueryKey::QueryMap {
            input: Arc::clone(&self.key),
            callback: opaque_id(),
        });
        Query {
            key,
            evaluate: Arc::new(move |environment| {
                let input = (self.evaluate)(environment);
                let mut output = Evaluation {
                    values: Vec::new(),
                    sources: input.sources,
                    inputs: input.inputs,
                };
                for value in input.values {
                    let nested = callback(value.value());
                    let mut evaluated = (nested.evaluate)(environment);
                    for result in &mut evaluated.values {
                        let mut associations = value.associations().to_vec();
                        associations.extend(result.associations().iter().cloned());
                        result.associations = associations.into();
                    }
                    output.extend(evaluated);
                }
                output
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Maps one query branch's complete accepted value set to zero or one
    /// typed value. This supports protocol-level state assembly without
    /// schema registration or access to an executor.
    pub fn collect_map<U, F>(self, callback: F) -> Query<U>
    where
        T: 'static,
        U: Send + Sync + 'static,
        F: Fn(&[QueryValue<T>]) -> Option<U> + Send + Sync + 'static,
    {
        let callback = Arc::new(callback);
        let key = Arc::new(QueryKey::CollectMap {
            input: Arc::clone(&self.key),
            callback: opaque_id(),
        });
        Query {
            key,
            evaluate: Arc::new(move |environment| {
                let input = (self.evaluate)(environment);
                let associations: Arc<[ValueAssociation]> = input
                    .values
                    .iter()
                    .flat_map(|value| value.associations().iter().cloned())
                    .collect();
                let values = callback(&input.values)
                    .map(|value| QueryValue {
                        value: Arc::new(value),
                        associations,
                    })
                    .into_iter()
                    .collect();
                Evaluation {
                    values,
                    sources: input.sources,
                    inputs: input.inputs,
                }
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Concatenates typed query branches. Author constraints deduplicate keys
    /// when they consume this union; arbitrary `T` needs no equality bound.
    pub fn union(queries: impl IntoIterator<Item = Query<T>>) -> Self
    where
        T: Send + Sync + 'static,
    {
        let queries: Arc<[Query<T>]> = queries.into_iter().collect();
        let key = Arc::new(QueryKey::Union(
            queries.iter().map(|query| Arc::clone(&query.key)).collect(),
        ));
        Self {
            key,
            evaluate: Arc::new(move |environment| {
                let mut output = Evaluation::default();
                for query in queries.iter() {
                    output.extend((query.evaluate)(environment));
                }
                output
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Interprets this description through the ordinary execution owner.
    #[doc(hidden)]
    pub fn evaluate(&self, environment: &dyn EvaluationEnvironment) -> Evaluation<T> {
        (self.evaluate)(environment)
    }
}

impl Query<Event> {
    fn event_leaf(
        filters: impl IntoIterator<Item = Filter>,
        source: EventSource,
        authors: Arc<[Query<PublicKey>]>,
    ) -> Self {
        let filters: Arc<[Filter]> = filters.into_iter().collect();
        let key = Arc::new(QueryKey::Events {
            filters: Arc::clone(&filters),
            source: source.clone(),
            authors: authors
                .iter()
                .map(|author| Arc::clone(&author.key))
                .collect(),
        });
        let id = key_id(&key);
        let captured_filters = Arc::clone(&filters);
        let captured_source = source.clone();
        let captured_authors = Arc::clone(&authors);
        Self {
            key,
            evaluate: Arc::new(move |environment| {
                let mut author_values = BTreeSet::new();
                let mut sources = Vec::new();
                let mut inputs = Vec::new();
                for author in captured_authors.iter() {
                    let evaluated = (author.evaluate)(environment);
                    author_values.extend(evaluated.values.iter().map(|value| *value.value()));
                    sources.extend(evaluated.sources);
                    inputs.extend(evaluated.inputs);
                }
                if !captured_authors.is_empty() && author_values.is_empty() {
                    sources.push(SourceRecord::new(
                        id,
                        0,
                        SourceKind::Store,
                        InitialResponse::NotApplicable,
                        None,
                        None,
                        false,
                    ));
                    return Evaluation {
                        values: Vec::new(),
                        sources,
                        inputs,
                    };
                }
                let mut filters = captured_filters.to_vec();
                if !captured_authors.is_empty() {
                    for filter in &mut filters {
                        filter.authors = Some(match &filter.authors {
                            Some(existing) => {
                                existing.intersection(&author_values).copied().collect()
                            }
                            None => author_values.clone(),
                        });
                    }
                }
                if filters.is_empty()
                    || filters
                        .iter()
                        .all(|filter| filter.authors.as_ref().is_some_and(BTreeSet::is_empty))
                {
                    sources.push(SourceRecord::new(
                        id,
                        0,
                        SourceKind::Store,
                        InitialResponse::NotApplicable,
                        None,
                        None,
                        false,
                    ));
                    return Evaluation {
                        values: Vec::new(),
                        sources,
                        inputs,
                    };
                }
                let mut evaluated = environment.events(&EventRequest {
                    query: id,
                    filters: filters.into(),
                    source: captured_source.clone(),
                });
                sources.append(&mut evaluated.sources);
                inputs.append(&mut evaluated.inputs);
                Evaluation {
                    values: evaluated.values,
                    sources,
                    inputs,
                }
            }),
            event_leaf: Some((filters, source, authors)),
            marker: PhantomData,
        }
    }

    /// Creates a routed native-event query leaf.
    pub fn events(filters: impl IntoIterator<Item = Filter>) -> Self {
        Self::event_leaf(
            filters,
            EventSource::Routed(RoutedRead::default()),
            Arc::from([]),
        )
    }

    /// Creates an explicit inclusive-source native-event query leaf.
    pub fn from(
        filters: impl IntoIterator<Item = Filter>,
        relays: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        Self::event_leaf(
            filters,
            EventSource::From(relays.into_iter().collect()),
            Arc::from([]),
        )
    }

    /// Creates an explicit occurrence-qualified native-event query leaf.
    pub fn only_from(
        filters: impl IntoIterator<Item = Filter>,
        relays: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        Self::event_leaf(
            filters,
            EventSource::OnlyFrom(relays.into_iter().collect()),
            Arc::from([]),
        )
    }

    /// Creates a routed query with extra event-reference context.
    pub fn routed_with_event_references(
        filters: impl IntoIterator<Item = Filter>,
        references: impl IntoIterator<Item = Nip19Event>,
    ) -> Self {
        Self::event_leaf(
            filters,
            EventSource::Routed(RoutedRead::with_event_references(references)),
            Arc::from([]),
        )
    }

    /// Applies a union of direct or query-produced author keys to this leaf.
    ///
    /// Keys are deduplicated. If every branch is empty, no event/store/relay
    /// request is opened, so an empty constraint never becomes unrestricted.
    pub fn authors(self, authors: impl IntoIterator<Item = Query<PublicKey>>) -> Self {
        let (_, source, _) = self
            .event_leaf
            .as_ref()
            .expect("authors can only be applied to an event leaf");
        let filters = self.event_leaf.as_ref().expect("event leaf").0.clone();
        Self::event_leaf(
            filters.iter().cloned(),
            source.clone(),
            authors.into_iter().collect(),
        )
    }

    /// Requires accepted event authorship to equal the relay's current public
    /// NIP-11 `self` key while preserving both event and document associations.
    pub fn authored_by_relay_document(self, relay: RelayUrl) -> Self {
        let input_key = Arc::clone(&self.key);
        let key = Arc::new(QueryKey::RelayAuthor {
            input: Arc::clone(&input_key),
            relay: relay.clone(),
        });
        let input = self;
        let document_relay = relay;
        Self {
            key,
            evaluate: Arc::new(move |environment| {
                let mut events = (input.evaluate)(environment);
                let mut document = environment.document(input.id(), &document_relay);
                let self_key = document
                    .values
                    .first()
                    .and_then(|value| value.value().self_key());
                events
                    .values
                    .retain(|value| self_key.is_some_and(|key| value.value().pubkey == key));
                for event in &mut events.values {
                    for value in &document.values {
                        let mut associations = event.associations().to_vec();
                        associations.extend(value.associations().iter().cloned());
                        event.associations = associations.into();
                    }
                }
                events.sources.append(&mut document.sources);
                events.inputs.append(&mut document.inputs);
                events
            }),
            event_leaf: None,
            marker: PhantomData,
        }
    }

    /// Returns the native filters when this query is an event leaf.
    pub fn filters(&self) -> Option<&[Filter]> {
        self.event_leaf.as_ref().map(|leaf| leaf.0.as_ref())
    }

    /// Returns the captured source when this query is an event leaf.
    pub fn source(&self) -> Option<&EventSource> {
        self.event_leaf.as_ref().map(|leaf| &leaf.1)
    }
}

impl Query<RelayDocument> {
    /// Reads one retained relay document through the ordinary query executor.
    pub fn relay_document(relay: RelayUrl) -> Self {
        let key = Arc::new(QueryKey::Document {
            relay: relay.clone(),
        });
        let id = key_id(&key);
        Self {
            key,
            evaluate: Arc::new(move |environment| environment.document(id, &relay)),
            event_leaf: None,
            marker: PhantomData,
        }
    }
}
