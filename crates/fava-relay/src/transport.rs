use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_primitives::RelayUrl;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use crate::{ClientMessage, RelayMessage};

/// The boxed, pinned future every [`Transport`] and [`TransportConnection`]
/// method returns, so the trait stays object-safe across an `async fn`-free
/// signature.
///
/// A `Transport` implementation returns values of this type from `connect` and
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
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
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
/// implementation's `connect`.
pub struct TransportSession {
    /// Writes every `EVENT`/`REQ`/`CLOSE` message the relay sends on this
    /// session.
    pub connection: Arc<dyn TransportConnection>,
    /// The decoded messages this session reads from the relay; an `Err` or a
    /// closed channel ends the session the same way a failed write does.
    pub incoming: mpsc::Receiver<Result<RelayMessage, TransportError>>,
}

/// A handle to one open transport session, shared with its reader and writer.
///
/// The relay calls `write` for every outbound message.
pub trait TransportConnection: Send + Sync + 'static {
    /// Writes `message` on this session. Resolving `Err` tells the relay this
    /// session is unusable; it moves on to reconnecting.
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>>;

    /// Ends this session even while another caller retains its handle.
    fn close(&self);

    /// Attaches (`Some`) or detaches (`None`) a synchronous raw Nostr text callback.
    /// Resolves after both directions have switched, finishing an in-flight write first.
    /// The callback receives only activity observed after attachment, on this connection;
    /// reconnects create another connection. Transports with no raw text surface report an error.
    fn on_traffic(
        &self,
        _callback: Option<TrafficCallback>,
    ) -> BoxFuture<Result<(), TransportError>> {
        Box::pin(async {
            Err(TransportError::new(
                "this transport has no raw text traffic",
            ))
        })
    }

    /// Prompts the transport to verify liveness on this open session (for example by sending a
    /// WebSocket Ping). Idempotent while a probe is already in flight. Transports without a
    /// liveness probe keep this default no-op.
    fn check_liveness(&self) {}
}

/// One local observation of a raw Nostr text message. WebSocket control frames are not included.
/// `Sending` is an attempt; `Sent` means the local write completed, not relay acceptance.
/// The next `Sent` or `SendFailed` pairs with the preceding `Sending` on this connection.
#[derive(Debug)]
pub enum Traffic<'a> {
    Sending(&'a str),
    Sent,
    SendFailed(&'a TransportError),
    Received(&'a str),
}

/// Called synchronously, with borrowed text, in serialized local observation order.
/// The transport retains no traffic history. The callback must return before I/O continues.
pub type TrafficCallback = Arc<dyn for<'a> Fn(&RelayUrl, Traffic<'a>) + Send + Sync>;

/// The network contract a `fava_relay::Relay` drives: opening a connection
/// and fetching a relay's NIP-11 document. `fava-relay` itself never opens a
/// socket; a crate such as `fava-transport-websocket` implements this over a
/// real WebSocket.
///
/// See [`Relay::builder`](crate::Relay::builder)'s example, which drives a relay over
/// `fava-transport-mock`, and [`Relay::nip11`](crate::Relay::nip11)'s example,
/// which reads the document that transport serves.
pub trait Transport: Send + Sync + 'static {
    /// Opens one connection to `relay`. The relay calls this again, after a
    /// short pause on failure, for as long as anything still retains demand.
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    /// Retrieves the relay's NIP-11 document without opening a WebSocket.
    /// `None` is a relay that serves no document.
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>>;
}
