//! Volatile, process-lifetime implementation of the Events storage contract.

use std::convert::Infallible;
use std::sync::{Arc, RwLock};

use fava_events::{EventStore, EventStoreDecision, EventStoreTransactionError, EventsSnapshot};

/// A fresh in-memory EventStore. Canonical facts are never evicted; only
/// retained change descriptions are bounded.
#[derive(Debug, Clone)]
pub struct MemoryEventStore {
    state: Arc<RwLock<EventsSnapshot>>,
    change_limit: usize,
}

impl Default for MemoryEventStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryEventStore {
    /// Creates an empty store retaining the latest 256 change descriptions.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_event_store_memory::MemoryEventStore;
    /// use fava_events::EventStore;
    ///
    /// let store = MemoryEventStore::new();
    /// assert_eq!(store.read().expect("infallible store").revision().get(), 0);
    /// ```
    pub fn new() -> Self {
        Self::with_change_limit(256)
    }

    /// Creates an empty store with a bounded retained-change history.
    ///
    /// # Arguments
    ///
    /// * `change_limit` - maximum transition descriptions retained after commits
    pub fn with_change_limit(change_limit: usize) -> Self {
        Self {
            state: Arc::new(RwLock::new(EventsSnapshot::default())),
            change_limit,
        }
    }
}

impl EventStore for MemoryEventStore {
    type Error = Infallible;

    /// Returns a clone of the complete current Events level.
    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        Ok(self
            .state
            .read()
            .expect("memory event store poisoned")
            .clone())
    }

    /// Applies a semantic Events decision while holding the in-memory level.
    ///
    /// # Arguments
    ///
    /// * `decide` - callback that returns either a no-op result or the next level
    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        let mut state = self.state.write().expect("memory event store poisoned");
        match decide(&state) {
            EventStoreDecision::Commit { mutation, output } => {
                let mut next = (*mutation).into_snapshot();
                assert_eq!(
                    next.revision().get(),
                    state.revision().get() + 1,
                    "Events mutation must advance exactly one revision"
                );
                next.retain_changes(self.change_limit);
                *state = next;
                Ok(output)
            }
            EventStoreDecision::NoChange(output) => Ok(output),
        }
    }
}

#[cfg(test)]
mod tests {
    use fava_events::{ChangesSince, EventStore, Events, ManualClock};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};

    use super::MemoryEventStore;

    fn signed(keys: &Keys, at: u64, content: &str) -> nostr::prelude::Event {
        EventBuilder::new(Kind::TextNote, content)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .expect("sign event")
    }

    #[test]
    fn a_fresh_store_is_empty_and_no_change_is_atomic() {
        let store = MemoryEventStore::with_change_limit(1);
        assert_eq!(store.read().unwrap().revision().get(), 0);
        assert_eq!(store.read().unwrap().accepted_len(), 0);
        let output = store
            .transact(|_| fava_events::EventStoreDecision::NoChange(7))
            .unwrap();
        assert_eq!(output, 7);
        assert_eq!(store.read().unwrap().revision().get(), 0);
    }

    #[tokio::test]
    async fn bounded_changes_do_not_evict_events() {
        let store = MemoryEventStore::with_change_limit(1);
        let events =
            Events::with_clock(store.clone(), ManualClock::new(Timestamp::from_secs(1))).unwrap();
        let keys = Keys::generate();
        for index in 0..3 {
            events
                .accept(signed(&keys, 2 + index, "kept"), None)
                .unwrap();
        }
        let snapshot = store.read().unwrap();
        assert_eq!(snapshot.accepted_len(), 3);
        assert_eq!(snapshot.revision().get(), 3);
        assert_eq!(
            snapshot.changes_since(fava_events::Revision::INITIAL),
            ChangesSince::SnapshotRequired
        );
    }
}
