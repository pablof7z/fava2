//! Production WebSocket and NIP-11 adapter for `fava-relay` contracts.
#![doc = include_str!("../README.md")]

use std::sync::Arc;
use std::time::Duration;

use fava_relay::{
    BoxFuture, OutboundFrame, Transport, TransportError, TransportSession,
    TransportWriter, decode, encode,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

const DOCUMENT_DEADLINE: Duration = Duration::from_secs(20);

enum Command {
    Write {
        frame: OutboundFrame,
        completion: oneshot::Sender<Result<(), TransportError>>,
    },
}

struct Writer {
    commands: mpsc::Sender<Command>,
    shutdown: watch::Sender<bool>,
    writer_done: watch::Receiver<bool>,
    reader_done: watch::Receiver<bool>,
}

async fn wait_signal(receiver: &mut watch::Receiver<bool>) {
    if *receiver.borrow() {
        return;
    }
    while receiver.changed().await.is_ok() {
        if *receiver.borrow() {
            return;
        }
    }
}

impl TransportWriter for Writer {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let commands = self.commands.clone();
        let mut shutdown = self.shutdown.subscribe();
        Box::pin(async move {
            let (completion, result) = oneshot::channel();
            tokio::select! {
                _ = wait_signal(&mut shutdown) => {
                    return Err(TransportError::new("WebSocket connection is closed"));
                }
                sent = commands.send(Command::Write { frame, completion }) => {
                    sent.map_err(|_| TransportError::new("WebSocket connection is closed"))?;
                }
            }
            tokio::select! {
                _ = wait_signal(&mut shutdown) => {
                    Err(TransportError::new("WebSocket connection is closed"))
                }
                completed = result => completed
                    .map_err(|_| TransportError::new("WebSocket write task ended"))?,
            }
        })
    }

    fn close(&self) -> BoxFuture<()> {
        let shutdown = self.shutdown.clone();
        let mut writer_done = self.writer_done.clone();
        let mut reader_done = self.reader_done.clone();
        Box::pin(async move {
            shutdown.send_replace(true);
            tokio::join!(wait_signal(&mut writer_done), wait_signal(&mut reader_done));
        })
    }
}

/// Concrete production transport injected by Fava assembly.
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
            let (writer_done_tx, writer_done) = watch::channel(false);
            let (reader_done_tx, reader_done) = watch::channel(false);

            let writer_shutdown = shutdown.clone();
            let mut writer_cancelled = shutdown.subscribe();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = wait_signal(&mut writer_cancelled) => break,
                        command = command_rx.recv() => match command {
                            Some(Command::Write { frame, completion }) => {
                                let result = match encode(&frame) {
                                    Ok(text) => tokio::select! {
                                        _ = wait_signal(&mut writer_cancelled) => {
                                            Err(TransportError::new("WebSocket connection is closed"))
                                        }
                                        result = sink.send(Message::Text(text.into())) => {
                                            result.map_err(|error| TransportError::new(error.to_string()))
                                        }
                                    },
                                    Err(error) => Err(TransportError::new(error.to_string())),
                                };
                                let failed = result.is_err();
                                let _ = completion.send(result);
                                if failed { break; }
                            }
                            None => break,
                        },
                    }
                }
                writer_shutdown.send_replace(true);
                drop(sink);
                drop(command_rx);
                drop(writer_cancelled);
                drop(writer_shutdown);
                writer_done_tx.send_replace(true);
            });

            let reader_shutdown = shutdown.clone();
            let mut reader_cancelled = shutdown.subscribe();
            tokio::spawn(async move {
                loop {
                    let item = tokio::select! {
                        _ = wait_signal(&mut reader_cancelled) => break,
                        message = stream.next() => match message {
                            // Unhandled or unreadable text is one discarded message.
                            Some(Ok(Message::Text(text))) => match decode(text.as_str()) {
                                Ok(frame) => frame.map(Ok),
                                Err(_) => None,
                            },
                            Some(Ok(Message::Close(frame))) => {
                                let reason = frame
                                    .map(|frame| frame.reason.to_string())
                                    .unwrap_or_else(|| "WebSocket closed".into());
                                Some(Err(TransportError::new(reason)))
                            }
                            Some(Ok(_)) => None,
                            Some(Err(error)) => Some(Err(TransportError::new(error.to_string()))),
                            None => Some(Err(TransportError::new("WebSocket stream ended"))),
                        }
                    };
                    let Some(item) = item else {
                        continue;
                    };
                    let terminal = item.is_err();
                    let delivered = tokio::select! {
                        _ = wait_signal(&mut reader_cancelled) => false,
                        result = incoming.send(item) => result.is_ok(),
                    };
                    if terminal || !delivered {
                        break;
                    }
                }
                reader_shutdown.send_replace(true);
                drop(stream);
                drop(incoming);
                drop(reader_cancelled);
                drop(reader_shutdown);
                reader_done_tx.send_replace(true);
            });
            Ok(TransportSession {
                writer: Arc::new(Writer {
                    commands,
                    shutdown,
                    writer_done,
                    reader_done,
                }),
                incoming: incoming_rx,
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
            fetch_document(&client, url).await
        })
    }
}

async fn fetch_document(
    client: &reqwest::Client,
    url: String,
) -> Result<Option<serde_json::Value>, TransportError> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::Events;
    use fava_relay::{InboundFrame, Transport};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[tokio::test]
    async fn production_adapter_reports_completed_socket_write_and_inbound_frame() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            assert_eq!(
                socket.next().await.unwrap().unwrap().into_text().unwrap(),
                "[\"CLOSE\",\"r1\"]"
            );
            socket
                .send(Message::Text("[\"EOSE\",\"r1\"]".into()))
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
                subscription_id: "r1".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            session.incoming.recv().await.unwrap().unwrap(),
            InboundFrame::Eose {
                subscription_id: "r1".into()
            }
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn unreadable_and_unknown_messages_are_skipped_without_losing_notices() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            for text in [
                "[\"NEG-MSG\",\"n1\",\"abcd\"]",
                "not json",
                "[\"NOTICE\",\"rate limited\"]",
                "[\"EVENT\",\"r1\",{}]",
                "[\"EOSE\",\"r1\"]",
            ] {
                socket.send(Message::Text(text.into())).await.unwrap();
            }
            socket.send(Message::Close(None)).await.unwrap();
        });
        let transport = WebSocketTransport::new();
        let mut session = transport
            .connect(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), session.incoming.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
            InboundFrame::Notice {
                message: "rate limited".into()
            }
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), session.incoming.recv())
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
            InboundFrame::Eose {
                subscription_id: "r1".into()
            }
        );
        assert!(
            tokio::time::timeout(Duration::from_secs(2), session.incoming.recv())
                .await
                .unwrap()
                .unwrap()
                .is_err(),
            "a WebSocket close remains terminal"
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn relay_shutdown_completion_releases_real_socket_with_read_view_retained() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let (seen, request_seen) = oneshot::channel();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = accept_async(stream).await.unwrap();
                let request = socket.next().await.unwrap().unwrap().into_text().unwrap();
                assert!(request.starts_with("[\"REQ\","));
                seen.send(()).unwrap();
                // Final-demand shutdown may tear down TCP rather than send a
                // WebSocket close handshake. Neither case retains the socket.
                assert!(matches!(
                    socket.next().await,
                    None | Some(Err(_)) | Some(Ok(Message::Close(_)))
                ));
            });
            let path = std::env::temp_dir()
                .join(format!("fava-websocket-shutdown-{}.db", std::process::id()));
            let store: SqliteEventStore =
                SqliteEventStore::create(&path, Default::default()).unwrap();
            let events = Events::new(store);
            let relay = fava_relay::Relay::new(
                format!("ws://{address}").parse().unwrap(),
                Arc::new(WebSocketTransport::new()),
                events,
            );
            let read = relay.req([nostr::prelude::Filter::new()]);
            request_seen.await.unwrap();
            // The opaque completion must outlive the relay handle's lexical scope,
            // including when shutdown is called from another thread.
            tokio::task::spawn_blocking(move || relay.shutdown())
                .await
                .unwrap()
                .await;
            assert!(read.state().is_closed(), "shutdown ended the retained REQ");
            server.await.unwrap();
            let _ = std::fs::remove_file(path);
        })
        .await
        .expect("completed relay shutdown retained a real WebSocket");
    }

    #[tokio::test]
    async fn real_loopback_preserves_writes_and_shutdown_under_backpressure() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (flooded_tx, flooded) = oneshot::channel();
        let (write_seen_tx, write_seen) = oneshot::channel();
        let (release_tx, release) = oneshot::channel();
        let incoming_server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            for index in 0..64 {
                socket
                    .send(Message::Text(
                        format!("[\"EOSE\",\"subscription-{index}\"]").into(),
                    ))
                    .await
                    .unwrap();
            }
            let _ = flooded_tx.send(());
            let message = socket.next().await.unwrap().unwrap().into_text().unwrap();
            assert_eq!(message, "[\"CLOSE\",\"outbound-still-progresses\"]");
            let _ = write_seen_tx.send(());
            let _ = release.await;
        });
        let transport = WebSocketTransport::new();
        let session = transport
            .connect(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        flooded.await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        tokio::time::timeout(
            Duration::from_secs(1),
            session.writer.write(OutboundFrame::Close {
                subscription_id: "outbound-still-progresses".into(),
            }),
        )
        .await
        .expect("incoming channel backpressure stopped outbound progress")
        .unwrap();
        write_seen.await.unwrap();
        tokio::time::timeout(Duration::from_secs(1), session.writer.close())
            .await
            .expect("incoming channel backpressure blocked close");
        let _ = release_tx.send(());
        incoming_server.await.unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (accepted_tx, accepted) = oneshot::channel();
        let outgoing_server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _socket = accept_async(stream).await.unwrap();
            let _ = accepted_tx.send(());
            std::future::pending::<()>().await;
        });
        let session = transport
            .connect(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        accepted.await.unwrap();
        let writer = Arc::clone(&session.writer);
        let blocked_write = tokio::spawn(async move {
            writer
                .write(OutboundFrame::Close {
                    subscription_id: "x".repeat(16 * 1024 * 1024),
                })
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(
            !blocked_write.is_finished(),
            "loopback did not establish socket-write backpressure"
        );
        tokio::time::timeout(Duration::from_secs(1), session.writer.close())
            .await
            .expect("socket backpressure blocked close");
        assert!(
            tokio::time::timeout(Duration::from_secs(1), blocked_write)
                .await
                .expect("cancelled socket write did not finish")
                .unwrap()
                .is_err(),
            "cancelled socket write reported completion"
        );
        outgoing_server.abort();
        assert!(outgoing_server.await.unwrap_err().is_cancelled());
    }

    async fn http_fixture(
        status: &str,
        body: &str,
    ) -> (nostr::prelude::RelayUrl, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let status = status.to_owned();
        let body = body.to_owned();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            let read = stream.read(&mut request).await.unwrap();
            assert!(
                String::from_utf8_lossy(&request[..read])
                    .to_ascii_lowercase()
                    .contains("accept: application/nostr+json")
            );
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        (format!("ws://{address}").parse().unwrap(), server)
    }

    #[tokio::test]
    async fn production_document_fetch_distinguishes_present_and_missing() {
        let transport = WebSocketTransport::new();
        let (present, present_server) = http_fixture("200 OK", r#"{"self":"not-a-key"}"#).await;
        assert!(transport.document(present).await.unwrap().is_some());
        present_server.await.unwrap();

        let (missing, missing_server) = http_fixture("404 Not Found", "").await;
        assert_eq!(transport.document(missing).await.unwrap(), None);
        missing_server.await.unwrap();
    }

    #[tokio::test]
    async fn dropping_document_future_cancels_native_async_io() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (request_seen, seen) = oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            assert!(stream.read(&mut request).await.unwrap() > 0);
            let _ = request_seen.send(());
            let mut byte = [0_u8; 1];
            stream.read(&mut byte).await.unwrap()
        });
        let transport = WebSocketTransport::new();
        let request = tokio::spawn(transport.document(format!("ws://{address}").parse().unwrap()));
        seen.await.unwrap();
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), server)
                .await
                .unwrap()
                .unwrap(),
            0
        );
    }
}
