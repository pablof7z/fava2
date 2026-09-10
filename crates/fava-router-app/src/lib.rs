//! App-configured relay routing policy for reads and implicit publications.

use fava_events::RelayUrl;
use fava_queries::QueryResult;
use fava_routing::{
    ContributionMode, DestinationProposal, DestinationReason, RouteContribution, RouteRequest,
    Router,
};
use nostr::prelude::Event;
use std::collections::BTreeSet;

/// Router that contributes a configured application relay set.
pub struct AppRelays(BTreeSet<RelayUrl>);
impl AppRelays {
    /// Normalizes the application's configured relays into one router.
    ///
    /// # Arguments
    ///
    /// * `relays` - relays the application deliberately configured
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self(relays.into_iter().collect())
    }
}
impl Router for AppRelays {
    type Input = Event;

    /// Contributes every configured relay as an ordinary destination.
    fn choose(&self, _: &RouteRequest, _: &[QueryResult<Event>]) -> RouteContribution {
        if self.0.is_empty() {
            RouteContribution::no_applicable_relay(ContributionMode::Ordinary)
        } else {
            RouteContribution::ordinary(
                self.0
                    .iter()
                    .cloned()
                    .map(|relay| DestinationProposal::new(relay, DestinationReason::App)),
            )
        }
    }
}
