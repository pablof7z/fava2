//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! Keys, ids, signatures, timestamps and relay URLs cross as values (hex and URL text, seconds).
//! An [`Event`] crosses as a handle whose fields Swift reads one call at a time.

use std::sync::Arc;

#[cfg(test)]
mod tests;

use crate::{
    Coordinate, Event, EventId, ParseError, PublicKey, RelayUrl, Signature, Timestamp, VerifyError,
    is_addressable, is_ephemeral, is_replaceable,
};

::uniffi::custom_type!(EventId, String, {
    try_lift: |hex| Ok(EventId::from_hex(&hex)?),
    lower: |id| id.to_hex(),
});

::uniffi::custom_type!(PublicKey, String, {
    try_lift: |hex| Ok(PublicKey::from_hex(&hex)?),
    lower: |key| key.to_hex(),
});

::uniffi::custom_type!(Signature, String, {
    try_lift: |hex| Ok(Signature::from_hex(&hex)?),
    lower: |signature| signature.to_hex(),
});

::uniffi::custom_type!(Timestamp, u64, {
    try_lift: |secs| Ok(Timestamp::from_secs(secs)),
    lower: |timestamp| timestamp.as_secs(),
});

::uniffi::custom_type!(RelayUrl, String, {
    try_lift: |text| Ok(RelayUrl::parse(&text)?),
    lower: |url| url.as_str().to_owned(),
});

#[fava_uniffi::export(name = "publicKeyFromHex")]
pub fn uniffi_public_key_from_hex(text: String) -> Result<PublicKey, Arc<ParseError>> {
    PublicKey::from_hex(&text).map_err(Arc::new)
}

#[fava_uniffi::export(name = "eventIdFromHex")]
pub fn uniffi_event_id_from_hex(text: String) -> Result<EventId, Arc<ParseError>> {
    EventId::from_hex(&text).map_err(Arc::new)
}

#[fava_uniffi::export(name = "signatureFromHex")]
pub fn uniffi_signature_from_hex(text: String) -> Result<Signature, Arc<ParseError>> {
    Signature::from_hex(&text).map_err(Arc::new)
}

#[fava_uniffi::export(name = "relayUrl")]
pub fn uniffi_relay_url(text: String) -> Result<RelayUrl, Arc<ParseError>> {
    RelayUrl::parse(&text).map_err(Arc::new)
}

#[fava_uniffi::export(name = "isReplaceable")]
pub fn uniffi_is_replaceable(kind: u16) -> bool {
    is_replaceable(kind)
}

#[fava_uniffi::export(name = "isEphemeral")]
pub fn uniffi_is_ephemeral(kind: u16) -> bool {
    is_ephemeral(kind)
}

#[fava_uniffi::export(name = "isAddressable")]
pub fn uniffi_is_addressable(kind: u16) -> bool {
    is_addressable(kind)
}

#[fava_uniffi::export]
impl ParseError {
    #[uniffi::method(name = "description")]
    pub fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export]
impl Event {
    #[uniffi::method(name = "id")]
    pub fn uniffi_id(&self) -> EventId {
        self.id
    }

    #[uniffi::method(name = "pubkey")]
    pub fn uniffi_pubkey(&self) -> PublicKey {
        self.pubkey
    }

    #[uniffi::method(name = "createdAt")]
    pub fn uniffi_created_at(&self) -> Timestamp {
        self.created_at
    }

    #[uniffi::method(name = "kind")]
    pub fn uniffi_kind(&self) -> u16 {
        self.kind
    }

    /// Each tag as its values, name first.
    #[uniffi::method(name = "tags")]
    pub fn uniffi_tags(&self) -> Vec<Vec<String>> {
        self.tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }

    #[uniffi::method(name = "content")]
    pub fn uniffi_content(&self) -> String {
        self.content.clone()
    }

    #[uniffi::method(name = "sig")]
    pub fn uniffi_sig(&self) -> Option<Signature> {
        self.sig
    }

    #[uniffi::method(name = "coordinate")]
    pub fn uniffi_coordinate(&self) -> Option<Coordinate> {
        self.coordinate()
    }

    #[uniffi::method(name = "computeId")]
    pub fn uniffi_compute_id(&self) -> EventId {
        self.compute_id()
    }

    #[uniffi::method(name = "verify")]
    pub fn uniffi_verify(&self) -> Result<(), VerifyError> {
        self.verify()
    }
}
