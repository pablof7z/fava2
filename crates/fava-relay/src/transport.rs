use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use nostr::prelude::RelayUrl;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use crate::{InboundFrame, OutboundFrame};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

#[derive(Debug, Clone)]
pub struct TransportError(String);

impl TransportError {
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

pub struct TransportSession {
    pub writer: Arc<dyn TransportWriter>,
    pub incoming: mpsc::Receiver<Result<InboundFrame, TransportError>>,
    /// Stops and joins the physical work owned by this connection.
    pub completion: BoxFuture<()>,
}

pub trait TransportWriter: Send + Sync + 'static {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>>;
}

pub trait Transport: Send + Sync + 'static {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    /// Retrieves the relay's NIP-11 document without opening a WebSocket.
    /// `None` is a relay that serves no document.
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>>;
}
