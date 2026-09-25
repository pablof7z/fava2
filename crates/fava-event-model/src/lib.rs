//! Shared event-cache values, NIP-09 applicability, and clocks.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use nostr::prelude::{Event, Kind, RelayUrl, Timestamp};
use tokio::sync::watch;

/// Where an event was received from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// Supplied through the publishing queue or accepted directly by the app.
    Local,
    /// Received from a relay.
    Relay(RelayUrl),
}

/// Why an event could not enter the verified store boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyEventError {
    /// The event id does not match its canonical body.
    BadId,
    /// The event signature does not verify for its author and id.
    BadSignature,
}

impl std::fmt::Display for VerifyEventError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadId => formatter.write_str("event id does not match its body"),
            Self::BadSignature => formatter.write_str("event signature is invalid"),
        }
    }
}

impl std::error::Error for VerifyEventError {}

/// An immutable event whose canonical id and signature have been verified.
#[derive(Clone, Debug)]
pub struct VerifiedEvent(Arc<Event>);

impl VerifiedEvent {
    /// Consumes and verifies an event before it can cross the store boundary.
    pub fn new(event: Event) -> Result<Self, VerifyEventError> {
        if !event.verify_id() {
            return Err(VerifyEventError::BadId);
        }
        if !event.verify_signature() {
            return Err(VerifyEventError::BadSignature);
        }
        Ok(Self(Arc::new(event)))
    }

    /// Hands back an event a store already holds. The store checked it when
    /// it first ingested it, so nothing is checked again.
    pub fn from_held(record: &EventRecord) -> Self {
        Self(record.event_arc())
    }

    /// Returns the verified event.
    pub fn event(&self) -> &Event {
        &self.0
    }

    /// Clones the immutable verified event handle.
    pub fn event_arc(&self) -> Arc<Event> {
        Arc::clone(&self.0)
    }
}

/// One current event and every source contributing it to the event level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRecord {
    event: Arc<Event>,
    sources: Arc<BTreeSet<Source>>,
}

impl EventRecord {
    /// Creates a current event record from its known sources.
    pub fn new(event: Arc<Event>, sources: impl IntoIterator<Item = Source>) -> Self {
        Self {
            event,
            sources: Arc::new(sources.into_iter().collect()),
        }
    }

    /// Returns the current event.
    pub fn event(&self) -> &Event {
        &self.event
    }

    /// Clones the shared current event handle.
    pub fn event_arc(&self) -> Arc<Event> {
        Arc::clone(&self.event)
    }

    /// Returns every source contributing the event.
    pub fn sources(&self) -> &BTreeSet<Source> {
        &self.sources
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
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Signature, Tag};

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

    #[test]
    fn verified_event_accepts_a_valid_event() {
        let event = event(&Keys::generate(), Kind::TextNote, 1, []);
        let id = event.id;
        let verified = VerifiedEvent::new(event).unwrap();
        assert_eq!(verified.event().id, id);
    }

    #[test]
    fn verified_event_rejects_a_changed_body_before_signature() {
        let event = event(&Keys::generate(), Kind::TextNote, 1, []);
        let changed = Event::new(
            event.id,
            event.pubkey,
            event.created_at,
            event.kind,
            event.tags,
            "changed",
            event.sig,
        );
        assert!(matches!(
            VerifiedEvent::new(changed),
            Err(VerifyEventError::BadId)
        ));
    }

    #[test]
    fn verified_event_rejects_an_invalid_signature() {
        let event = event(&Keys::generate(), Kind::TextNote, 1, []);
        let forged = Event::new(
            event.id,
            event.pubkey,
            event.created_at,
            event.kind,
            event.tags,
            event.content,
            Signature::from_byte_array([0; 64]),
        );
        assert!(matches!(
            VerifiedEvent::new(forged),
            Err(VerifyEventError::BadSignature)
        ));
    }

    #[test]
    fn event_record_can_hold_a_zero_signature_local_event() {
        let signed = event(&Keys::generate(), Kind::TextNote, 1, []);
        let local = Event::new(
            signed.id,
            signed.pubkey,
            signed.created_at,
            signed.kind,
            signed.tags,
            signed.content,
            Signature::from_byte_array([0; 64]),
        );
        let record = EventRecord::new(Arc::new(local), [Source::Local]);

        assert_eq!(record.event().sig, Signature::from_byte_array([0; 64]));
        assert_eq!(record.sources(), &BTreeSet::from([Source::Local]));
    }
}
