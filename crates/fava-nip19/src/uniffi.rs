//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava_primitives::{Event, PublicKey};
use fava_uniffi::PrivateKeyBytes;

use crate::{Nip19, Nip27Reference, decode, encode, nip27_references};

// The name the type has in Swift, where `Error` is the standard protocol.
type Nip19Error = crate::Error;

// `Nip19::Nsec` holds `[u8; 32]`, which `fava_uniffi::PrivateKeyBytes` carries as `Data`.
::uniffi::use_remote_type!(fava_uniffi::PrivateKeyBytes);

#[fava_uniffi::export]
impl Nip19Error {
    #[uniffi::method(name = "description")]
    fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export(name = "encode")]
fn uniffi_encode(value: Nip19) -> Result<String, Arc<Nip19Error>> {
    encode(&value).map_err(Arc::new)
}

#[fava_uniffi::export(name = "decode")]
fn uniffi_decode(text: String) -> Result<Nip19, Arc<Nip19Error>> {
    decode(&text).map_err(Arc::new)
}

#[fava_uniffi::export(name = "encodeEvent")]
fn uniffi_encode_event(event: &Arc<Event>, relays: Vec<String>) -> Result<String, Arc<Nip19Error>> {
    Nip19::encode_event(event, relays).map_err(Arc::new)
}

#[fava_uniffi::export(name = "encodePubkey")]
fn uniffi_encode_pubkey(
    public_key: PublicKey,
    relays: Vec<String>,
) -> Result<String, Arc<Nip19Error>> {
    Nip19::encode_pubkey(&public_key, relays).map_err(Arc::new)
}

/// Finds typed public Nostr references and their UTF-8 spans in the original text.
#[fava_uniffi::export(name = "nip27References")]
fn uniffi_nip27_references(content: String) -> Vec<Nip27Reference> {
    nip27_references(&content)
}
