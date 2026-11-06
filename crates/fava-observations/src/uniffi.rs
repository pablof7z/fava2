//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava_primitives::{Event, EventId};

use crate::ObservationChange;

#[fava_uniffi::export]
impl ObservationChange {
    /// Newly selected events and same-ID signature upgrades.
    #[uniffi::method(name = "addedOrUpdated")]
    fn uniffi_added_or_updated(&self) -> Vec<Arc<Event>> {
        self.added_or_updated.iter().map(Arc::clone).collect()
    }

    /// IDs no longer selected after replacement, deletion, expiry or refiltering.
    #[uniffi::method(name = "removed")]
    fn uniffi_removed(&self) -> Vec<EventId> {
        self.removed.iter().copied().collect()
    }
}
