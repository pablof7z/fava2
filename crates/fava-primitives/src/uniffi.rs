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

::uniffi::custom_type!(Timestamp, u64, {
    try_lift: |secs| Ok(Timestamp::from_secs(secs)),
    lower: |timestamp| timestamp.as_secs(),
});

// Keys, ids, signatures and relay URLs are objects, built only by a parser that throws, so Swift
// has a distinct type for each and no way to hold a malformed one. `Nip19` and `Coordinate` carry
// them by value.
fava_uniffi::by_value!(EventId, PublicKey, Signature, RelayUrl);

/// A hex value's Swift constructor and text.
macro_rules! hex_object {
    ($($name:ident),+) => {$(
        #[fava_uniffi::export]
        impl $name {
            #[uniffi::constructor(name = "fromHex")]
            fn uniffi_from_hex(text: String) -> Result<Self, Arc<ParseError>> {
                Self::from_hex(&text).map_err(Arc::new)
            }

            #[uniffi::method(name = "toHex")]
            fn uniffi_to_hex(&self) -> String {
                self.to_hex()
            }
        }
    )+};
}

hex_object!(EventId, PublicKey, Signature);

#[fava_uniffi::export]
impl RelayUrl {
    #[uniffi::constructor(name = "parse")]
    fn uniffi_parse(text: String) -> Result<Self, Arc<ParseError>> {
        Self::parse(&text).map_err(Arc::new)
    }

    #[uniffi::method(name = "asStr")]
    fn uniffi_as_str(&self) -> String {
        self.as_str().to_owned()
    }
}

#[fava_uniffi::export(name = "isReplaceable")]
fn uniffi_is_replaceable(kind: u16) -> bool {
    is_replaceable(kind)
}

#[fava_uniffi::export(name = "isEphemeral")]
fn uniffi_is_ephemeral(kind: u16) -> bool {
    is_ephemeral(kind)
}

#[fava_uniffi::export(name = "isAddressable")]
fn uniffi_is_addressable(kind: u16) -> bool {
    is_addressable(kind)
}

#[fava_uniffi::export]
impl ParseError {
    #[uniffi::method(name = "description")]
    fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export]
impl Event {
    /// Reads an event object. Verification is separate from decoding.
    #[uniffi::constructor(name = "fromJSON")]
    fn uniffi_from_json(text: String) -> Result<Arc<Self>, Arc<ParseError>> {
        serde_json::from_str(&text)
            .map(Arc::new)
            .map_err(|_| Arc::new(ParseError::new("malformed event JSON")))
    }

    /// The event object in Nostr's JSON format.
    #[uniffi::method(name = "json")]
    fn uniffi_json(&self) -> String {
        serde_json::to_string(self).expect("serializing a Nostr event does not fail")
    }

    #[uniffi::method(name = "id")]
    fn uniffi_id(&self) -> EventId {
        self.id
    }

    #[uniffi::method(name = "pubkey")]
    fn uniffi_pubkey(&self) -> PublicKey {
        self.pubkey
    }

    #[uniffi::method(name = "createdAt")]
    fn uniffi_created_at(&self) -> Timestamp {
        self.created_at
    }

    #[uniffi::method(name = "kind")]
    fn uniffi_kind(&self) -> u16 {
        self.kind
    }

    /// Each tag as its values, name first.
    #[uniffi::method(name = "tags")]
    fn uniffi_tags(&self) -> Vec<Vec<String>> {
        self.tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }

    #[uniffi::method(name = "content")]
    fn uniffi_content(&self) -> String {
        self.content.clone()
    }

    #[uniffi::method(name = "sig")]
    fn uniffi_sig(&self) -> Option<Signature> {
        self.sig
    }

    #[uniffi::method(name = "coordinate")]
    fn uniffi_coordinate(&self) -> Option<Coordinate> {
        self.coordinate()
    }

    #[uniffi::method(name = "computeId")]
    fn uniffi_compute_id(&self) -> EventId {
        self.compute_id()
    }

    #[uniffi::method(name = "verify")]
    fn uniffi_verify(&self) -> Result<(), VerifyError> {
        self.verify()
    }
}
