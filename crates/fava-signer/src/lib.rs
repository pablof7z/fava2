//! The `Signer` trait, its encryption parts, and signing and encryption errors.
#![doc = include_str!("../README.md")]

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_event_builder::{BuildError, Encryptor, EventBuilder};
use fava_primitives::{Event, PublicKey, Signature, is_addressable, is_replaceable};

/// The future every asynchronous signer operation returns: [`Signer::signature`],
/// [`Encryption::encrypt`] and [`Encryption::decrypt`].
pub type SignerFuture<T> = Pin<Box<dyn Future<Output = Result<T, SignerError>> + Send + 'static>>;

/// A signing identity. The object always exists; an operation may not be fulfillable right now
/// (a remote signer that is offline), and then the signer owns that waiting.
pub trait Signer: Send + Sync + 'static {
    /// Returns the public key this signer signs as.
    fn public_key(&self) -> PublicKey;

    /// Returns the signature over a finalized event authored by this signer's public key. An
    /// event whose `pubkey` differs from [`Signer::public_key`] is refused with a
    /// [`SignerError`].
    ///
    /// The future stays pending while the signer cannot answer (a remote signer that is
    /// offline) and shows that through the signer's own reachability; `Err` is a final refusal.
    /// Dropping the future abandons the request.
    ///
    /// # Arguments
    ///
    /// * `event` - finalized event; the signature is BIP-340 over `event.id`
    fn signature(&self, event: &Event) -> SignerFuture<Signature>;

    /// Returns the signer's NIP-04 encryption, or `None` when it has none. Asking is the
    /// capability check: a caller that needs NIP-04 refuses at once on `None`.
    fn nip04(&self) -> Option<&dyn Encryption> {
        None
    }

    /// Returns the signer's NIP-44 (version 2) encryption, or `None` when it has none. Asking is
    /// the capability check: a caller that needs NIP-44 refuses at once on `None`.
    fn nip44(&self) -> Option<&dyn Encryption> {
        None
    }

    /// Finalizes `draft` as this signer and returns the signed event. An [`Event`] or `&Event`
    /// becomes a fresh draft: its author, creation time, id and signature are cleared and its
    /// kind, tags and content kept. Fields set explicitly on an [`EventBuilder`] follow
    /// [`EventBuilder::finalize`].
    ///
    /// To sign an event whose id and author must stay fixed, ask [`Signer::signature`].
    ///
    /// # Arguments
    ///
    /// * `draft` - the event builder, or the event to derive a fresh one from
    fn sign(
        &self,
        draft: impl Into<EventBuilder>,
    ) -> impl Future<Output = Result<Event, SignError>> + Send + 'static
    where
        Self: Sized,
    {
        let prepared = draft
            .into()
            .finalize(self.public_key())
            .map(|event| (self.signature(&event), event));
        async move {
            let (signature, mut event) = prepared.map_err(SignError::Build)?;
            event.sig = Some(signature.await.map_err(SignError::Signer)?);
            Ok(event)
        }
    }

    /// Decrypts `ciphertext` exchanged with `peer`: as NIP-04 when it contains `?iv=` (NIP-04's
    /// separator, which NIP-44's base64 never has), as NIP-44 otherwise. A signer without that
    /// part is refused at once with [`EncryptionError::NoEncryption`]. Find the peer of an event's
    /// content with [`peer`].
    ///
    /// # Arguments
    ///
    /// * `peer` - the other party; the signer's own public key for content only its owner reads
    /// * `ciphertext` - the NIP-04 or NIP-44 payload text
    fn decrypt(
        &self,
        peer: PublicKey,
        ciphertext: &str,
    ) -> impl Future<Output = Result<String, EncryptionError>> + Send + 'static
    where
        Self: Sized,
    {
        let part = if ciphertext.contains("?iv=") {
            self.nip04()
        } else {
            self.nip44()
        };
        let decrypted = part.map(|part| part.decrypt(peer, ciphertext));
        async move { Ok(decrypted.ok_or(EncryptionError::NoEncryption)?.await?) }
    }
}

/// NIP-44 encryption from the signer's key, for [`fava_event_builder::EventBuilder::encrypt`]. A signer
/// without NIP-44 is refused at once with [`EncryptionError::NoEncryption`].
impl Encryptor for dyn Signer {
    type Error = EncryptionError;

    fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> impl Future<Output = Result<(PublicKey, String), EncryptionError>> + Send {
        let me = self.public_key();
        let encrypted = self
            .nip44()
            .map(|nip44| nip44.encrypt(peer.unwrap_or(me), plaintext));
        async move { Ok((me, encrypted.ok_or(EncryptionError::NoEncryption)?.await?)) }
    }
}

/// The other party of `event`'s encrypted content when `reader` reads it: the author when someone
/// else wrote it. When `reader` wrote it, the reader itself for a replaceable or addressable event
/// (a list or a setting, kept for its owner), else the first `p` tag naming a key (a message the
/// reader sent), else the reader.
///
/// # Arguments
///
/// * `event` - the event whose content is encrypted
/// * `reader` - the key that decrypts
pub fn peer(event: &Event, reader: PublicKey) -> PublicKey {
    if event.pubkey != reader {
        return event.pubkey;
    }
    if is_replaceable(event.kind) || is_addressable(event.kind) {
        return reader;
    }
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "p")
        .find_map(|tag| PublicKey::from_hex(tag.content()?).ok())
        .unwrap_or(reader)
}

impl<S: Signer + ?Sized> Signer for Arc<S> {
    fn public_key(&self) -> PublicKey {
        (**self).public_key()
    }

    fn signature(&self, event: &Event) -> SignerFuture<Signature> {
        (**self).signature(event)
    }

    fn nip04(&self) -> Option<&dyn Encryption> {
        (**self).nip04()
    }

    fn nip44(&self) -> Option<&dyn Encryption> {
        (**self).nip44()
    }
}

/// One encryption scheme of a signer, NIP-04 or NIP-44, between the signer and a peer. The text
/// is the NIP's own payload text. The future stays pending while the signer cannot answer; `Err`
/// is a final refusal, including a ciphertext that does not decrypt.
pub trait Encryption: Send + Sync {
    /// Encrypts `plaintext` for `peer`.
    ///
    /// # Arguments
    ///
    /// * `peer` - the other party; the signer's own public key for content only its owner reads
    /// * `plaintext` - the text to encrypt
    fn encrypt(&self, peer: PublicKey, plaintext: &str) -> SignerFuture<String>;

    /// Decrypts `ciphertext` exchanged with `peer`.
    ///
    /// # Arguments
    ///
    /// * `peer` - the other party; the signer's own public key for content only its owner reads
    /// * `ciphertext` - the NIP's payload text
    fn decrypt(&self, peer: PublicKey, ciphertext: &str) -> SignerFuture<String>;
}

/// Failure reported by an application-owned signer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerError {
    message: String,
}

impl SignerError {
    /// Wraps a signer-provided failure message.
    ///
    /// # Arguments
    ///
    /// * `message` - explanation supplied by the signer implementation
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for SignerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SignerError {}

/// Failure attaching a signature.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub enum SignError {
    /// The scope or publication has no signer.
    NoSigner,
    /// The author's signer was not provided to this process, so the event cannot be signed until
    /// a start that provides it.
    SignerUnavailable(PublicKey),
    /// The signer refused.
    Signer(SignerError),
    /// The draft cannot be finalized.
    Build(BuildError),
}

impl fmt::Display for SignError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSigner => formatter.write_str("no signer to sign with"),
            Self::SignerUnavailable(public_key) => {
                write!(formatter, "signer for {public_key} unavailable")
            }
            Self::Signer(error) => error.fmt(formatter),
            Self::Build(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SignError {}

/// Failure encrypting or decrypting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncryptionError {
    /// There is no signer to encrypt or decrypt with.
    NoSigner,
    /// The signer lacks the encryption needed: NIP-44 to encrypt, NIP-04 or NIP-44 to decrypt.
    NoEncryption,
    /// The signer refused, or the text does not decrypt.
    Signer(SignerError),
}

impl fmt::Display for EncryptionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSigner => formatter.write_str("no signer to encrypt or decrypt with"),
            Self::NoEncryption => formatter.write_str("the signer lacks the encryption needed"),
            Self::Signer(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for EncryptionError {}

impl From<SignerError> for EncryptionError {
    fn from(error: SignerError) -> Self {
        Self::Signer(error)
    }
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
pub use uniffi::AnySigner;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
