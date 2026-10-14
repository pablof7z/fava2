//! The production WebSocket transport for [`fava_relay::Relay`].

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_relay::{
    BoxFuture, OutboundFrame, Transport, TransportError, TransportSession, TransportWriter, decode,
    encode,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

const DOCUMENT_DEADLINE: Duration = Duration::from_secs(20);

enum Command {
    Write {
        frame: OutboundFrame,
        completed: oneshot::Sender<Result<(), TransportError>>,
    },
}

struct Writer {
    commands: mpsc::Sender<Command>,
    session: Arc<Session>,
}

struct Session {
    shutdown: watch::Sender<bool>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Session {
    fn stop(&self) {
        self.shutdown.send_replace(true);
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.session.stop();
    }
}

impl TransportWriter for Writer {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let commands = self.commands.clone();
        let mut shutdown = self.session.shutdown.subscribe();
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
pub struct WebSocketTransport {
    documents: reqwest::Client,
}

impl WebSocketTransport {
    pub fn new() -> Self {
        Self::default()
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
            let session = Arc::new(Session {
                shutdown,
                tasks: Mutex::new(Vec::new()),
            });

            let writer_shutdown = Arc::clone(&session);
            let mut writer_stopped = session.shutdown.subscribe();
            let writer_task = tokio::spawn(async move {
                'writer: loop {
                    let command = tokio::select! {
                        _ = writer_stopped.changed() => break,
                        command = command_rx.recv() => command,
                    };
                    let Some(Command::Write { frame, completed }) = command else {
                        break;
                    };
                    let result = tokio::select! {
                        _ = writer_stopped.changed() => {
                            let _ = completed.send(Err(TransportError::new("WebSocket connection is closed")));
                            break 'writer;
                        }
                        result = async {
                            match encode(&frame) {
                                Ok(text) => sink.send(Message::Text(text.into()))
                                    .await
                                    .map_err(|error| TransportError::new(error.to_string())),
                                Err(error) => Err(TransportError::new(error.to_string())),
                            }
                        } => result,
                    };
                    let failed = result.is_err();
                    let _ = completed.send(result);
                    if failed {
                        break;
                    }
                }
                writer_shutdown.stop();
            });

            let reader_shutdown = Arc::clone(&session);
            let mut reader_stopped = session.shutdown.subscribe();
            let reader_task = tokio::spawn(async move {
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
                reader_shutdown.stop();
            });
            session
                .tasks
                .lock()
                .expect("WebSocket task lock poisoned")
                .extend([writer_task, reader_task]);

            let writer = Arc::new(Writer {
                commands,
                session: Arc::clone(&session),
            });
            let completion = Box::pin(async move {
                session.stop();
                let tasks = std::mem::take(
                    &mut *session.tasks.lock().expect("WebSocket task lock poisoned"),
                );
                for task in tasks {
                    let _ = task.await;
                }
            });
            Ok(TransportSession {
                writer,
                incoming: incoming_rx,
                completion,
            })
        })
    }

    fn document(
        &self,
        relay: nostr::prelude::RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        let client = self.documents.clone();
        Box::pin(async move {
            let url = relay
                .as_str()
                .replacen("wss://", "https://", 1)
                .replacen("ws://", "http://", 1);
            let response = client
                .get(url)
                .header(reqwest::header::ACCEPT, "application/nostr+json")
                .timeout(DOCUMENT_DEADLINE)
                .send()
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            if response.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !response.status().is_success() {
                return Err(TransportError::new(format!(
                    "NIP-11 HTTP status {}",
                    response.status()
                )));
            }
            let body = response
                .bytes()
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            serde_json::from_slice(&body)
                .map(Some)
                .map_err(|error| TransportError::new(error.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::InboundFrame;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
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

    #[tokio::test]
    async fn fetches_nip11_from_a_real_loopback_http_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            let read = stream.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..read]).to_ascii_lowercase();
            assert!(request.starts_with("get / http/1.1"));
            assert!(request.contains("accept: application/nostr+json"));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/nostr+json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"name\":\"fixture\"}").await.unwrap();
        });

        let document = WebSocketTransport::new()
            .document(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        assert_eq!(document, Some(serde_json::json!({"name": "fixture"})));
        server.await.unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            assert!(stream.read(&mut request).await.unwrap() > 0);
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });
        assert_eq!(
            WebSocketTransport::new()
                .document(format!("ws://{address}").parse().unwrap())
                .await
                .unwrap(),
            None
        );
        server.await.unwrap();
    }
}
