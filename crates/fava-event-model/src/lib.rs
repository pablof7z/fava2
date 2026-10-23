//! Shared event values and NIP-09 applicability.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use nostr::prelude::{
    Coordinate, EventId, Filter, Kind, PublicKey, RelayUrl, Signature, SingleLetterTag, Tags,
    Timestamp,
};
use serde::{Deserialize, Serialize};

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

    /// Returns the Nostr wire event once this event has a signature.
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

/// One event, its intended relay destinations, and when relays reported it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRecord {
    event: Arc<Event>,
    relays: BTreeMap<RelayUrl, Option<Timestamp>>,
}

/// Receives a full event record.
pub type EventRecordCallback = Arc<dyn Fn(EventRecord) + Send + Sync>;

/// An event and the relay URLs available for admission decisions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventWithRelays {
    pub event: Arc<Event>,
    pub relays: BTreeSet<RelayUrl>,
}

impl From<EventRecord> for EventWithRelays {
    fn from(record: EventRecord) -> Self {
        Self {
            event: record.event,
            relays: record.relays.into_keys().collect(),
        }
    }
}

/// A fully resolved change. Receivers apply it by ID and interpret nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventChange {
    /// The arriving event and its relay URLs. Absent when the change only removes or replaces
    /// (expiry, a deletion of a stored event). Never an event that is already deleted or expired.
    pub event: Option<EventWithRelays>,
    /// `event` is an older version of its coordinate than the current one. Only an `ids` filter
    /// naming it accepts it.
    pub superseded: bool,
    /// Versions `event` supersedes. An `ids` filter naming one keeps it.
    pub replaces: Vec<EventId>,
    /// Events that are deleted or expired: always IDs, already author-checked.
    pub deletes: Vec<EventId>,
}

/// Receives each `EventChange` as it is produced, so a caller can react to admitted
/// records, replacements and removals without polling.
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
    /// Pairs an event with what's known about its relays. A missing relay
    /// entry means unknown, `None` means the relay is an intended destination not
    /// yet confirmed, and `Some(timestamp)` means the relay reported the event at
    /// that time.
    pub fn new(event: Arc<Event>, relays: BTreeMap<RelayUrl, Option<Timestamp>>) -> Self {
        Self { event, relays }
    }

    /// The event this record carries.
    pub fn event(&self) -> &Arc<Event> {
        &self.event
    }

    /// The id of the event this record carries, same as `event().id`.
    pub fn id(&self) -> EventId {
        self.event.id
    }

    /// Intended relay destinations and the times relays reported this event.
    pub fn relays(&self) -> &BTreeMap<RelayUrl, Option<Timestamp>> {
        &self.relays
    }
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

impl DeletionTarget {
    pub fn applies(&self, event: &Event) -> bool {
        match self {
            Self::Id { id, author } => *id == event.id && *author == event.pubkey,
            Self::Coordinate { coordinate, before } => {
                event.created_at <= *before && event.coordinate().as_ref() == Some(coordinate)
            }
        }
    }
}

/// Interprets author-qualified ID targets and valid same-author coordinate targets.
pub fn deletion_targets(event: &Event) -> Vec<DeletionTarget> {
    if event.kind != Kind::EventDeletion {
        return Vec::new();
    }
    event
        .tags
        .event_ids()
        .map(|id| DeletionTarget::Id {
            id,
            author: event.pubkey,
        })
        .chain(
            event
                .tags
                .coordinates()
                .filter(|c| c.public_key == event.pubkey)
                .map(|coordinate| DeletionTarget::Coordinate {
                    coordinate,
                    before: event.created_at,
                }),
        )
        .collect()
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
pub fn replaces(candidate: &Event, held: &Event) -> bool {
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

/// Combines records and explicit decisions and selects matching current events, newest first.
/// Explicit ids retain replaced events; deletion and expiry still apply. Relay admission
/// precedes each filter's limit, and matching several filters includes an id only once.
pub fn select_records(
    input: Vec<EventRecord>,
    filters: &[Filter],
    admitted_relays: Option<&BTreeSet<RelayUrl>>,
    replaced: &BTreeSet<EventId>,
    removed: &BTreeSet<EventId>,
) -> Vec<EventRecord> {
    let mut records = BTreeMap::<EventId, EventRecord>::new();
    for record in input {
        records
            .entry(record.id())
            .and_modify(|held| merge_record(held, &record))
            .or_insert(record);
    }
    let mut latest = BTreeMap::<Coordinate, EventRank>::new();
    for record in records.values() {
        if let Some(coordinate) = record.event().coordinate() {
            latest
                .entry(coordinate)
                .and_modify(|latest| {
                    if EventRank::of(record.event()).newer_than(*latest) {
                        *latest = EventRank::of(record.event());
                    }
                })
                .or_insert_with(|| EventRank::of(record.event()));
        }
    }
    let mut records: Vec<_> = records
        .into_values()
        .filter(|record| {
            !expired(record.event(), Timestamp::now())
                && !removed.contains(&record.id())
                && admitted_relays
                    .is_none_or(|relays| record.relays().keys().any(|relay| relays.contains(relay)))
        })
        .collect();
    records.sort_by(|left, right| {
        right
            .event()
            .created_at
            .cmp(&left.event().created_at)
            .then_with(|| left.id().cmp(&right.id()))
    });
    let mut included = BTreeSet::new();
    for filter in filters {
        included.extend(
            records
                .iter()
                .filter(|record| {
                    matches_filter(record.event(), filter)
                        && (filter
                            .ids
                            .as_ref()
                            .is_some_and(|ids| ids.contains(&record.id()))
                            || (!replaced.contains(&record.id())
                                && !record.event().coordinate().is_some_and(|coordinate| {
                                    latest.get(&coordinate).is_some_and(|newer| {
                                        newer.newer_than(EventRank::of(record.event()))
                                    })
                                })))
                })
                .take(filter.limit.unwrap_or(usize::MAX))
                .map(EventRecord::id),
        );
    }
    records
        .into_iter()
        .filter(|record| included.contains(&record.id()))
        .collect()
}

/// Returns whether an event matches one NIP-01 filter, ignoring its limit.
pub fn matches_filter(event: &Event, filter: &Filter) -> bool {
    if filter.generic_tags.is_empty() {
        matches_fields(event, filter)
    } else {
        PreparedEvent::new(event).matches(filter)
    }
}

/// Borrows an event and prepares its searchable tag values once for repeated filter matching.
pub struct PreparedEvent<'a> {
    event: &'a Event,
    tags: BTreeMap<SingleLetterTag, BTreeSet<&'a str>>,
}

impl<'a> PreparedEvent<'a> {
    /// Prepares the event's single-letter tag names and first values.
    pub fn new(event: &'a Event) -> Self {
        let mut tags = BTreeMap::<SingleLetterTag, BTreeSet<&str>>::new();
        for tag in event.tags.iter() {
            if let (Some(letter), Some(content)) = (tag.single_letter_tag(), tag.content()) {
                tags.entry(letter).or_default().insert(content);
            }
        }
        Self { event, tags }
    }

    /// Returns searchable tag names and values for candidate lookup.
    pub fn tag_values(&self) -> impl Iterator<Item = (SingleLetterTag, &'a str)> + '_ {
        self.tags
            .iter()
            .flat_map(|(letter, values)| values.iter().map(move |value| (*letter, *value)))
    }

    /// Matches one NIP-01 filter using the prepared tags, ignoring the filter's limit.
    pub fn matches(&self, filter: &Filter) -> bool {
        matches_fields(self.event, filter)
            && filter.generic_tags.iter().all(|(letter, values)| {
                self.tags.get(letter).is_some_and(|contents| {
                    values.iter().any(|value| contents.contains(value.as_str()))
                })
            })
    }
}

fn matches_fields(event: &Event, filter: &Filter) -> bool {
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
    fn signature_can_arrive_after_the_event() {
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
    fn newer_coordinate_version_replaces_the_older_one() {
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, []);
        let new = event(&keys, Kind::Metadata, 2, []);

        assert!(replaces(&new, &old));
        assert!(!replaces(&old, &new));
    }

    #[test]
    fn ordinary_replaceable_coordinates_ignore_an_incidental_d_tag() {
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, [Tag::identifier("old")]);
        let new = event(&keys, Kind::Metadata, 2, [Tag::identifier("new")]);

        assert_eq!(old.coordinate(), new.coordinate());
        assert!(replaces(&new, &old));
    }

    #[test]
    fn prepared_matching_reuses_tag_values_and_preserves_filter_bounds() {
        let keys = Keys::generate();
        let event = event(
            &keys,
            Kind::TextNote,
            10,
            [
                Tag::hashtag("rust"),
                Tag::hashtag("nostr"),
                Tag::hashtag("rust"),
            ],
        );
        let prepared = PreparedEvent::new(&event);
        assert!(
            prepared.matches(
                &Filter::new()
                    .author(keys.public_key())
                    .hashtags(["other", "rust"])
            )
        );
        assert!(
            prepared.matches(
                &Filter::new()
                    .since(Timestamp::from_secs(10))
                    .until(Timestamp::from_secs(10))
                    .limit(0)
            )
        );
        assert!(!prepared.matches(&Filter::new().since(Timestamp::from_secs(11))));
        assert!(!prepared.matches(&Filter::new().hashtag("missing")));
        assert_eq!(
            prepared
                .tag_values()
                .map(|(_, value)| value)
                .collect::<Vec<_>>(),
            vec!["nostr", "rust"]
        );
    }
}
