//! Local-key signer implementation, isolated from Accounts ownership.

use std::sync::Arc;

use fava_accounts::{Signer, SignerAvailability, SignerError};
use nostr::prelude::{Event, Keys, PublicKey, SignEvent, UnsignedEvent};

#[derive(Debug, Clone)]
pub struct LocalSigner {
    keys: Arc<Keys>,
}

impl LocalSigner {
    pub fn new(keys: Keys) -> Self {
        Self {
            keys: Arc::new(keys),
        }
    }
}

impl Signer for LocalSigner {
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.keys
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}
