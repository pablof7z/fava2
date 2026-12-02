//! The `EncryptionStore` trait: decrypted payloads kept so each is decrypted once.
#![doc = include_str!("../README.md")]

use fava_primitives::PublicKey;

/// Decrypted payloads, each kept under the reader's key, the peer's key and the ciphertext, so a
/// payload is decrypted once and another account on the device cannot read it by decrypting the
/// same event.
///
/// An app gives one to `FavaBuilder::encryption_store`; without one every decryption asks the
/// signer. How the store is opened (a directory, a keychain, a store unlocked with biometrics) is
/// the adapter's.
pub trait EncryptionStore: Send + Sync + 'static {
    /// The plaintext kept for `ciphertext` between `reader` and `peer`, `None` when none is kept.
    ///
    /// # Arguments
    ///
    /// * `reader` - the account that decrypts
    /// * `peer` - the other party; the reader's own key for content only it reads
    /// * `ciphertext` - the NIP-04 or NIP-44 payload text
    fn plaintext(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str) -> Option<String>;

    /// Keeps `plaintext` for `ciphertext` between `reader` and `peer`. A store that cannot keep it
    /// drops it: the next decryption asks the signer again.
    ///
    /// # Arguments
    ///
    /// * `reader` - the account that decrypted or encrypted
    /// * `peer` - the other party; the reader's own key for content only it reads
    /// * `ciphertext` - the NIP-04 or NIP-44 payload text
    /// * `plaintext` - its decrypted text
    fn record(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str, plaintext: &str);
}
