//! Local-key signer implementation.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava_nip19::Nip19;
use fava_primitives::{Event, PublicKey, Signature};
use fava_signer::{SignFuture, Signer, SignerError};
use secp256k1::{Keypair, SecretKey};

/// Signer backed by an in-process Nostr private key.
///
/// Use this only where the application intentionally owns key material. Remote
/// and hardware-backed signers should implement [`fava_signer::Signer`]
/// directly instead.
#[derive(Clone)]
pub struct LocalSigner {
    keypair: Arc<Keypair>,
    public_key: PublicKey,
}

impl std::fmt::Debug for LocalSigner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LocalSigner")
            .field("public_key", &self.public_key)
            .finish()
    }
}

impl LocalSigner {
    /// Generates a new random key.
    pub fn generate() -> Self {
        Self::from_keypair(Keypair::new(&mut secp256k1::rand::rng()))
    }

    /// The private key bytes, for an application that shows or stores it.
    pub fn private_key_bytes(&self) -> [u8; 32] {
        self.keypair.to_secret_bytes()
    }

    fn from_keypair(keypair: Keypair) -> Self {
        let (x_only, _) = keypair.x_only_public_key();
        Self {
            public_key: PublicKey::from_byte_array(x_only.to_byte_array()),
            keypair: Arc::new(keypair),
        }
    }
}

/// Why a key could not become a [`LocalSigner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error(&'static str);

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Error {}

/// Wraps 32 decoded private-key bytes, such as the output of `fava_nip49::decrypt`. Fails when
/// they are not a valid secp256k1 private key (all zeros, for example).
impl TryFrom<[u8; 32]> for LocalSigner {
    type Error = Error;

    fn try_from(bytes: [u8; 32]) -> Result<Self, Error> {
        let private_key = SecretKey::from_secret_bytes(bytes)
            .map_err(|_| Error("not a valid secp256k1 private key"))?;
        Ok(Self::from_keypair(Keypair::from_secret_key(&private_key)))
    }
}

/// Wraps a decoded `nsec`. Any other NIP-19 entity fails.
impl TryFrom<Nip19> for LocalSigner {
    type Error = Error;

    fn try_from(entity: Nip19) -> Result<Self, Error> {
        match entity {
            Nip19::Nsec(bytes) => Self::try_from(bytes),
            _ => Err(Error("NIP-19 entity is not an nsec")),
        }
    }
}

impl Signer for LocalSigner {
    /// Returns the wrapped key's public key.
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    /// Returns a future that is already complete with the BIP-340 signature over `event.id`, with
    /// fresh auxiliary randomness.
    ///
    /// # Arguments
    ///
    /// * `event` - finalized event whose author matches the wrapped public key; a different
    ///   author is refused
    fn signature(&self, event: &Event) -> SignFuture {
        let result = if event.pubkey != self.public_key {
            Err(SignerError::new(format!(
                "pubkey mismatch: signer is {}, event is authored by {}",
                self.public_key, event.pubkey
            )))
        } else {
            let signature = secp256k1::schnorr::sign(event.id.as_bytes(), &self.keypair);
            Ok(Signature::from_byte_array(signature.to_byte_array()))
        };
        Box::pin(std::future::ready(result))
    }
}

#[cfg(test)]
mod tests;
