//! Storage contract for the Fava event cache.

use std::collections::BTreeSet;

use fava_event_model::{Delivery, EventRecord, Source};
use nostr::prelude::Filter;

/// Stores visible Nostr events and applies event-cache rules atomically.
pub trait EventStore: Clone + Send + Sync + 'static {
    /// Backend-specific failure type.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Stores already verified deliveries in order, applying every Nostr rule,
    /// all or nothing.
    fn save(&self, deliveries: &[Delivery]) -> Result<(), Self::Error>;

    /// Returns stored events matching any filter in Nostr event order.
    ///
    /// When `sources` is present, only events received from at least one named
    /// source are returned.
    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, Self::Error>;

    /// Counts distinct stored events matching any filter, ignoring `limit`.
    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, Self::Error>;
}
