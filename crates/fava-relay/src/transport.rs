//! The I/O a relay needs, implemented by `fava-transport-websocket` and by
//! the channel transport tests use.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use nostr::prelude::RelayUrl;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use crate::wire::{InboundFrame, OutboundFrame};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq)]
pub enum DocumentResult {
    Present(JsonValue),
    Missing,
}

pub struct TransportSession {
    pub writer: Arc<dyn TransportWriter>,
    pub incoming: mpsc::Receiver<Result<InboundFrame, TransportError>>,
}

pub trait TransportWriter: Send + Sync + 'static {
    /// Resolves only after the socket write completes, never on queue admission.
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>>;
    /// Completes after this session's owned I/O tasks and socket resources have
    /// been destroyed, not merely after requesting that they stop.
    fn close(&self) -> BoxFuture<()>;
}

pub trait Transport: Send + Sync + 'static {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>>;
}

/// Channel-backed implementation of the transport contract, for tests.
pub mod channel_transport {
    use std::sync::Mutex;

    use tokio::sync::oneshot;

    use super::*;

    pub struct ConnectRequest {
        pub relay: RelayUrl,
        completion: oneshot::Sender<Result<TransportSession, TransportError>>,
    }

    impl ConnectRequest {
        /// Witnesses cancellation of the actual outstanding connect future.
        pub async fn cancelled(&mut self) {
            self.completion.closed().await;
        }

        pub fn succeed(self) -> ChannelConnection {
            let (writes, write_requests) = mpsc::channel(16);
            let (incoming, incoming_rx) = mpsc::channel(16);
            let (closed, close_rx) = oneshot::channel();
            let writer = Arc::new(ChannelWriter {
                writes,
                closed: Mutex::new(Some(closed)),
            });
            let _ = self.completion.send(Ok(TransportSession {
                writer,
                incoming: incoming_rx,
            }));
            ChannelConnection {
                writes: write_requests,
                incoming,
                closed: close_rx,
            }
        }

        pub fn fail(self, reason: impl Into<String>) {
            let _ = self.completion.send(Err(TransportError::new(reason)));
        }
    }

    pub struct WriteRequest {
        pub frame: OutboundFrame,
        completion: oneshot::Sender<Result<(), TransportError>>,
    }

    impl WriteRequest {
        /// Witnesses that no pending writer retains this completion anymore.
        pub async fn cancelled(&mut self) {
            self.completion.closed().await;
        }

        pub fn complete(self) {
            let _ = self.completion.send(Ok(()));
        }

        pub fn fail(self, reason: impl Into<String>) {
            let _ = self.completion.send(Err(TransportError::new(reason)));
        }
    }

    pub struct DocumentRequest {
        pub relay: RelayUrl,
        completion: oneshot::Sender<Result<DocumentResult, TransportError>>,
    }

    impl DocumentRequest {
        /// Witnesses cancellation of the pending document future.
        pub async fn cancelled(&mut self) {
            self.completion.closed().await;
        }

        pub fn complete(self, result: DocumentResult) {
            let _ = self.completion.send(Ok(result));
        }

        pub fn fail(self, reason: impl Into<String>) {
            let _ = self.completion.send(Err(TransportError::new(reason)));
        }
    }

    struct ChannelWriter {
        writes: mpsc::Sender<WriteRequest>,
        closed: Mutex<Option<oneshot::Sender<()>>>,
    }

    impl Drop for ChannelWriter {
        fn drop(&mut self) {
            if let Some(closed) = self
                .closed
                .get_mut()
                .expect("fixture close lock poisoned")
                .take()
            {
                let _ = closed.send(());
            }
        }
    }

    impl TransportWriter for ChannelWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let writes = self.writes.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                writes
                    .send(WriteRequest { frame, completion })
                    .await
                    .map_err(|_| TransportError::new("fixture connection closed"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("fixture dropped write completion"))?
            })
        }

        fn close(&self) -> BoxFuture<()> {
            let closed = self
                .closed
                .lock()
                .expect("fixture close lock poisoned")
                .take();
            Box::pin(async move {
                if let Some(closed) = closed {
                    let _ = closed.send(());
                }
            })
        }
    }

    pub struct ChannelConnection {
        pub writes: mpsc::Receiver<WriteRequest>,
        pub incoming: mpsc::Sender<Result<InboundFrame, TransportError>>,
        pub closed: oneshot::Receiver<()>,
    }

    pub struct ChannelTransport {
        connects: mpsc::Sender<ConnectRequest>,
        documents: mpsc::Sender<DocumentRequest>,
    }

    pub struct Control {
        pub connects: mpsc::Receiver<ConnectRequest>,
        pub documents: mpsc::Receiver<DocumentRequest>,
    }

    impl ChannelTransport {
        pub fn new() -> (Arc<Self>, Control) {
            let (connects, connect_rx) = mpsc::channel(16);
            let (documents, document_rx) = mpsc::channel(16);
            (
                Arc::new(Self {
                    connects,
                    documents,
                }),
                Control {
                    connects: connect_rx,
                    documents: document_rx,
                },
            )
        }
    }

    impl Transport for ChannelTransport {
        fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                connects
                    .send(ConnectRequest { relay, completion })
                    .await
                    .map_err(|_| TransportError::new("fixture controller closed"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("fixture dropped connect completion"))?
            })
        }

        fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>> {
            let documents = self.documents.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                documents
                    .send(DocumentRequest { relay, completion })
                    .await
                    .map_err(|_| TransportError::new("fixture controller closed"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("fixture dropped document completion"))?
            })
        }
    }
}
