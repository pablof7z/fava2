use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_primitives::RelayUrl;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use crate::{ClientMessage, RelayMessage};

/// The boxed, pinned future every [`Transport`] and [`TransportWriter`]
/// method returns, so the trait stays object-safe across an `async fn`-free
/// signature.
///
/// See [`Relay::new`](crate::Relay::new)'s example, which implements
/// `Transport` and so returns values of this type from `connect` and
/// `document`.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// A [`Transport`] operation's failure: a connection attempt, a write, or a
/// NIP-11 fetch.
///
/// Carries only the message text a `Transport` implementation chose; it
/// implements [`std::error::Error`].
///
/// # Examples
///
/// ```
/// use fava_relay::TransportError;
///
/// let error = TransportError::new("connection refused");
/// assert_eq!(error.to_string(), "connection refused");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError(String);

impl TransportError {
    /// Wraps `message` as the error text a `Transport` reports for one
    /// failed operation. See [`TransportError`]'s own example.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TransportError {}

/// One open connection a [`Transport::connect`] call resolved to: a writer
/// for outbound frames and a channel of decoded inbound ones.
///
/// Not meaningfully constructed on its own outside a `Transport`
/// implementation's `connect`; see
/// [`Relay::new`](crate::Relay::new)'s example, which builds one.
pub struct TransportSession {
    /// Writes every `EVENT`/`REQ`/`CLOSE` message the relay sends on this
    /// session.
    pub writer: Arc<dyn TransportWriter>,
    /// The decoded messages this session reads from the relay; an `Err` or a
    /// closed channel ends the session the same way a failed write does.
    pub incoming: mpsc::Receiver<Result<RelayMessage, TransportError>>,
}

/// The write half of one [`TransportSession`].
///
/// See [`Relay::new`](crate::Relay::new)'s example, which implements this
/// trait and has its `write` called for every outbound message.
pub trait TransportWriter: Send + Sync + 'static {
    /// Writes `message` on this session. Resolving `Err` tells the relay this
    /// session is unusable; it moves on to reconnecting.
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>>;
}

/// The network contract a `fava_relay::Relay` drives: opening a connection
/// and fetching a relay's NIP-11 document. `fava-relay` itself never opens a
/// socket; a crate such as `fava-transport-websocket` implements this over a
/// real WebSocket.
///
/// See [`Relay::new`](crate::Relay::new)'s example, which implements this
/// trait with an in-process stand-in connection, and
/// [`Relay::nip11`](crate::Relay::nip11)'s example, which implements only
/// `document` over a real local HTTP fixture.
pub trait Transport: Send + Sync + 'static {
    /// Opens one connection to `relay`. The relay calls this again, after a
    /// short pause on failure, for as long as anything still retains demand.
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    /// Retrieves the relay's NIP-11 document without opening a WebSocket.
    /// `None` is a relay that serves no document.
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>>;
}
