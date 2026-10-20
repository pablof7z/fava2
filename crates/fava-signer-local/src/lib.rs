//! Local-key signer implementation, isolated from fava-accounts ownership.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava_accounts::{Signer, SignerAvailability, SignerError};
use nostr::prelude::{Keys, PublicKey, UnsignedEvent};

/// Signer backed by an in-process Nostr key pair.
///
/// Use this only where the application intentionally owns key material. Remote
/// and hardware-backed signers should implement [`fava_accounts::Signer`]
/// directly instead.
#[derive(Debug, Clone)]
pub struct LocalSigner {
    keys: Arc<Keys>,
}

impl LocalSigner {
    /// Wraps application-owned Nostr keys as a fava-accounts signer.
    ///
    /// # Arguments
    ///
    /// * `keys` - key pair that signs every event accepted by this signer
    pub fn new(keys: Keys) -> Self {
        Self {
            keys: Arc::new(keys),
        }
    }
}

impl Signer for LocalSigner {
    /// Returns the wrapped keys' public key.
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    /// Reports that in-process keys are immediately available.
    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    /// Returns the wrapped key pair's signature for the supplied event.
    ///
    /// # Arguments
    ///
    /// * `event` - finalized event whose author matches the wrapped public key
    fn sign(&self, event: UnsignedEvent) -> Result<String, SignerError> {
        Ok(self
            .keys
            .sign_schnorr(
                event
                    .id
                    .expect("LocalSigner receives finalized events")
                    .as_bytes(),
            )
            .to_string())
    }
}
