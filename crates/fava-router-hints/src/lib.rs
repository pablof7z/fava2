//! Relay hints plus factual occurrences of explicitly referenced events.
use std::collections::BTreeSet;

use fava_events::RelayUrl;
use fava_queries::{Query, QueryResult};
use fava_routing::{
    ContributionMode, DestinationProposal, DestinationReason, RouteContribution, RouteRequest,
    Router,
};
use nostr::prelude::{Event, EventId, Filter};

/// Router that combines configured relay hints with event-reference evidence.
pub struct RelayHints(BTreeSet<RelayUrl>);
impl RelayHints {
    /// Normalizes configured relay hints.
    ///
    /// # Arguments
    ///
    /// * `relays` - application-supplied hints to combine with factual hints
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self(relays.into_iter().collect())
    }
}
impl Router for RelayHints {
    type Input = Event;

    /// Declares local occurrence reads for explicitly referenced event ids.
    fn reads(&self, request: &RouteRequest) -> Vec<Query<Event>> {
        match request {
            RouteRequest::Read(read) => read
                .filters()
                .iter()
                .filter_map(|filter| filter.ids.as_ref())
                .map(|ids| Query::from([Filter::new().ids(ids.clone())], []))
                .collect(),
            RouteRequest::Publication(publication) => publication
                .tags()
                .iter()
                .filter_map(|tag| {
                    let values = tag.as_slice();
                    (values.first().is_some_and(|name| name == "e"))
                        .then(|| values.get(1))
                        .flatten()
                        .and_then(|id| EventId::parse(id).ok())
                })
                .map(|id| Query::from([Filter::new().id(id)], []))
                .collect(),
        }
    }
    /// Combines configured, tag, and observed-occurrence relay hints for reads.
    fn choose(&self, request: &RouteRequest, reads: &[QueryResult<Event>]) -> RouteContribution {
        let destinations: BTreeSet<_> = self
            .0
            .iter()
            .cloned()
            .chain(
                request
                    .as_read()
                    .into_iter()
                    .flat_map(|read| read.event_references())
                    .flat_map(|reference| reference.relays.iter().cloned()),
            )
            .chain(
                reads
                    .iter()
                    .flat_map(QueryResult::values)
                    .flat_map(|value| value.associations())
                    .filter_map(|association| association.accepted_record())
                    .flat_map(|record| record.occurrences().iter().cloned()),
            )
            .map(|relay| DestinationProposal::new(relay, DestinationReason::Hint))
            .collect();
        let publication_hints = request
            .as_publication()
            .into_iter()
            .flat_map(|publication| {
                publication.tags().iter().filter_map(|tag| {
                    let values = tag.as_slice();
                    matches!(values.first().map(String::as_str), Some("e" | "a"))
                        .then(|| values.get(2))
                        .flatten()
                        .and_then(|relay| RelayUrl::parse(relay).ok())
                })
            });
        let proposals: Vec<_> = destinations
            .into_iter()
            .chain(
                publication_hints
                    .map(|relay| DestinationProposal::new(relay, DestinationReason::Hint)),
            )
            .collect();
        if proposals.is_empty() {
            RouteContribution::no_applicable_relay(ContributionMode::Ordinary)
        } else {
            RouteContribution::ordinary(proposals)
        }
    }
}
