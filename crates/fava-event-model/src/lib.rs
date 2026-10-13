//! Shared event values and NIP-09 applicability.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use nostr::prelude::{
    Coordinate, EventId, Filter, Kind, PublicKey, RelayUrl, Signature, Tags, Timestamp,
};
use tokio::sync::watch;

/// A Nostr event. A locally created event may not have its signature yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: EventId,
    pub pubkey: PublicKey,
    pub created_at: Timestamp,
    pub kind: Kind,
    pub tags: Tags,
    pub content: String,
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
}

impl From<nostr::prelude::Event> for Event {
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRecord {
    event: Arc<Event>,
    relays: BTreeMap<RelayUrl, Option<Timestamp>>,
}

impl EventRecord {
    pub fn new(event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>) -> Self {
        Self { event, relays }
    }

    pub fn event(&self) -> &Arc<Event> {
        &self.event
    }

    pub fn id(&self) -> EventId {
        self.event.id
    }

    pub fn relays(&self) -> &BTreeMap<RelayUrl, Option<Timestamp>> {
        &self.relays
    }
}

/// A source that can answer ordinary event reads.
pub trait Source: Send + Sync {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord>;
    fn support(&self, names: &Names) -> Supporting;
}

/// Bodies and coordinates a selection needs to resolve its current result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub ids: BTreeSet<EventId>,
    pub addresses: BTreeSet<Coordinate>,
}

/// Facts a source has about selected names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Supporting {
    pub events: BTreeMap<EventId, Arc<Event>>,
    pub relays: BTreeMap<EventId, BTreeMap<RelayUrl, Option<Timestamp>>>,
    pub deletions: Vec<Arc<Event>>,
    pub newest: BTreeMap<Coordinate, Arc<Event>>,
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

/// Absolute wall clock and wait boundary shared by cache adapters.
pub trait Clock: Clone + Send + Sync + 'static {
    fn now(&self) -> Timestamp;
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
    pub fn new(initial: Timestamp) -> Self {
        let (sender, _) = watch::channel(initial);
        Self { sender }
    }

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
