//! Shared event values and NIP-09 applicability.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use nostr::prelude::{
    Coordinate, EventId, Filter, Kind, PublicKey, RelayUrl, Signature, SingleLetterTag, Tags,
    Timestamp,
};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// A Nostr event. A locally created event may not have its signature yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// The event id: a hash over the signed fields, fixed once the event is created.
    pub id: EventId,
    /// The author's public key.
    pub pubkey: PublicKey,
    /// When the author created the event.
    pub created_at: Timestamp,
    /// The event kind, which decides whether it is ordinary, replaceable or addressable.
    pub kind: Kind,
    /// Structured metadata attached to the event: NIP-01 tags, including (where present)
    /// the addressable `d` identifier `coordinate()` reads and the NIP-40 `expiration`
    /// deadline `expired()` checks.
    pub tags: Tags,
    /// The kind-defined payload. Its shape depends on `kind`; this crate treats it as an
    /// opaque string with no meaning of its own.
    pub content: String,
    /// The author's signature over the event, or `None` while a locally created event is
    /// still waiting on a signer.
    pub sig: Option<Signature>,
}

impl Event {
    /// The replaceable or addressable coordinate this event belongs to.
    pub fn coordinate(&self) -> Option<Coordinate> {
        self.kind
            .is_replaceable()
            .then(|| Coordinate {
                kind: self.kind,
                public_key: self.pubkey,
                identifier: String::new(),
            })
            .or_else(|| {
                self.kind.is_addressable().then(|| Coordinate {
                    kind: self.kind,
                    public_key: self.pubkey,
                    identifier: self.tags.identifier().unwrap_or_default(),
                })
            })
    }

    /// Returns the Nostr wire event once this body has a signature.
    pub fn to_signed_event(&self) -> Option<nostr::prelude::Event> {
        Some(nostr::prelude::Event::new(
            self.id,
            self.pubkey,
            self.created_at,
            self.kind,
            self.tags.clone(),
            self.content.clone(),
            self.sig?,
        ))
    }
}

impl From<nostr::prelude::Event> for Event {
    /// Builds an `Event` from a signed wire event; `sig` is always `Some`.
    fn from(event: nostr::prelude::Event) -> Self {
        Self {
            id: event.id,
            pubkey: event.pubkey,
            created_at: event.created_at,
            kind: event.kind,
            tags: event.tags,
            content: event.content,
            sig: Some(event.sig),
        }
    }
}

/// One event body and the relay facts known about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRecord {
    event: Arc<Event>,
    relays: BTreeMap<RelayUrl, Option<Timestamp>>,
}

/// An injected full-record input, independent of its producer or receiver.
pub type EventRecordCallback = Arc<dyn Fn(EventRecord) + Send + Sync>;

/// One change in shared event knowledge. Supersession leaves named bodies usable;
/// deletion and expiry remove them from every view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventChange {
    /// The admitted record, present for a change produced by handling one input
    /// record; absent for a change produced by expiry alone.
    pub record: Option<EventRecord>,
    /// Ids that a newer version at the same coordinate replaced. A superseded id
    /// leaves the latest view for its coordinate, but can stay visible to a view
    /// that asked for it by explicit id.
    pub superseded: BTreeSet<EventId>,
    /// Ids that NIP-09 deletion or NIP-40 expiration took out of every view.
    pub removed: BTreeSet<EventId>,
}

/// Receives each `EventChange` as it is produced, so a caller can react to admitted
/// records, supersessions and removals without polling.
pub type EventChangeCallback = Arc<dyn Fn(EventChange) + Send + Sync>;

/// Combines signature and relay information without losing an observed relay.
pub fn merge_record(held: &mut EventRecord, incoming: &EventRecord) {
    if held.event.sig.is_none() && incoming.event.sig.is_some() {
        held.event = Arc::clone(&incoming.event);
    }
    for (relay, observation) in &incoming.relays {
        held.relays
            .entry(relay.clone())
            .and_modify(|known| {
                if observation > known {
                    *known = *observation;
                }
            })
            .or_insert(*observation);
    }
}

impl EventRecord {
    /// Pairs an event body with what's known about its relays. A missing relay
    /// entry means unknown, `None` means the relay is an intended destination not
    /// yet confirmed, and `Some(timestamp)` means the relay reported the event at
    /// that time.
    pub fn new(event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>) -> Self {
        Self { event, relays }
    }

    /// The event body this record carries.
    pub fn event(&self) -> &Arc<Event> {
        &self.event
    }

    /// The id of the event body this record carries, same as `event().id`.
    pub fn id(&self) -> EventId {
        self.event.id
    }

    /// The relay facts known about this record's event.
    pub fn relays(&self) -> &BTreeMap<RelayUrl, Option<Timestamp>> {
        &self.relays
    }
}

/// Bodies and coordinates a selection needs to resolve its current result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventLookup {
    /// Event ids a selection needs resolved.
    pub ids: BTreeSet<EventId>,
    /// Replaceable/addressable coordinates a selection needs resolved.
    pub coordinates: BTreeSet<Coordinate>,
}

/// Facts a source has about selected names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventFacts {
    /// Known event bodies, keyed by id.
    pub events: BTreeMap<EventId, Arc<Event>>,
    /// Known relay facts per event id.
    pub relays: BTreeMap<EventId, BTreeMap<RelayUrl, Option<Timestamp>>>,
    /// Known NIP-09 deletion events.
    pub deletions: Vec<Arc<Event>>,
    /// The current winning body per replaceable/addressable coordinate.
    pub latest_versions: BTreeMap<Coordinate, Arc<Event>>,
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

/// Returns whether `candidate` is the current version in place of `held`.
pub fn supersedes(candidate: &Event, held: &Event) -> bool {
    candidate.coordinate().is_some()
        && candidate.coordinate() == held.coordinate()
        && (candidate.created_at > held.created_at
            || (candidate.created_at == held.created_at && candidate.id < held.id))
}

/// Returns whether an event has expired at `now`.
pub fn expired(event: &Event, now: Timestamp) -> bool {
    event
        .tags
        .expiration()
        .is_some_and(|expiration| expiration < now)
}

/// Returns whether an event matches one NIP-01 filter, ignoring its limit.
pub fn matches_filter(event: &Event, filter: &Filter) -> bool {
    filter
        .ids
        .as_ref()
        .is_none_or(|ids| ids.is_empty() || ids.contains(&event.id))
        && filter
            .authors
            .as_ref()
            .is_none_or(|authors| authors.is_empty() || authors.contains(&event.pubkey))
        && filter
            .kinds
            .as_ref()
            .is_none_or(|kinds| kinds.is_empty() || kinds.contains(&event.kind))
        && filter.since.is_none_or(|since| event.created_at >= since)
        && filter.until.is_none_or(|until| event.created_at <= until)
        && tags_match(event, filter)
}

fn tags_match(event: &Event, filter: &Filter) -> bool {
    if filter.generic_tags.is_empty() {
        return true;
    }
    let mut tags = BTreeMap::<SingleLetterTag, BTreeSet<&str>>::new();
    for tag in event.tags.iter() {
        if let (Some(letter), Some(content)) = (tag.single_letter_tag(), tag.content()) {
            tags.entry(letter).or_default().insert(content);
        }
    }
    filter.generic_tags.iter().all(|(letter, values)| {
        tags.get(letter)
            .is_some_and(|contents| values.iter().any(|value| contents.contains(value.as_str())))
    })
}

/// Absolute wall clock and wait boundary shared by cache adapters.
pub trait Clock: Clone + Send + Sync + 'static {
    /// The current time, as a Unix timestamp in seconds. `wait_until` compares this
    /// against its `deadline` to decide whether to resolve immediately or keep waiting.
    fn now(&self) -> Timestamp;
    /// A future that resolves once `now()` would be at or past `deadline`.
    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

/// Clock backed by the system wall clock and Tokio sleep.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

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
    /// Creates a clock that reads `initial` until a caller calls `set`.
    pub fn new(initial: Timestamp) -> Self {
        let (sender, _) = watch::channel(initial);
        Self { sender }
    }

    /// Moves this clock's current time to `now`, waking any pending `wait_until`
    /// whose deadline it reaches or passes.
    pub fn set(&self, now: Timestamp) {
        self.sender.send_replace(now);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        *self.sender.borrow()
    }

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
    use super::*;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag};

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
            .into()
    }

    #[test]
    fn signature_can_arrive_after_the_body() {
        let signed = event(&Keys::generate(), Kind::TextNote, 1, []);
        let unsigned = Event {
            sig: None,
            ..signed.clone()
        };

        assert_eq!(unsigned.id, signed.id);
        assert!(signed.sig.is_some());
        assert_eq!(unsigned.to_signed_event(), None);
        assert_eq!(signed.to_signed_event().unwrap().id, signed.id);
    }

    #[test]
    fn relay_presence_does_not_need_a_source_wrapper() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let record = EventRecord::new(
            Arc::new(event(&Keys::generate(), Kind::TextNote, 1, [])),
            BTreeMap::from([(relay.clone(), None)]),
        );

        assert_eq!(record.relays(), &BTreeMap::from([(relay, None)]));
    }

    #[test]
    fn newer_coordinate_version_supersedes_the_older_one() {
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, []);
        let new = event(&keys, Kind::Metadata, 2, []);

        assert!(supersedes(&new, &old));
        assert!(!supersedes(&old, &new));
    }

    #[test]
    fn ordinary_replaceable_coordinates_ignore_an_incidental_d_tag() {
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, [Tag::identifier("old")]);
        let new = event(&keys, Kind::Metadata, 2, [Tag::identifier("new")]);

        assert_eq!(old.coordinate(), new.coordinate());
        assert!(supersedes(&new, &old));
    }
}
