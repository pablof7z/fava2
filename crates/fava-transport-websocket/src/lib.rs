//! The production WebSocket transport for [`fava_relay::Relay`].

use std::sync::Arc;

use fava_relay::{
    BoxFuture, OutboundFrame, Transport, TransportError, TransportSession, TransportWriter, decode,
    encode,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

enum Command {
    Write {
        frame: OutboundFrame,
        completed: oneshot::Sender<Result<(), TransportError>>,
    },
}

struct Writer {
    commands: mpsc::Sender<Command>,
    shutdown: watch::Sender<bool>,
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
    }
}

impl TransportWriter for Writer {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let commands = self.commands.clone();
        let mut shutdown = self.shutdown.subscribe();
        Box::pin(async move {
            let (completed, result) = oneshot::channel();
            tokio::select! {
                _ = shutdown.changed() => return Err(TransportError::new("WebSocket connection is closed")),
                sent = commands.send(Command::Write { frame, completed }) => {
                    sent.map_err(|_| TransportError::new("WebSocket connection is closed"))?;
                }
            }
            tokio::select! {
                _ = shutdown.changed() => Err(TransportError::new("WebSocket connection is closed")),
                result = result => result.map_err(|_| TransportError::new("WebSocket write task ended"))?,
            }
        })
    }
}

/// Concrete WebSocket transport injected by application assembly.
#[derive(Clone, Default)]
pub struct WebSocketTransport;

impl WebSocketTransport {
    pub fn new() -> Self {
        Self
    }
}

impl Transport for WebSocketTransport {
    fn connect(
        &self,
        relay: nostr::prelude::RelayUrl,
    ) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async move {
            let (socket, _) = tokio_tungstenite::connect_async(relay.as_str())
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            let (mut sink, mut stream) = socket.split();
            let (commands, mut command_rx) = mpsc::channel(32);
            let (incoming, incoming_rx) = mpsc::channel(32);
            let (shutdown, _) = watch::channel(false);

            let writer_shutdown = shutdown.clone();
            let mut writer_stopped = shutdown.subscribe();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = writer_stopped.changed() => break,
                        command = command_rx.recv() => match command {
                            Some(Command::Write { frame, completed }) => {
                                let result = match encode(&frame) {
                                    Ok(text) => sink.send(Message::Text(text.into()))
                                        .await
                                        .map_err(|error| TransportError::new(error.to_string())),
                                    Err(error) => Err(TransportError::new(error.to_string())),
                                };
                                let failed = result.is_err();
                                let _ = completed.send(result);
                                if failed { break; }
                            }
                            None => break,
                        },
                    }
                }
                writer_shutdown.send_replace(true);
            });

            let reader_shutdown = shutdown.clone();
            let mut reader_stopped = shutdown.subscribe();
            tokio::spawn(async move {
                loop {
                    let item = tokio::select! {
                        _ = reader_stopped.changed() => break,
                        message = stream.next() => match message {
                            Some(Ok(Message::Text(text))) => match decode(text.as_str()) {
                                Ok(Some(frame)) => Some(Ok(frame)),
                                Ok(None) | Err(_) => None,
                            },
                            Some(Ok(Message::Close(frame))) => Some(Err(TransportError::new(
                                frame.map(|frame| frame.reason.to_string()).unwrap_or_else(|| "WebSocket closed".into())
                            ))),
                            Some(Ok(_)) => None,
                            Some(Err(error)) => Some(Err(TransportError::new(error.to_string()))),
                            None => Some(Err(TransportError::new("WebSocket stream ended"))),
                        },
                    };
                    let Some(item) = item else { continue };
                    let terminal = item.is_err();
                    if incoming.send(item).await.is_err() || terminal {
                        break;
                    }
                }
                reader_shutdown.send_replace(true);
            });

            Ok(TransportSession {
                writer: Arc::new(Writer { commands, shutdown }),
                incoming: incoming_rx,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::InboundFrame;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[tokio::test]
    async fn writes_a_nostr_frame_and_reads_a_relay_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            assert_eq!(
                socket.next().await.unwrap().unwrap().into_text().unwrap(),
                "[\"CLOSE\",\"records\"]"
            );
            socket
                .send(Message::Text("[\"EOSE\",\"records\"]".into()))
                .await
                .unwrap();
        });
        let transport = WebSocketTransport::new();
        let mut session = transport
            .connect(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        session
            .writer
            .write(OutboundFrame::Close {
                subscription_id: "records".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            session.incoming.recv().await.unwrap().unwrap(),
            InboundFrame::Eose {
                subscription_id: "records".into()
            }
        );
        server.await.unwrap();
    }
}
