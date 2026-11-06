//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! A [`Session`] is an object. `Session.signer(_:)` takes any signer object a signer crate
//! projects (`AnySigner`), because a signer is open to every crate and a UniFFI enum is not.

use std::sync::Arc;

use fava_primitives::PublicKey;
use fava_signer::{AnySigner, Signer};

use crate::Session;

#[fava_uniffi::export]
impl Session {
    /// Acts as the signer's key and signs with it.
    #[uniffi::constructor(name = "signer")]
    fn uniffi_signer(signer: Arc<dyn AnySigner>) -> Arc<Self> {
        let signer: Arc<dyn Signer> = signer;
        Arc::new(Self::from(signer))
    }

    /// Acts as this key and signs nothing.
    #[uniffi::constructor(name = "readOnly")]
    fn uniffi_read_only(key: PublicKey) -> Arc<Self> {
        Arc::new(Self::from(key))
    }

    /// The key this session acts as.
    #[uniffi::method(name = "publicKey")]
    fn uniffi_public_key(&self) -> PublicKey {
        self.public_key()
    }
}
