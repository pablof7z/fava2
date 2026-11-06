//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava_primitives::{Event, EventId, PublicKey};
use fava_uniffi::PrivateKeyBytes;

use crate::{Nip19, decode, encode};

// The name the type has in Swift, where `Error` is the standard protocol.
type Nip19Error = crate::Error;

::uniffi::use_remote_type!(fava_uniffi::PrivateKeyBytes);

#[::uniffi::remote(Enum)]
pub enum Nip19 {
    Npub(PublicKey),
    Nsec(PrivateKeyBytes),
    Note(EventId),
    Nprofile {
        public_key: PublicKey,
        relays: Vec<String>,
    },
    Nevent {
        id: EventId,
        relays: Vec<String>,
        author: Option<PublicKey>,
        kind: Option<u32>,
    },
    Naddr {
        identifier: String,
        public_key: PublicKey,
        kind: u32,
        relays: Vec<String>,
    },
    Nrelay(String),
}

#[fava_uniffi::export]
impl Nip19Error {
    #[uniffi::method(name = "description")]
    pub fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export(name = "encode")]
pub fn uniffi_encode(value: Nip19) -> Result<String, Arc<Nip19Error>> {
    encode(&value).map_err(Arc::new)
}

#[fava_uniffi::export(name = "decode")]
pub fn uniffi_decode(text: String) -> Result<Nip19, Arc<Nip19Error>> {
    decode(&text).map_err(Arc::new)
}

#[fava_uniffi::export(name = "encodeEvent")]
pub fn uniffi_encode_event(
    event: &Arc<Event>,
    relays: Vec<String>,
) -> Result<String, Arc<Nip19Error>> {
    Nip19::encode_event(event, relays).map_err(Arc::new)
}

#[fava_uniffi::export(name = "encodePubkey")]
pub fn uniffi_encode_pubkey(
    public_key: PublicKey,
    relays: Vec<String>,
) -> Result<String, Arc<Nip19Error>> {
    Nip19::encode_pubkey(&public_key, relays).map_err(Arc::new)
}
