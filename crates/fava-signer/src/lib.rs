//! The `Signer` trait and signing errors.
#![doc = include_str!("../README.md")]

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use fava_primitives::{Event, PublicKey, Signature};

/// The future a [`Signer::sign`] call returns.
pub type SignFuture =
    Pin<Box<dyn Future<Output = Result<Signature, SignerError>> + Send + 'static>>;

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
    fn sign(&self, event: &Event) -> SignFuture;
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
}

impl fmt::Display for SignError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSigner => formatter.write_str("no signer to sign with"),
            Self::SignerUnavailable(public_key) => {
                write!(formatter, "signer for {public_key} unavailable")
            }
            Self::Signer(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SignError {}
