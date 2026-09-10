//! NIP-65 outbox routing through ordinary explicit-source supporting queries.

use std::collections::BTreeSet;

use fava_events::RelayUrl;
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, QueryResult, SourceKind};
use fava_routing::{
    DestinationProposal, DestinationReason, RouteContribution, RouteRequest, Router,
};
use nostr::nips::nip65::extract_relay_list;
use nostr::prelude::{Event, Filter, Kind, PublicKey};

/// NIP-65 router backed by explicit relay-list indexers.
pub struct Outbox {
    indexers: BTreeSet<RelayUrl>,
}

impl Outbox {
    pub fn new(indexers: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self {
            indexers: indexers.into_iter().collect(),
        }
    }

    pub fn indexers(&self) -> &BTreeSet<RelayUrl> {
        &self.indexers
    }

    fn subjects(request: &RouteRequest) -> Vec<(PublicKey, bool)> {
        match request {
            RouteRequest::Read(read) => read
                .filters()
                .iter()
                .flat_map(|filter| filter.authors.iter().flatten().copied())
                .map(|author| (author, true))
                .collect(),
            RouteRequest::Publication(publication) => std::iter::once((publication.author(), true))
                .chain(
                    publication
                        .recipients()
                        .iter()
                        .copied()
                        .map(|recipient| (recipient, false)),
                )
                .collect(),
        }
    }
}

impl Router for Outbox {
    type Input = Event;

    fn reads(&self, request: &RouteRequest) -> Vec<Query<Event>> {
        Self::subjects(request)
            .into_iter()
            .map(|(author, _)| {
                Query::from(
                    [Filter::new().kind(Kind::RelayList).author(author)],
                    self.indexers.clone(),
                )
            })
            .collect()
    }

    fn choose(&self, request: &RouteRequest, results: &[QueryResult<Event>]) -> RouteContribution {
        let subjects = Self::subjects(request);
        if subjects.is_empty() {
            return RouteContribution::no_applicable_relay(
                fava_routing::ContributionMode::Ordinary,
            );
        }
        let mut proposals = BTreeSet::new();
        let mut accepted_list = false;
        let mut relay_source = false;
        let mut every_relay_response_succeeded = true;
        let mut failed_without_list = false;
        let mut unresolved_without_list = false;

        for ((_, write), result) in subjects.iter().zip(results) {
            let result_has_list = !result.values().is_empty();
            for value in result.values() {
                accepted_list = true;
                proposals.extend(
                    extract_relay_list(value.value())
                        .filter(|(_, direction)| {
                            direction.is_none_or(|direction| {
                                if *write {
                                    direction.is_write()
                                } else {
                                    direction.is_read()
                                }
                            })
                        })
                        .map(|(relay, _)| {
                            DestinationProposal::new(relay, DestinationReason::Outbox)
                        }),
                );
            }
            for source in result
                .sources()
                .iter()
                .filter(|source| matches!(source.kind(), SourceKind::Relay { .. }))
            {
                relay_source = true;
                let succeeded = matches!(
                    source.initial_response(),
                    InitialResponse::Processed {
                        outcome: InitialResponseOutcome::Succeeded,
                        ..
                    }
                );
                every_relay_response_succeeded &= succeeded;
                if !result_has_list {
                    failed_without_list |= source.failure().is_some();
                    unresolved_without_list |=
                        source.is_unfinished() || (!succeeded && source.is_closed());
                }
            }
        }

        if !proposals.is_empty() {
            RouteContribution::ordinary(proposals)
        } else if failed_without_list {
            RouteContribution::failed(fava_routing::ContributionMode::Ordinary)
        } else if unresolved_without_list {
            RouteContribution::unresolved(fava_routing::ContributionMode::Ordinary)
        } else if accepted_list {
            RouteContribution::no_applicable_relay(fava_routing::ContributionMode::Ordinary)
        } else if relay_source && every_relay_response_succeeded {
            RouteContribution::not_seen_in_responses(fava_routing::ContributionMode::Ordinary)
        } else {
            RouteContribution::unresolved(fava_routing::ContributionMode::Ordinary)
        }
    }
}
