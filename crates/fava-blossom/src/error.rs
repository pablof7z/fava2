use std::fmt;
use std::future::Future;

use fava_signer::SignError;
use tokio_util::sync::CancellationToken;

use crate::{BlobHash, ServerUrl};

/// Concrete failure outcomes for Blossom HTTP and auth operations.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Error), uniffi(flat_error))]
pub enum BlossomError {
    /// No candidate server was supplied or discovered for the operation.
    NoServers,
    /// Signing the kind 24242 authorization event failed.
    Sign(SignError),
    /// The operation was cancelled via its [`CancellationToken`].
    Cancelled,
    /// Network or HTTP transport failure talking to `server`.
    Transport { server: ServerUrl, message: String },
    /// Non-2xx HTTP status returned by `server`, with BUD-01 `X-Reason` when present.
    Server {
        server: ServerUrl,
        status: u16,
        reason: Option<String>,
    },
    /// The server returned a 2xx response whose body could not be decoded as expected.
    InvalidResponse { server: ServerUrl, message: String },
    /// Local file or reader I/O failure.
    Io(String),
    /// Every candidate server failed during download fallback.
    AllServersFailed(Vec<ServerFailure>),
}

impl From<SignError> for BlossomError {
    fn from(error: SignError) -> Self {
        Self::Sign(error)
    }
}

impl fmt::Display for BlossomError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoServers => formatter.write_str("no Blossom servers available"),
            Self::Sign(error) => write!(formatter, "failed to sign Blossom auth event: {error}"),
            Self::Cancelled => formatter.write_str("Blossom operation cancelled"),
            Self::Transport { server, message } => {
                write!(formatter, "Blossom transport error on {server}: {message}")
            }
            Self::Server {
                server,
                status,
                reason: Some(reason),
            } => write!(
                formatter,
                "Blossom server {server} returned {status}: {reason}"
            ),
            Self::Server {
                server,
                status,
                reason: None,
            } => write!(formatter, "Blossom server {server} returned {status}"),
            Self::InvalidResponse { server, message } => {
                write!(
                    formatter,
                    "invalid Blossom response from {server}: {message}"
                )
            }
            Self::Io(message) => write!(formatter, "Blossom I/O error: {message}"),
            Self::AllServersFailed(failures) => {
                write!(formatter, "all {} Blossom server(s) failed", failures.len())?;
                if let Some(first) = failures.first() {
                    write!(formatter, ": {first}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for BlossomError {}

/// Failure recorded for one server during a fallback download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFailure {
    /// The server that failed.
    pub server: ServerUrl,
    /// Why that server failed.
    pub kind: ServerFailureKind,
}

impl fmt::Display for ServerFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.server, self.kind)
    }
}

/// Specific reason a candidate server failed during download fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerFailureKind {
    /// Network or mid-stream transport error.
    Transport(String),
    /// Non-2xx HTTP status (including `X-Reason` when present).
    Http { status: u16, reason: Option<String> },
    /// Signing the `get` authorization event failed on 401/403 retry.
    Sign(SignError),
    /// Streamed bytes did not match the expected SHA-256 digest.
    HashMismatch {
        expected: BlobHash,
        actual: BlobHash,
    },
}

impl fmt::Display for ServerFailureKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(message) => write!(formatter, "transport error: {message}"),
            Self::Http {
                status,
                reason: Some(reason),
            } => write!(formatter, "HTTP {status}: {reason}"),
            Self::Http {
                status,
                reason: None,
            } => write!(formatter, "HTTP {status}"),
            Self::Sign(error) => write!(formatter, "signing error: {error}"),
            Self::HashMismatch { expected, actual } => {
                write!(
                    formatter,
                    "SHA-256 mismatch (expected {expected}, got {actual})"
                )
            }
        }
    }
}

pub(crate) fn extract_reason(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get("x-reason")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

pub(crate) fn is_cancelled(cancel: Option<&CancellationToken>) -> bool {
    cancel.is_some_and(CancellationToken::is_cancelled)
}

pub(crate) async fn cancellable<F: Future>(
    cancel: Option<&CancellationToken>,
    future: F,
) -> Result<F::Output, BlossomError> {
    match cancel {
        Some(token) => {
            if token.is_cancelled() {
                return Err(BlossomError::Cancelled);
            }
            tokio::select! {
                biased;
                () = token.cancelled() => Err(BlossomError::Cancelled),
                output = future => Ok(output),
            }
        }
        None => Ok(future.await),
    }
}
