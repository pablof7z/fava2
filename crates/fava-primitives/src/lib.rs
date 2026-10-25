//! Nostr's values and the pure rules over them.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};

use nostr::prelude::{
    Coordinate, EventId, Filter, Kind, PublicKey, Signature, SingleLetterTag, Tags, Timestamp,
};
use serde::{Deserialize, Serialize};

mod builder;

pub use builder::EventBuilder;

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

    /// The id these fields hash to: SHA-256 over the NIP-01 serialization
    /// `[0, pubkey, created_at, kind, tags, content]`.
    pub fn compute_id(&self) -> EventId {
        compute_id(
            &self.pubkey,
            &self.created_at,
            &self.kind,
            &self.tags,
            &self.content,
        )
    }

    /// Checks that `id` is the hash of the fields and that `sig` is the author's BIP-340
    /// signature over it.
    pub fn verify(&self) -> Result<(), VerifyError> {
        if self.compute_id() != self.id {
            return Err(VerifyError::Id);
        }
        let signature = self.sig.ok_or(VerifyError::Unsigned)?;
        let public_key = self.pubkey.xonly().map_err(|_| VerifyError::Signature)?;
        let signature = secp256k1::schnorr::Signature::from_byte_array(signature.to_bytes());
        secp256k1::global::SECP256K1
            .verify_schnorr(&signature, self.id.as_bytes(), &public_key)
            .map_err(|_| VerifyError::Signature)
    }
}

pub(crate) fn compute_id(
    pubkey: &PublicKey,
    created_at: &Timestamp,
    kind: &Kind,
    tags: &Tags,
    content: &str,
) -> EventId {
    use sha2::{Digest, Sha256};
    let serialized = serde_json::to_vec(&(0u8, pubkey, created_at, kind, tags, content))
        .expect("serializing valid Nostr event fields does not fail");
    EventId::from_byte_array(Sha256::digest(serialized).into())
}

/// Why an event failed [`Event::verify`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// `id` is not the hash of the other fields.
    Id,
    /// The event has no signature.
    Unsigned,
    /// The signature is not the author's over `id`.
    Signature,
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Id => "event id does not match its fields",
            Self::Unsigned => "event has no signature",
            Self::Signature => "event signature is invalid",
        })
    }
}

impl std::error::Error for VerifyError {}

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
mod tests;
