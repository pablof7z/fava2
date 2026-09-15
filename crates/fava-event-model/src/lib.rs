//! Shared event-cache values, NIP-09 applicability, and clocks.

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use nostr::prelude::{Event, Kind, RelayUrl, Timestamp};
use tokio::sync::watch;

/// Where an event was received from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// Accepted directly by the application.
    Local,
    /// Received from a relay.
    Relay(RelayUrl),
}

/// A relay result's NIP-50 search provenance.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SearchProvenance {
    relay: RelayUrl,
    text: String,
}

impl SearchProvenance {
    pub fn new(relay: RelayUrl, text: impl Into<String>) -> Self {
        Self {
            relay,
            text: text.into(),
        }
    }

    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

/// One event delivered to the cache from one source.
#[derive(Clone, Debug)]
pub struct Delivery {
    pub event: Arc<Event>,
    pub source: Source,
    /// Searches this delivery answered. Empty for ordinary delivery.
    pub searches: BTreeSet<SearchProvenance>,
}

impl Delivery {
    pub fn new(event: Arc<Event>, source: Source) -> Self {
        Self {
            event,
            source,
            searches: BTreeSet::new(),
        }
    }

    pub fn with_searches(
        event: Arc<Event>,
        source: Source,
        searches: impl IntoIterator<Item = SearchProvenance>,
    ) -> Self {
        Self {
            event,
            source,
            searches: searches.into_iter().collect(),
        }
    }
}

/// One stored event and every source it was received from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRecord {
    event: Arc<Event>,
    sources: Arc<BTreeSet<Source>>,
    searches: Arc<BTreeSet<SearchProvenance>>,
}

impl EventRecord {
    /// Creates a stored event record from its known sources.
    pub fn new(event: Arc<Event>, sources: impl IntoIterator<Item = Source>) -> Self {
        Self {
            event,
            sources: Arc::new(sources.into_iter().collect()),
            searches: Arc::new(BTreeSet::new()),
        }
    }

    /// Creates a stored event record with sources and search provenance.
    pub fn with_searches(
        event: Arc<Event>,
        sources: impl IntoIterator<Item = Source>,
        searches: impl IntoIterator<Item = SearchProvenance>,
    ) -> Self {
        Self {
            event,
            sources: Arc::new(sources.into_iter().collect()),
            searches: Arc::new(searches.into_iter().collect()),
        }
    }

    /// Returns the stored event.
    pub fn event(&self) -> &Event {
        &self.event
    }

    /// Clones the shared stored event handle.
    pub fn event_arc(&self) -> Arc<Event> {
        Arc::clone(&self.event)
    }

    /// Returns every source the event was received from.
    pub fn sources(&self) -> &BTreeSet<Source> {
        &self.sources
    }

    /// Returns the relay searches this stored event answered.
    pub fn searches(&self) -> &BTreeSet<SearchProvenance> {
        &self.searches
    }
}

/// Returns whether a NIP-09 deletion event applies to `target`.
pub fn deletes(deletion: &Event, target: &Event) -> bool {
    if deletion.kind != Kind::EventDeletion || deletion.pubkey != target.pubkey {
        return false;
    }

    if deletion.tags.event_ids().any(|id| id == target.id) {
        return true;
    }

    target.coordinate().is_some_and(|target_coordinate| {
        deletion.created_at >= target.created_at
            && deletion
                .tags
                .coordinates()
                .any(|coordinate| coordinate == target_coordinate)
    })
}

/// Absolute wall clock and wait boundary shared by event ingestion and stores.
pub trait Clock: Clone + Send + Sync + 'static {
    /// Returns the current absolute timestamp.
    fn now(&self) -> Timestamp;

    /// Resolves after the given absolute deadline is reached.
    ///
    /// # Arguments
    ///
    /// * `deadline` - absolute timestamp at which the wait completes
    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

/// Clock backed by the system wall clock and Tokio sleep.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    /// Returns the current system timestamp.
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    /// Waits using Tokio until the supplied system-time deadline.
    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(async move {
            let now = Timestamp::now();
            if deadline > now {
                tokio::time::sleep(std::time::Duration::from_secs(
                    deadline.as_secs() - now.as_secs(),
                ))
                .await;
            }
        })
    }
}

/// A deterministic clock for tests and executable lifecycle proofs.
#[derive(Debug, Clone)]
pub struct ManualClock {
    sender: watch::Sender<Timestamp>,
}

impl ManualClock {
    /// Creates a deterministic clock beginning at `initial`.
    ///
    /// # Arguments
    ///
    /// * `initial` - initial absolute timestamp returned by [`Clock::now`]
    pub fn new(initial: Timestamp) -> Self {
        let (sender, _) = watch::channel(initial);
        Self { sender }
    }

    /// Moves the clock forward or backward and wakes pending waits.
    ///
    /// # Arguments
    ///
    /// * `now` - timestamp the clock should report after this call
    pub fn set(&self, now: Timestamp) {
        self.sender.send_replace(now);
    }
}

impl Clock for ManualClock {
    /// Returns the manually controlled current timestamp.
    fn now(&self) -> Timestamp {
        *self.sender.borrow()
    }

    /// Waits until [`Self::set`] advances the clock to this deadline.
    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        let mut receiver = self.sender.subscribe();
        Box::pin(async move {
            while *receiver.borrow_and_update() < deadline {
                if receiver.changed().await.is_err() {
                    return;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag};

    use super::*;

    fn event(
        keys: &Keys,
        kind: Kind,
        created_at: u64,
        tags: impl IntoIterator<Item = Tag>,
    ) -> Event {
        EventBuilder::new(kind, "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
    }

    #[test]
    fn deletion_by_event_id_requires_the_same_author() {
        let alice = Keys::generate();
        let mallory = Keys::generate();
        let target = event(&alice, Kind::TextNote, 10, []);
        let alice_deletion = event(&alice, Kind::EventDeletion, 9, [Tag::event(target.id)]);
        let mallory_deletion = event(&mallory, Kind::EventDeletion, 11, [Tag::event(target.id)]);
        let wrong_kind = event(&alice, Kind::TextNote, 11, [Tag::event(target.id)]);

        assert!(deletes(&alice_deletion, &target));
        assert!(!deletes(&mallory_deletion, &target));
        assert!(!deletes(&wrong_kind, &target));
    }

    #[test]
    fn deletion_by_coordinate_requires_target_time_or_later() {
        let alice = Keys::generate();
        let target = event(&alice, Kind::Custom(30_023), 10, [Tag::identifier("post")]);
        let coordinate = target.coordinate().unwrap();
        let before = event(
            &alice,
            Kind::EventDeletion,
            9,
            [Tag::coordinate(coordinate.clone(), None)],
        );
        let at = event(
            &alice,
            Kind::EventDeletion,
            10,
            [Tag::coordinate(coordinate.clone(), None)],
        );
        let after = event(
            &alice,
            Kind::EventDeletion,
            11,
            [Tag::coordinate(coordinate, None)],
        );

        assert!(!deletes(&before, &target));
        assert!(deletes(&at, &target));
        assert!(deletes(&after, &target));
    }
}
