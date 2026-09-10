//! Pure typed relay-route declaration, calculation, and composition.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_events::RelayUrl;
use fava_live::Live;
use fava_queries::{
    ErasedValue, EventSource, Query, QueryId, QueryResult, RoutedRead, SourceRecord,
    ValueAssociation,
};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{Filter, Kind, PublicKey, Tags};

/// Immutable inputs for one read or publication route calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteRequest {
    /// A routed event read with its complete filters and captured reference hints.
    Read(ReadRouteRequest),
    /// An implicit publication with the immutable facts available to policy.
    Publication(PublicationRouteRequest),
}

impl RouteRequest {
    /// Creates one read request from the query leaf's immutable routing input.
    pub fn read(filters: impl IntoIterator<Item = Filter>, routed: &RoutedRead) -> Self {
        Self::Read(ReadRouteRequest {
            filters: filters.into_iter().collect(),
            event_references: routed.event_references().iter().cloned().collect(),
        })
    }

    /// Creates one publication request.
    pub fn publication(
        author: PublicKey,
        kind: Kind,
        tags: Tags,
        recipients: impl IntoIterator<Item = PublicKey>,
    ) -> Self {
        Self::Publication(PublicationRouteRequest {
            author,
            kind,
            tags,
            recipients: recipients.into_iter().collect(),
        })
    }

    pub fn as_read(&self) -> Option<&ReadRouteRequest> {
        match self {
            Self::Read(read) => Some(read),
            Self::Publication(_) => None,
        }
    }

    pub fn as_publication(&self) -> Option<&PublicationRouteRequest> {
        match self {
            Self::Read(_) => None,
            Self::Publication(publication) => Some(publication),
        }
    }

    fn portions(&self) -> Vec<Self> {
        match self {
            Self::Publication(_) => vec![self.clone()],
            Self::Read(read) if read.filters.is_empty() => vec![self.clone()],
            Self::Read(read) => read
                .filters
                .iter()
                .flat_map(|filter| {
                    if filter.limit.is_none()
                        && let Some(authors) = &filter.authors
                        && authors.len() > 1
                    {
                        return authors
                            .iter()
                            .map(|author| {
                                let mut filter = filter.clone();
                                filter.authors = Some(BTreeSet::from([*author]));
                                Self::Read(ReadRouteRequest {
                                    filters: Arc::from([filter]),
                                    event_references: Arc::clone(&read.event_references),
                                })
                            })
                            .collect::<Vec<_>>();
                    }
                    vec![Self::Read(ReadRouteRequest {
                        filters: Arc::from([filter.clone()]),
                        event_references: Arc::clone(&read.event_references),
                    })]
                })
                .collect(),
        }
    }
}

/// Immutable inputs specific to a routed read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRouteRequest {
    filters: Arc<[Filter]>,
    event_references: Arc<[Nip19Event]>,
}

impl ReadRouteRequest {
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    pub fn event_references(&self) -> &[Nip19Event] {
        &self.event_references
    }
}

/// Immutable inputs specific to an implicit publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationRouteRequest {
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    recipients: BTreeSet<PublicKey>,
}

impl PublicationRouteRequest {
    pub fn author(&self) -> PublicKey {
        self.author
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn tags(&self) -> &Tags {
        &self.tags
    }

    pub fn recipients(&self) -> &BTreeSet<PublicKey> {
        &self.recipients
    }
}

/// Pure router contract using ordinary typed queries and ordered result slots.
pub trait Router: Send + Sync + 'static {
    type Input: Send + Sync + 'static;

    /// Declares ordered supporting queries for this request.
    ///
    /// The default declares no supporting queries, so [`Self::choose`] receives
    /// an empty result slice for both read and publication requests.
    fn reads(&self, request: &RouteRequest) -> Vec<Query<Self::Input>> {
        let _ = request;
        Vec::new()
    }

    fn choose(
        &self,
        request: &RouteRequest,
        results: &[QueryResult<Self::Input>],
    ) -> RouteContribution;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouterId(u64);

impl RouterId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteId(u64);

impl RouteId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteRevision(u64);

impl RouteRevision {
    pub const fn initial() -> Self {
        Self(0)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// Why a router proposed a relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DestinationReason {
    Explicit,
    App,
    Outbox,
    Hint,
    Fallback,
}

/// One relay proposed by a contributor before request-wide selection.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DestinationProposal {
    relay: RelayUrl,
    reason: DestinationReason,
}

impl DestinationProposal {
    pub fn new(relay: RelayUrl, reason: DestinationReason) -> Self {
        Self { relay, reason }
    }

    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }

    pub fn reason(&self) -> DestinationReason {
        self.reason
    }
}

/// Full contributor attribution retained on a selected destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DestinationAttribution {
    router: RouterId,
    reason: DestinationReason,
}

impl DestinationAttribution {
    pub fn router(&self) -> RouterId {
        self.router
    }

    pub fn reason(&self) -> DestinationReason {
        self.reason
    }
}

/// One request-wide selected destination with merged attribution.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectedDestination {
    relay: RelayUrl,
    filters: Arc<[Filter]>,
    modes: BTreeSet<ContributionMode>,
    attributions: BTreeSet<DestinationAttribution>,
}

impl SelectedDestination {
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }

    /// Exact read filters assigned to this relay. Publications have none.
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    pub fn modes(&self) -> &BTreeSet<ContributionMode> {
        &self.modes
    }

    pub fn attributions(&self) -> &BTreeSet<DestinationAttribution> {
        &self.attributions
    }

    pub fn reasons(&self) -> BTreeSet<DestinationReason> {
        self.attributions
            .iter()
            .map(DestinationAttribution::reason)
            .collect()
    }

    #[doc(hidden)]
    pub fn merge_attributions(&mut self, other: &Self) {
        debug_assert_eq!(self.relay, other.relay);
        debug_assert_eq!(self.filters, other.filters);
        self.modes.extend(other.modes.iter().copied());
        self.attributions.extend(other.attributions.iter().copied());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContributionMode {
    Ordinary,
    Fallback,
}

/// Factual interpretation reported alongside a router's proposals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContributionOutcome {
    Proposed,
    NoApplicableRelay,
    NotSeenInResponses,
    Failed,
    Unresolved,
}

/// One router's proposal, retained separately from actual selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteContribution {
    mode: ContributionMode,
    outcome: ContributionOutcome,
    proposals: Arc<[DestinationProposal]>,
}

impl RouteContribution {
    pub fn ordinary(proposals: impl IntoIterator<Item = DestinationProposal>) -> Self {
        Self::proposed(ContributionMode::Ordinary, proposals)
    }

    pub fn fallback(proposals: impl IntoIterator<Item = DestinationProposal>) -> Self {
        Self::proposed(ContributionMode::Fallback, proposals)
    }

    fn proposed(
        mode: ContributionMode,
        proposals: impl IntoIterator<Item = DestinationProposal>,
    ) -> Self {
        let proposals: Arc<[_]> = proposals.into_iter().collect();
        Self {
            mode,
            outcome: if proposals.is_empty() {
                ContributionOutcome::Unresolved
            } else {
                ContributionOutcome::Proposed
            },
            proposals,
        }
    }

    pub fn no_applicable_relay(mode: ContributionMode) -> Self {
        Self::without_proposals(mode, ContributionOutcome::NoApplicableRelay)
    }

    pub fn not_seen_in_responses(mode: ContributionMode) -> Self {
        Self::without_proposals(mode, ContributionOutcome::NotSeenInResponses)
    }

    pub fn unresolved(mode: ContributionMode) -> Self {
        Self::without_proposals(mode, ContributionOutcome::Unresolved)
    }

    pub fn failed(mode: ContributionMode) -> Self {
        Self::without_proposals(mode, ContributionOutcome::Failed)
    }

    fn without_proposals(mode: ContributionMode, outcome: ContributionOutcome) -> Self {
        Self {
            mode,
            outcome,
            proposals: Arc::from([]),
        }
    }

    pub fn mode(&self) -> ContributionMode {
        self.mode
    }

    pub fn outcome(&self) -> ContributionOutcome {
        self.outcome
    }

    pub fn proposals(&self) -> &[DestinationProposal] {
        &self.proposals
    }
}

/// Inspectable facts from one ordered supporting-result slot. Arbitrary typed
/// values stay private; their source and accepted-record associations do not.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteInputState {
    query: QueryId,
    sources: Arc<[SourceRecord]>,
    associations: Arc<[ValueAssociation]>,
}

impl RouteInputState {
    fn from_result<T>(query: QueryId, result: &QueryResult<T>) -> Self {
        Self {
            query,
            sources: result.sources().into(),
            associations: result
                .values()
                .iter()
                .flat_map(|value| value.associations().iter().cloned())
                .collect(),
        }
    }

    pub fn query(&self) -> QueryId {
        self.query
    }

    pub fn sources(&self) -> &[SourceRecord] {
        &self.sources
    }

    pub fn associations(&self) -> &[ValueAssociation] {
        &self.associations
    }
}

/// One attributed router calculation and its ordered factual inputs.
#[derive(Debug, Clone, PartialEq)]
pub struct RouterState {
    id: RouterId,
    request: RouteRequest,
    inputs: Arc<[RouteInputState]>,
    contribution: RouteContribution,
}

impl RouterState {
    pub fn new(
        id: RouterId,
        request: RouteRequest,
        inputs: impl IntoIterator<Item = RouteInputState>,
        contribution: RouteContribution,
    ) -> Self {
        Self {
            id,
            request,
            inputs: inputs.into_iter().collect(),
            contribution,
        }
    }

    pub fn id(&self) -> RouterId {
        self.id
    }

    /// The exact read portion, or publication request, calculated by this state.
    pub fn request(&self) -> &RouteRequest {
        &self.request
    }

    pub fn inputs(&self) -> &[RouteInputState] {
        &self.inputs
    }

    pub fn contribution(&self) -> &RouteContribution {
        &self.contribution
    }
}

/// Pure request-wide composition with no completion verdict.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteSelection {
    routers: Arc<[RouterState]>,
    destinations: Arc<[SelectedDestination]>,
}

impl RouteSelection {
    pub fn routers(&self) -> &[RouterState] {
        &self.routers
    }

    pub fn destinations(&self) -> &[SelectedDestination] {
        &self.destinations
    }
}

/// Maximum retained route candidates selected for one routed read portion.
pub const MAX_SELECTED_RELAYS_PER_READ_PORTION: usize = 2;

/// Selects independently per read portion, waits for relevant ordinary
/// discovery, and merges equal assignments without losing attribution.
pub fn compose(routers: impl IntoIterator<Item = RouterState>) -> RouteSelection {
    let routers: Vec<_> = routers.into_iter().collect();
    let mut portions: Vec<(&RouteRequest, Vec<&RouterState>)> = Vec::new();
    for router in &routers {
        if let Some((_, states)) = portions
            .iter_mut()
            .find(|(request, _)| *request == &router.request)
        {
            states.push(router);
        } else {
            portions.push((&router.request, vec![router]));
        }
    }
    let mut destinations = Vec::new();
    for (request, states) in portions {
        let has_ordinary = states.iter().any(|router| {
            router.contribution.mode == ContributionMode::Ordinary
                && !router.contribution.proposals.is_empty()
        });
        let ordinary_blocked = request.as_read().is_some()
            && states.iter().any(|router| {
                router.contribution.mode == ContributionMode::Ordinary
                    && matches!(
                        router.contribution.outcome,
                        ContributionOutcome::Unresolved | ContributionOutcome::Failed
                    )
            });
        let selected_mode = if has_ordinary {
            Some(ContributionMode::Ordinary)
        } else if ordinary_blocked {
            None
        } else {
            Some(ContributionMode::Fallback)
        };
        let Some(selected_mode) = selected_mode else {
            continue;
        };
        let selected = states
            .into_iter()
            .filter(|router| router.contribution.mode == selected_mode)
            .flat_map(|router| {
                router
                    .contribution
                    .proposals
                    .iter()
                    .map(move |proposal| (router.id, proposal))
            })
            .fold(BTreeMap::new(), |mut selected, (router, proposal)| {
                selected
                    .entry(proposal.relay.clone())
                    .or_insert_with(BTreeSet::new)
                    .insert(DestinationAttribution {
                        router,
                        reason: proposal.reason,
                    });
                selected
            });
        let limit = request
            .as_read()
            .map(|_| MAX_SELECTED_RELAYS_PER_READ_PORTION)
            .unwrap_or(usize::MAX);
        destinations.extend(
            selected
                .into_iter()
                .take(limit)
                .map(|(relay, attributions)| SelectedDestination {
                    relay,
                    filters: request
                        .as_read()
                        .map(|read| Arc::clone(&read.filters))
                        .unwrap_or_else(|| Arc::from([])),
                    modes: BTreeSet::from([selected_mode]),
                    attributions,
                }),
        );
    }
    RouteSelection {
        routers: routers.into(),
        destinations: destinations.into(),
    }
}

/// Current retained supporting acquisition, distinct from publication policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportingWork {
    Pending,
    Observed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteFailure {
    RoutedSupport { router: RouterId, query: QueryId },
    SupportRead { router: RouterId, query: QueryId },
    OwnerClosed,
}

/// Complete current retained route level. Subscriptions owns mutation and
/// revision assignment; routing owns this value vocabulary.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteState {
    id: RouteId,
    revision: RouteRevision,
    selection: RouteSelection,
    supporting_work: SupportingWork,
    failure: Option<RouteFailure>,
}

impl RouteState {
    #[doc(hidden)]
    pub fn new(id: RouteId, selection: RouteSelection, supporting_work: SupportingWork) -> Self {
        Self {
            id,
            revision: RouteRevision::initial(),
            selection,
            supporting_work,
            failure: None,
        }
    }

    #[doc(hidden)]
    pub fn failed(id: RouteId, failure: RouteFailure) -> Self {
        Self {
            id,
            revision: RouteRevision::initial(),
            selection: compose([]),
            supporting_work: SupportingWork::Observed,
            failure: Some(failure),
        }
    }

    #[doc(hidden)]
    pub fn with_revision(mut self, revision: RouteRevision) -> Self {
        self.revision = revision;
        self
    }

    pub fn id(&self) -> RouteId {
        self.id
    }

    pub fn revision(&self) -> RouteRevision {
        self.revision
    }

    pub fn selection(&self) -> &RouteSelection {
        &self.selection
    }

    pub fn routers(&self) -> &[RouterState] {
        self.selection.routers()
    }

    pub fn destinations(&self) -> &[SelectedDestination] {
        self.selection.destinations()
    }

    pub fn supporting_work(&self) -> SupportingWork {
        self.supporting_work
    }

    pub fn failure(&self) -> Option<&RouteFailure> {
        self.failure.as_ref()
    }
}

/// A retained, read-only view of one route execution.
///
/// Subscriptions owns execution, replacement, and closure. Every clone and
/// every [`Self::live`] cursor observes this exact retained route identity.
#[derive(Clone)]
pub struct Route {
    view: Live<RouteState>,
}

impl Route {
    /// Returns the complete current route level.
    pub fn snapshot(&self) -> Arc<RouteState> {
        self.view.snapshot()
    }

    /// Creates an independent observation cursor for this retained route.
    pub fn live(&self) -> Live<RouteState> {
        self.view.clone()
    }

    /// Wraps the live view owned by the route executor.
    #[doc(hidden)]
    pub fn from_live(view: Live<RouteState>) -> Self {
        Self { view }
    }
}

trait ErasedRouter: Send + Sync {
    fn reads(&self, request: &RouteRequest) -> Vec<SupportingQuery>;
    fn choose(
        &self,
        id: RouterId,
        request: &RouteRequest,
        queries: &[SupportingQuery],
        results: &[QueryResult<ErasedValue>],
    ) -> RouterState;
}

struct TypedRouter<R>(R);

impl<R: Router> ErasedRouter for TypedRouter<R> {
    fn reads(&self, request: &RouteRequest) -> Vec<SupportingQuery> {
        self.0
            .reads(request)
            .into_iter()
            .map(SupportingQuery::new)
            .collect()
    }

    fn choose(
        &self,
        id: RouterId,
        request: &RouteRequest,
        queries: &[SupportingQuery],
        results: &[QueryResult<ErasedValue>],
    ) -> RouterState {
        assert_eq!(
            queries.len(),
            results.len(),
            "every declared query has one result slot"
        );
        let typed = results
            .iter()
            .map(|result| {
                result
                    .downcast::<R::Input>()
                    .expect("router input matches its associated type")
            })
            .collect::<Vec<_>>();
        let inputs = queries
            .iter()
            .zip(typed.iter())
            .map(|(query, result)| RouteInputState::from_result(query.id, result));
        RouterState::new(id, request.clone(), inputs, self.0.choose(request, &typed))
    }
}

/// One heterogeneously typed configured router.
#[derive(Clone)]
pub struct RouterEntry(Arc<dyn ErasedRouter>);

impl RouterEntry {
    pub fn new<R: Router>(router: R) -> Self {
        Self(Arc::new(TypedRouter(router)))
    }
}

/// Ordered heterogeneous router configuration.
#[derive(Clone, Default)]
pub struct Routers(Arc<[RouterEntry]>);

impl Routers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with<R: Router>(self, router: R) -> Self {
        let mut routers = self.0.to_vec();
        routers.push(RouterEntry::new(router));
        Self(routers.into())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[doc(hidden)]
    pub fn declare(&self, request: &RouteRequest) -> Vec<RouterDeclaration> {
        self.0
            .iter()
            .cloned()
            .enumerate()
            .flat_map(|(index, router)| {
                request.portions().into_iter().map(move |request| {
                    let queries = router.0.reads(&request).into();
                    RouterDeclaration {
                        id: RouterId::new(index as u64),
                        request,
                        queries,
                        router: router.clone(),
                    }
                })
            })
            .collect()
    }
}

impl FromIterator<RouterEntry> for Routers {
    fn from_iter<T: IntoIterator<Item = RouterEntry>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl<const N: usize> From<[RouterEntry; N]> for Routers {
    fn from(entries: [RouterEntry; N]) -> Self {
        entries.into_iter().collect()
    }
}

/// One privately erased supporting query.
#[doc(hidden)]
#[derive(Clone)]
pub struct SupportingQuery {
    id: QueryId,
    query: Query<ErasedValue>,
    declared_event_sources: Arc<[EventSource]>,
}

impl SupportingQuery {
    fn new<T: Send + Sync + 'static>(query: Query<T>) -> Self {
        let id = query.id();
        let declared_event_sources = query.declared_event_sources().into();
        Self {
            id,
            query: query.erase(),
            declared_event_sources,
        }
    }

    pub fn id(&self) -> QueryId {
        self.id
    }

    pub fn query(&self) -> &Query<ErasedValue> {
        &self.query
    }

    pub fn declares_routed_source(&self) -> bool {
        self.declared_event_sources
            .iter()
            .any(|source| matches!(source, EventSource::Routed(_)))
    }
}

/// One router declaration retained by subscriptions with ordered queries.
#[doc(hidden)]
#[derive(Clone)]
pub struct RouterDeclaration {
    id: RouterId,
    request: RouteRequest,
    router: RouterEntry,
    queries: Arc<[SupportingQuery]>,
}

impl RouterDeclaration {
    pub fn id(&self) -> RouterId {
        self.id
    }

    pub fn queries(&self) -> &[SupportingQuery] {
        &self.queries
    }

    pub fn request(&self) -> &RouteRequest {
        &self.request
    }

    pub fn calculate(&self, results: &[QueryResult<ErasedValue>]) -> RouterState {
        self.router
            .0
            .choose(self.id, &self.request, &self.queries, results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::Keys;

    fn relay(url: &str) -> RelayUrl {
        RelayUrl::parse(url).unwrap()
    }

    struct Typed;
    impl Router for Typed {
        type Input = String;

        fn reads(&self, _: &RouteRequest) -> Vec<Query<Self::Input>> {
            vec![Query::fixed("first".into()), Query::fixed("second".into())]
        }

        fn choose(
            &self,
            _: &RouteRequest,
            results: &[QueryResult<Self::Input>],
        ) -> RouteContribution {
            assert_eq!(results.len(), 2);
            RouteContribution::ordinary([])
        }
    }

    struct Empty;
    impl Router for Empty {
        type Input = String;

        fn choose(
            &self,
            _: &RouteRequest,
            results: &[QueryResult<Self::Input>],
        ) -> RouteContribution {
            assert!(results.is_empty());
            RouteContribution::ordinary([])
        }
    }

    #[test]
    fn declaration_and_calculation_are_pure_typed_and_ordered() {
        let request = RouteRequest::read([], &RoutedRead::default());
        let typed = Typed;
        let declared = typed.reads(&request);
        assert_eq!(declared.len(), 2);
        typed.choose(&request, &[QueryResult::default(), QueryResult::default()]);
        Empty.choose(&request, &[]);

        let configured = Routers::from([RouterEntry::new(Typed), RouterEntry::new(Empty)]);
        assert_eq!(configured.len(), 2);
        assert_eq!(configured.declare(&request)[0].queries().len(), 2);
    }

    #[test]
    fn composition_keeps_suppressed_fallback_and_merges_full_attribution() {
        let shared = relay("wss://shared.example");
        let fallback = relay("wss://fallback.example");
        let request = RouteRequest::read([Filter::new()], &RoutedRead::default());
        let first = RouterState::new(
            RouterId::new(0),
            request.clone(),
            [],
            RouteContribution::ordinary([DestinationProposal::new(
                shared.clone(),
                DestinationReason::App,
            )]),
        );
        let second = RouterState::new(
            RouterId::new(1),
            request.clone(),
            [],
            RouteContribution::ordinary([DestinationProposal::new(
                shared.clone(),
                DestinationReason::Hint,
            )]),
        );
        let fallback_state = RouterState::new(
            RouterId::new(2),
            request,
            [],
            RouteContribution::fallback([DestinationProposal::new(
                fallback.clone(),
                DestinationReason::Fallback,
            )]),
        );
        let selection = compose([first, second, fallback_state]);
        assert_eq!(selection.destinations().len(), 1);
        assert_eq!(selection.destinations()[0].relay(), &shared);
        assert_eq!(selection.destinations()[0].attributions().len(), 2);
        assert_eq!(
            selection.routers()[2].contribution().proposals()[0].relay(),
            &fallback
        );
    }

    #[test]
    fn empty_contributions_are_unresolved_without_losing_priority_class() {
        let ordinary = RouteContribution::ordinary([]);
        assert_eq!(ordinary.mode(), ContributionMode::Ordinary);
        assert_eq!(ordinary.outcome(), ContributionOutcome::Unresolved);
        assert!(ordinary.proposals().is_empty());

        let fallback = RouteContribution::fallback([]);
        assert_eq!(fallback.mode(), ContributionMode::Fallback);
        assert_eq!(fallback.outcome(), ContributionOutcome::Unresolved);
        assert!(fallback.proposals().is_empty());
    }

    #[test]
    fn every_empty_outcome_preserves_fallback_priority() {
        for (contribution, outcome) in [
            (
                RouteContribution::no_applicable_relay(ContributionMode::Fallback),
                ContributionOutcome::NoApplicableRelay,
            ),
            (
                RouteContribution::not_seen_in_responses(ContributionMode::Fallback),
                ContributionOutcome::NotSeenInResponses,
            ),
            (
                RouteContribution::unresolved(ContributionMode::Fallback),
                ContributionOutcome::Unresolved,
            ),
        ] {
            assert_eq!(contribution.mode(), ContributionMode::Fallback);
            assert_eq!(contribution.outcome(), outcome);
            assert!(contribution.proposals().is_empty());
        }
    }

    #[test]
    fn declarations_split_only_unlimited_multi_author_filters() {
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let unlimited = Filter::new().authors([alice, bob]);
        let limited = Filter::new().authors([alice, bob]).limit(5);
        let request = RouteRequest::read([unlimited, limited.clone()], &RoutedRead::default());
        let declarations = Routers::new().with(Empty).declare(&request);

        assert_eq!(declarations.len(), 3);
        let filters: Vec<_> = declarations
            .iter()
            .map(|declaration| declaration.request().as_read().unwrap().filters()[0].clone())
            .collect();
        assert!(filters.contains(&Filter::new().author(alice)));
        assert!(filters.contains(&Filter::new().author(bob)));
        assert!(filters.contains(&limited));
    }

    #[test]
    fn composition_selects_and_bounds_each_read_portion_independently() {
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let alice_request =
            RouteRequest::read([Filter::new().author(alice)], &RoutedRead::default());
        let bob_request = RouteRequest::read([Filter::new().author(bob)], &RoutedRead::default());
        let relay_a = relay("wss://a.example");
        let relay_b = relay("wss://b.example");
        let relay_c = relay("wss://c.example");
        let fallback = relay("wss://fallback.example");

        let selection = compose([
            RouterState::new(
                RouterId::new(0),
                alice_request.clone(),
                [],
                RouteContribution::ordinary([
                    DestinationProposal::new(relay_c, DestinationReason::Outbox),
                    DestinationProposal::new(relay_a.clone(), DestinationReason::Outbox),
                    DestinationProposal::new(relay_b.clone(), DestinationReason::Outbox),
                ]),
            ),
            RouterState::new(
                RouterId::new(0),
                bob_request.clone(),
                [],
                RouteContribution::unresolved(ContributionMode::Ordinary),
            ),
            RouterState::new(
                RouterId::new(1),
                alice_request,
                [],
                RouteContribution::fallback([DestinationProposal::new(
                    fallback.clone(),
                    DestinationReason::Fallback,
                )]),
            ),
            RouterState::new(
                RouterId::new(1),
                bob_request,
                [],
                RouteContribution::fallback([DestinationProposal::new(
                    fallback,
                    DestinationReason::Fallback,
                )]),
            ),
        ]);

        assert_eq!(selection.destinations().len(), 2);
        assert_eq!(selection.destinations()[0].relay(), &relay_a);
        assert_eq!(selection.destinations()[1].relay(), &relay_b);
        assert!(
            selection
                .destinations()
                .iter()
                .all(|destination| destination.filters()[0].authors.as_ref()
                    == Some(&BTreeSet::from([alice])))
        );
    }

    #[test]
    fn publication_fallback_remains_available_while_ordinary_discovery_is_unresolved() {
        let request = RouteRequest::publication(
            Keys::generate().public_key(),
            Kind::TextNote,
            Tags::default(),
            [],
        );
        let fallback = relay("wss://fallback.example");
        let selection = compose([
            RouterState::new(
                RouterId::new(0),
                request.clone(),
                [],
                RouteContribution::unresolved(ContributionMode::Ordinary),
            ),
            RouterState::new(
                RouterId::new(1),
                request,
                [],
                RouteContribution::fallback([DestinationProposal::new(
                    fallback.clone(),
                    DestinationReason::Fallback,
                )]),
            ),
        ]);

        assert_eq!(selection.destinations().len(), 1);
        assert_eq!(selection.destinations()[0].relay(), &fallback);
        assert!(selection.destinations()[0].filters().is_empty());
    }
}
