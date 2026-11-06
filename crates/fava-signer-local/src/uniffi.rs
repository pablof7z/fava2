//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! The app keeps the key where it likes: `privateKeyBytes()` is what it saves, and
//! `LocalSigner.fromPrivateKeyBytes(_:)` is what it logs in with at launch.

use std::sync::Arc;

use fava_primitives::PublicKey;
use fava_signer::{AnySigner, Signer};
use fava_uniffi::PrivateKeyBytes;

use crate::LocalSigner;

// The name the type has in Swift, where `Error` is the standard protocol.
type LocalSignerError = crate::Error;

#[fava_uniffi::export]
impl LocalSignerError {
    #[uniffi::method(name = "description")]
    fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export]
impl LocalSigner {
    /// A new random key.
    #[uniffi::constructor(name = "generate")]
    fn uniffi_generate() -> Arc<Self> {
        Arc::new(Self::generate())
    }

    /// The signer for 32 private-key bytes; fails when they are not a valid secp256k1 key.
    #[uniffi::constructor(name = "fromPrivateKeyBytes")]
    fn uniffi_from_private_key_bytes(
        bytes: PrivateKeyBytes,
    ) -> Result<Arc<Self>, Arc<LocalSignerError>> {
        Self::try_from(bytes).map(Arc::new).map_err(Arc::new)
    }

    /// The private key bytes, for an application that shows or stores them.
    #[uniffi::method(name = "privateKeyBytes")]
    fn uniffi_private_key_bytes(&self) -> PrivateKeyBytes {
        self.private_key_bytes()
    }

    /// The public key this signer signs as.
    #[uniffi::method(name = "publicKey")]
    fn uniffi_public_key(&self) -> PublicKey {
        Signer::public_key(self)
    }

    /// This signer as the signer a session takes (`Session.signer`).
    #[uniffi::method(name = "signer")]
    fn uniffi_signer(&self) -> Arc<dyn AnySigner> {
        Arc::new(self.clone())
    }
}

impl AnySigner for LocalSigner {}

// `PrivateKeyBytes` is `fava_uniffi`'s custom type.
::uniffi::use_remote_type!(fava_uniffi::PrivateKeyBytes);
