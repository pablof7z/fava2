//! The `Signer` trait, its encryption parts and signing errors.
#![doc = include_str!("../README.md")]

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_event_builder::{BuildError, EventBuilder};
use fava_primitives::{Event, PublicKey, Signature};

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

#[cfg(test)]
mod tests;
