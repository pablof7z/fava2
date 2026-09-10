//! Conditional fallback relay routing policy for reads and implicit publications.

use fava_events::RelayUrl;
use fava_queries::QueryResult;
use fava_routing::{
    ContributionMode, DestinationProposal, DestinationReason, RouteContribution, RouteRequest,
    Router,
};
use nostr::prelude::Event;
use std::collections::BTreeSet;
/// Router that contributes relays only when ordinary routers choose none.
pub struct Fallback(BTreeSet<RelayUrl>);
impl Fallback {
    /// Normalizes the fallback relay set.
    ///
    /// # Arguments
    ///
    /// * `relays` - destinations to use only without an ordinary choice
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self(relays.into_iter().collect())
    }
}
impl Router for Fallback {
    type Input = Event;

    /// Contributes configured relays as request-wide fallback destinations.
    fn choose(&self, _: &RouteRequest, _: &[QueryResult<Event>]) -> RouteContribution {
        if self.0.is_empty() {
            RouteContribution::no_applicable_relay(ContributionMode::Fallback)
        } else {
            RouteContribution::fallback(
                self.0
                    .iter()
                    .cloned()
                    .map(|relay| DestinationProposal::new(relay, DestinationReason::Fallback)),
            )
        }
    }
}
