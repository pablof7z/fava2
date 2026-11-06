//! Local-key signer implementation.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava_nip19::Nip19;
use fava_primitives::{Event, PublicKey, Signature};
use fava_signer::{Encryption, Signer, SignerError, SignerFuture};
use secp256k1::{Keypair, SecretKey};

mod nip04;
mod nip44;
#[cfg(feature = "uniffi")]
mod uniffi;

/// Signer backed by an in-process Nostr private key.
///
/// Use this only where the application intentionally owns key material. Remote
/// and hardware-backed signers should implement [`fava_signer::Signer`]
/// directly instead.
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct LocalSigner {
    keypair: Arc<Keypair>,
    public_key: PublicKey,
    nip04: Nip04,
    nip44: Nip44,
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
        let keypair = Arc::new(keypair);
        Self {
            public_key: PublicKey::from_byte_array(x_only.to_byte_array()),
            nip04: Nip04(keypair.clone()),
            nip44: Nip44(keypair.clone()),
            keypair,
        }
    }
}

/// Why a key could not become a [`LocalSigner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Swift's own `Error` protocol takes the name `Error`.
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    uniffi(name = "LocalSignerError")
)]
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
    fn signature(&self, event: &Event) -> SignerFuture<Signature> {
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

    /// Returns the NIP-04 encryption under this key.
    fn nip04(&self) -> Option<&dyn Encryption> {
        Some(&self.nip04)
    }

    /// Returns the NIP-44 version 2 encryption under this key.
    fn nip44(&self) -> Option<&dyn Encryption> {
        Some(&self.nip44)
    }
}

/// The x coordinate of the ECDH point between `keypair` and `peer`, unhashed, as both NIPs use it.
fn shared_x(keypair: &Keypair, peer: PublicKey) -> Result<[u8; 32], SignerError> {
    let peer = peer
        .xonly()
        .map_err(|_| SignerError::new("peer public key is not a point on the curve"))?;
    let peer = secp256k1::PublicKey::from_x_only_public_key(peer, secp256k1::Parity::Even);
    let point = secp256k1::ecdh::shared_secret_point(&peer, &keypair.secret_key());
    Ok(point[..32].try_into().expect("slice is 32 bytes"))
}

fn random<const N: usize>() -> Result<[u8; N], SignerError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes)
        .map_err(|_| SignerError::new("operating system entropy is unavailable"))?;
    Ok(bytes)
}

/// NIP-04 under a local key.
#[derive(Clone)]
struct Nip04(Arc<Keypair>);

impl Encryption for Nip04 {
    fn encrypt(&self, peer: PublicKey, plaintext: &str) -> SignerFuture<String> {
        let result =
            shared_x(&self.0, peer).and_then(|key| Ok(nip04::encrypt(&key, random()?, plaintext)));
        Box::pin(std::future::ready(result))
    }

    fn decrypt(&self, peer: PublicKey, ciphertext: &str) -> SignerFuture<String> {
        let result = shared_x(&self.0, peer).and_then(|key| nip04::decrypt(&key, ciphertext));
        Box::pin(std::future::ready(result))
    }
}

/// NIP-44 version 2 under a local key.
#[derive(Clone)]
struct Nip44(Arc<Keypair>);

impl Encryption for Nip44 {
    fn encrypt(&self, peer: PublicKey, plaintext: &str) -> SignerFuture<String> {
        let result = shared_x(&self.0, peer)
            .and_then(|key| nip44::encrypt(&nip44::conversation_key(&key), random()?, plaintext));
        Box::pin(std::future::ready(result))
    }

    fn decrypt(&self, peer: PublicKey, ciphertext: &str) -> SignerFuture<String> {
        let result = shared_x(&self.0, peer)
            .and_then(|key| nip44::decrypt(&nip44::conversation_key(&key), ciphertext));
        Box::pin(std::future::ready(result))
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
