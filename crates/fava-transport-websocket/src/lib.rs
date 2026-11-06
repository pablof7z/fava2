//! The production WebSocket transport for [`fava_relay::Relay`].
#![doc = include_str!("../README.md")]

use std::time::Duration;

use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};

mod connection;
#[cfg(feature = "uniffi")]
mod uniffi;

const DOCUMENT_DEADLINE: Duration = Duration::from_secs(20);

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
        relay: fava_primitives::RelayUrl,
    ) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(connection::open(relay))
    }

    fn document(
        &self,
        relay: fava_primitives::RelayUrl,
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

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::{ClientMessage, RelayMessage};
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::{accept_async, tungstenite::Message};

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
            .connection
            .write(ClientMessage::Close {
                subscription_id: "records".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            session.incoming.recv().await.unwrap().unwrap(),
            RelayMessage::Eose {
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
