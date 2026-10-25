//! Nostr's values and the pure rules over them.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};

use nostr::prelude::{
    Coordinate, EventId, Filter, Kind, PublicKey, Signature, SingleLetterTag, Tags, Timestamp,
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
    /// deadline.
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
    fn ordinary_replaceable_coordinates_ignore_an_incidental_d_tag() {
        let keys = Keys::generate();
        let old = event(&keys, Kind::Metadata, 1, [Tag::identifier("old")]);
        let new = event(&keys, Kind::Metadata, 2, [Tag::identifier("new")]);

        assert_eq!(old.coordinate(), new.coordinate());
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
