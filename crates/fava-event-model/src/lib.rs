//! Shared event values and resolved changes.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::sync::Arc;

use fava_primitives::{Coordinate, Event, EventId, PublicKey, RelayUrl, Timestamp};
use serde::{Deserialize, Serialize};

pub mod rules;

pub use rules::{
    AdmissionOutcome, VerifyTrust, check_lifecycle_gate, deletion_targets, supersedes, verify_event,
};

/// An event and the relays that accepted it (answered `OK` true) or showed it (returned it on a
/// REQ). A relay an event is merely intended for is not in `relays`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventWithRelays {
    pub event: Arc<Event>,
    pub relays: BTreeSet<RelayUrl>,
}

impl EventWithRelays {
    /// The id of the event, same as `event.id`.
    pub fn id(&self) -> EventId {
        self.event.id
    }

    /// An unrestricted read admits every event. A restricted read admits an event when any of
    /// its allowed relays accepted it, showed it, or is a current publication destination.
    /// The caller supplies intentions only when confirmed relays did not already admit the event.
    pub fn admitted_by<'a>(
        &self,
        allowed: Option<&BTreeSet<RelayUrl>>,
        intended_relays: impl FnOnce() -> Option<&'a BTreeSet<RelayUrl>>,
    ) -> bool {
        allowed.is_none_or(|relays| {
            !self.relays.is_disjoint(relays)
                || intended_relays().is_some_and(|intended| !intended.is_disjoint(relays))
        })
    }
}

/// Receives an event with the relays that accepted or showed it.
pub type EventCallback = Arc<dyn Fn(EventWithRelays) + Send + Sync>;

/// Runs a task once every event the paired [`EventCallback`] received before this call has been
/// delivered to its observers or rejected. A producer uses it to act on a relay's `EOSE` only
/// after the events the relay sent ahead of it.
pub type EventSettledCallback = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// Runs on the `fava-events` worker after it handled one arrival, with the verified event:
/// `Some` when the event is valid and kept or already held (a repeat, a superseded version and
/// an ephemeral event included), `None` when it was rejected, deleted or expired. A repeat
/// delivers the copy already held.
pub type EventContinuation = Box<dyn FnOnce(Option<Arc<Event>>) + Send>;

/// Receives an arriving event, with an optional continuation that learns how `fava-events`
/// handled it.
pub type EventRecorder = Arc<dyn Fn(EventWithRelays, Option<EventContinuation>) + Send + Sync>;

/// What a producer needs to hand events to `fava-events`: the callback that receives them and the
/// one that orders its own facts after them. Both come from one `FavaEvents`, so they share a
/// worker.
#[derive(Clone)]
pub struct EventInput {
    /// Receives each arriving event, and the continuation to run once it was handled.
    pub record: EventRecorder,
    /// Runs a task after every event given to `record` so far has been delivered or rejected.
    pub settled: EventSettledCallback,
}

/// Receives the ID of an event whose publication the app stopped.
pub type EventStopCallback = Arc<dyn Fn(EventId) + Send + Sync>;

/// Replaces the relays an event is currently intended for, independently of confirmed relays.
pub type EventIntentionCallback = Arc<dyn Fn(EventId, BTreeSet<RelayUrl>) + Send + Sync>;

/// A fully resolved change for storage and observations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventChange {
    /// The arriving event and its relay URLs. Absent when the change only removes or replaces
    /// (expiry, a deletion of a stored event). Never an event that is already deleted or expired.
    pub event: Option<EventWithRelays>,
    /// Current publication intentions for `event`, used for read admission, never provenance.
    pub intended_relays: BTreeSet<RelayUrl>,
    /// This change replaces publication intentions. Unlike an ordinary arrival's additive relay
    /// contribution, its event carries the confirmed set still held by the cache. A retained
    /// event absent from the cache has no provenance here; observations keep prior confirmation.
    pub intended_relays_changed: bool,
    /// `event` is an older version of its coordinate than the current one. Only an `ids` filter
    /// naming it accepts it.
    pub superseded: bool,
    /// Versions `event` supersedes. An `ids` filter naming one keeps it.
    pub replaces: Vec<EventId>,
    /// Events that are deleted or expired: always IDs, already author-checked.
    pub deletes: Vec<EventId>,
    /// Storage markers that suppress later arrivals, including targets that are not held yet.
    pub mark_deleted: Vec<DeletionTarget>,
}

/// Receives each `EventChange` as it is produced, so a caller can react to admitted
/// records, replacements and removals without polling.
pub type EventChangeCallback = Arc<dyn Fn(EventChange) + Send + Sync>;

/// Combines the signature and relays of two copies of one event: relays are unioned and a signed
/// copy wins.
pub fn merge(held: &mut EventWithRelays, incoming: &EventWithRelays) {
    if held.event.sig.is_none() && incoming.event.sig.is_some() {
        held.event = Arc::clone(&incoming.event);
    }
    held.relays.extend(incoming.relays.iter().cloned());
}

/// The coordinate pointer `change` sets: its event's coordinate and rank, unless the event is
/// superseded. `None` when `change` carries no event or its event has no coordinate.
pub fn pointer(change: &EventChange) -> Option<(Coordinate, EventRank)> {
    let event = &change.event.as_ref()?.event;
    let coordinate = event.coordinate()?;
    (!change.superseded).then(|| (coordinate, EventRank::of(event)))
}

/// The compact rank chosen for a coordinate, independent of event retention.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRank {
    pub id: EventId,
    pub created_at: Timestamp,
}

impl EventRank {
    pub fn of(event: &Event) -> Self {
        Self {
            id: event.id,
            created_at: event.created_at,
        }
    }

    pub fn newer_than(self, other: Self) -> bool {
        self.created_at > other.created_at
            || (self.created_at == other.created_at && self.id < other.id)
    }
}

/// Stored coordinate metadata. A missing event does not erase this state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoordinateState {
    pub latest: Option<EventRank>,
    pub deleted_before: Option<Timestamp>,
}

/// A deletion already interpreted by fava-events; storage does not parse its source event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DeletionTarget {
    Id {
        id: EventId,
        author: PublicKey,
    },
    Coordinate {
        coordinate: Coordinate,
        before: Timestamp,
    },
}

/// Returns whether an event has expired at `now`.
pub fn expired(event: &Event, now: Timestamp) -> bool {
    event
        .tags
        .expiration()
        .is_some_and(|expiration| expiration < now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_test_support::TestAccount;

    #[tokio::test]
    async fn merging_unions_relays_and_a_signed_copy_wins() {
        let signed = TestAccount::new("author").note("", 1).await;
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let second = RelayUrl::parse("wss://second.example").unwrap();
        let mut held = EventWithRelays {
            event: Arc::new(Event {
                sig: None,
                ..signed.clone()
            }),
            relays: BTreeSet::from([first.clone()]),
        };
        merge(
            &mut held,
            &EventWithRelays {
                event: Arc::new(signed.clone()),
                relays: BTreeSet::from([second.clone()]),
            },
        );

        assert_eq!(held.event.sig, signed.sig);
        assert_eq!(held.relays, BTreeSet::from([first, second]));
    }
}
