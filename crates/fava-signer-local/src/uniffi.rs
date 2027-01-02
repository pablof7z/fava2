//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! The app keeps the key where it likes: `privateKeyBytes()` is what it saves, and
//! `LocalSigner.fromPrivateKeyBytes(_:)` is what it logs in with at launch.

use std::{str::FromStr, sync::Arc};

use fava_primitives::PublicKey;
use fava_signer::{AnySigner, Signer};
use fava_uniffi::PrivateKeyBytes;
use secp256k1::SecretKey;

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

    /// The local signer for a hex-encoded secret key or NIP-19 nsec.
    #[uniffi::constructor(name = "fromSecretKey")]
    fn uniffi_from_secret_key(text: String) -> Result<Arc<Self>, Arc<LocalSignerError>> {
        let text = text.trim();
        let signer = if let Ok(key) = SecretKey::from_str(text) {
            Ok(Self::from_keypair(secp256k1::Keypair::from_secret_key(&key)))
        } else {
            fava_nip19::decode(text)
                .map_err(|_| crate::Error("not a valid nsec or hex secret key"))
                .and_then(Self::try_from)
        };
        signer.map(Arc::new).map_err(Arc::new)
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

#[test]
fn the_same_secret_in_nsec_and_hex_imports_the_same_signer() {
    let hex = format!("{:064x}", 3);
    let signer = LocalSigner::uniffi_from_secret_key(hex).unwrap();
    let nsec = fava_nip19::encode(&Nip19::Nsec(signer.private_key_bytes())).unwrap();
    let imported = LocalSigner::uniffi_from_secret_key(nsec).unwrap();
    assert_eq!(imported.public_key(), signer.public_key());

    let npub = fava_nip19::encode(&Nip19::Npub(signer.public_key())).unwrap();
    assert!(LocalSigner::uniffi_from_secret_key(npub).is_err());
    assert!(LocalSigner::uniffi_from_secret_key("0".repeat(64)).is_err());
}
