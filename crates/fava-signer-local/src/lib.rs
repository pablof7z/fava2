//! Local-key signer implementation, isolated from Accounts ownership.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava_accounts::{Signer, SignerAvailability, SignerError};
use nostr::prelude::{Event, Keys, PublicKey, SignEvent, UnsignedEvent};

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
    /// Wraps application-owned Nostr keys as an Accounts signer.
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

    /// Signs the supplied event with the wrapped key pair.
    ///
    /// # Arguments
    ///
    /// * `event` - unsigned event whose author matches the wrapped public key
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.keys
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}
