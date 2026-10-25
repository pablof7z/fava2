//! Local-key signer implementation, isolated from fava-accounts ownership.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava_accounts::{Signer, SignerAvailability, SignerError};
use fava_primitives::Event;
use nostr::prelude::{PublicKey, Signature};
use secp256k1::rand::rngs::OsRng;
use secp256k1::{Keypair, SECP256K1, SecretKey};

/// Signer backed by an in-process Nostr secret key.
///
/// Use this only where the application intentionally owns key material. Remote
/// and hardware-backed signers should implement [`fava_accounts::Signer`]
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
        Self::from_keypair(Keypair::new(SECP256K1, &mut OsRng))
    }

    /// Wraps the secret key `bytes`, or `None` when they are not a valid secp256k1 secret key.
    pub fn from_secret_bytes(bytes: [u8; 32]) -> Option<Self> {
        SecretKey::from_byte_array(&bytes)
            .ok()
            .map(|secret| Self::from_keypair(Keypair::from_secret_key(SECP256K1, &secret)))
    }

    /// The secret key, for an application that shows or stores it.
    pub fn secret_bytes(&self) -> [u8; 32] {
        self.keypair.secret_bytes()
    }

    fn from_keypair(keypair: Keypair) -> Self {
        let (x_only, _) = keypair.x_only_public_key();
        Self {
            public_key: PublicKey::from_byte_array(x_only.serialize()),
            keypair: Arc::new(keypair),
        }
    }
}

impl Signer for LocalSigner {
    /// Returns the wrapped key's public key.
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    /// Reports that in-process keys are immediately available.
    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    /// Returns the BIP-340 signature over `event.id`, with fresh auxiliary randomness.
    ///
    /// # Arguments
    ///
    /// * `event` - finalized event whose author matches the wrapped public key
    fn sign(&self, event: &Event) -> Result<Signature, SignerError> {
        let signature = SECP256K1.sign_schnorr(event.id.as_bytes(), &self.keypair);
        Ok(Signature::from_byte_array(signature.to_byte_array()))
    }
}

#[cfg(test)]
mod tests;
