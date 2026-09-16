//! Storage contract for the Fava event cache.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use fava_event_model::{EventRecord, Retention, Source, VerifiedEvent};
use nostr::prelude::{EventId, Filter};

/// Cloneable event-store operation failure preserving its backend cause.
#[derive(Clone)]
pub struct EventStoreError(Arc<dyn std::error::Error + Send + Sync>);

impl EventStoreError {
    pub fn new(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self(Arc::new(error))
    }
}

impl fmt::Debug for EventStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("EventStoreError")
            .field(&self.0)
            .finish()
    }
}

impl fmt::Display for EventStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for EventStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

/// Stores visible Nostr events and applies event-cache rules atomically.
pub trait EventStore: Send + Sync + 'static {
    /// Returns whether the store currently holds a visible event with `id`.
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError>;

    /// Stores verified events in order with one shared source, applying every
    /// Nostr rule all or nothing, and reports each input's final retention.
    fn save(
        &self,
        events: &[VerifiedEvent],
        source: &Source,
    ) -> Result<Vec<Retention>, EventStoreError>;

    /// Returns stored events matching any filter in Nostr event order.
    ///
    /// When `sources` is present, only events received from at least one named
    /// source are returned.
    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError>;

    /// Counts distinct stored events matching any filter, ignoring `limit`.
    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError>;
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::EventStoreError;

    #[test]
    fn clone_preserves_backend_error_as_source() {
        let error = EventStoreError::new(std::io::Error::other("backend failed"));
        let cloned = error.clone();
        assert_eq!(cloned.to_string(), "backend failed");
        assert_eq!(cloned.source().unwrap().to_string(), "backend failed");
    }
}
