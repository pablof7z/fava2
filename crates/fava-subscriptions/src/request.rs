//! What to subscribe to: live filters, requests, the options a subscription is
//! admitted with, and the keys that let equal requests share one subscription.

use std::collections::{BTreeMap, BTreeSet};

use fava_events::Source;
use fava_live::{Input, Live};
use nostr::nips::nip19::Nip19Event;
use nostr::prelude::{EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag};

/// A filter whose set fields may follow live sets.
///
/// A live field replaces the filter's own value for that field. A live set
/// that is empty makes the filter match nothing.
#[derive(Clone)]
pub struct LiveFilter {
    pub(crate) filter: Filter,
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
pub(crate) struct AppliedRequest {
    pub(crate) filters: Vec<Filter>,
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
    pub(crate) filters: Vec<LiveFilter>,
    pub(crate) event_references: BTreeSet<Nip19Event>,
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

    pub(crate) fn inputs(&self) -> Vec<Input> {
        self.filters.iter().flat_map(LiveFilter::inputs).collect()
    }

    pub(crate) fn revisions(&self) -> Vec<u64> {
        let mut revisions = Vec::new();
        for filter in &self.filters {
            filter.revisions(&mut revisions);
        }
        revisions
    }

    pub(crate) fn current(&self) -> AppliedRequest {
        let filters = self
            .filters
            .iter()
            .filter_map(LiveFilter::current)
            .collect();
        AppliedRequest { filters }
    }

    pub(crate) fn key(&self, options: &SubscribeOptions) -> RequestKey {
        RequestKey {
            filters: self.filters.iter().map(LiveFilter::key).collect(),
            event_references: self.event_references.clone(),
            options: options.clone(),
        }
    }

    pub(crate) fn same_live_inputs(&self, other: &Request) -> bool {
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
pub(crate) struct RequestKey {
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
