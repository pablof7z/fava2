//! Nostr's values and the pure rules over them.
#![doc = include_str!("../README.md")]

use serde::{Deserialize, Serialize};

mod coordinate;
mod error;
mod filter;
pub mod filter_index;
mod hex;
mod ids;
mod kind;
mod mapping;
mod relay_url;
mod tag;
mod time;
#[cfg(feature = "uniffi")]
mod uniffi;
pub mod wire;

pub use coordinate::Coordinate;
pub use error::ParseError;
pub use filter::{FilterSnapshot, FilterTagMask, PreparedEvent, matches_filter};
pub use filter_index::FilterIndex;
pub use ids::{EventId, PublicKey, Signature};
pub use kind::{
    KIND_AUTH, KIND_COMMENT, KIND_CONTACT_LIST, KIND_EVENT_DELETION, KIND_GENERIC_REPOST,
    KIND_METADATA, KIND_RELAY_LIST, KIND_REPOST, KIND_TEXT_NOTE, is_addressable, is_ephemeral,
    is_replaceable,
};
pub use mapping::{authors, coordinates, event_ids, hashtags, identifier, ids, public_keys};
pub use relay_url::RelayUrl;
pub use tag::{SingleLetterTag, Tag, Tags};
pub use time::Timestamp;
pub use wire::{
    ClientMessage, RelayMessage, WireError, decode_client_message, decode_relay_message,
    encode_client_message, encode_relay_message,
};

/// A Nostr event. A locally created event may not have its signature yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct Event {
    /// The event id: a hash over the signed fields, fixed once the event is created.
    pub id: EventId,
    /// The author's public key.
    pub pubkey: PublicKey,
    /// When the author created the event.
    pub created_at: Timestamp,
    /// The event kind, which decides whether it is ordinary, replaceable or addressable.
    pub kind: u16,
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
        is_replaceable(self.kind)
            .then(|| Coordinate {
                kind: self.kind,
                public_key: self.pubkey,
                identifier: String::new(),
            })
            .or_else(|| {
                is_addressable(self.kind).then(|| Coordinate {
                    kind: self.kind,
                    public_key: self.pubkey,
                    identifier: mapping::identifier(self).unwrap_or_default(),
                })
            })
    }

    /// The id these fields hash to: SHA-256 over the NIP-01 serialization
    /// `[0, pubkey, created_at, kind, tags, content]`.
    pub fn compute_id(&self) -> EventId {
        compute_id(
            &self.pubkey,
            &self.created_at,
            self.kind,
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
        secp256k1::schnorr::verify(&signature, self.id.as_bytes(), &public_key)
            .map_err(|_| VerifyError::Signature)
    }
}

/// An event and the plaintext of its encrypted content, as `fava.decrypt` returns it. The event is
/// left as it is: its content stays the ciphertext.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decrypted {
    /// The event, its content still the ciphertext.
    pub event: Event,
    /// The decrypted content.
    pub plaintext: String,
}

/// SHA-256 over the NIP-01 serialization `[0, pubkey, created_at, kind, tags, content]`.
pub fn compute_id(
    pubkey: &PublicKey,
    created_at: &Timestamp,
    kind: u16,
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
#[cfg_attr(feature = "uniffi", derive(::uniffi::Error), uniffi(flat_error))]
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

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
