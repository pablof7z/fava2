# fava-transport-websocket

The production `fava_relay::Transport` implementation: `WebSocketTransport` opens the actual
WebSocket connection a `fava_relay::Relay` asks for and fetches a relay's NIP-11 document over
plain HTTP(S). It does no relay protocol work of its own — no reconnection, no REQ sharing, no
demand tracking, no decision about what to write or when. It only moves bytes: `fava-relay` decides
everything above the wire and this crate carries it.

## What it does

- `connect(relay)` opens one WebSocket to `relay` with a 20 second dial deadline (covering DNS,
  TCP, TLS, and HTTP 101 upgrade) and gives back a `fava_relay::TransportSession` whose
  `connection` encodes each `ClientMessage` with `fava_relay::encode` and sends it as a text
  frame, and whose `incoming` is fed one `Result<RelayMessage, TransportError>` for each inbound
  text frame `fava_relay::decode` turns into a `RelayMessage`. An `encode` failure (as unlikely as it is for a well-formed message) is itself treated as a write
  failure: `write()` resolves `Err` with it, the same as an actual socket send error.
- Every open session runs automatic WebSocket liveness monitoring by default: after 30 seconds
  without any inbound non-Close frame, it sends a WebSocket `Ping` frame; if no inbound non-Close
  frame arrives within 10 seconds (bounding the `Ping` write itself), the session stops with a
  `TransportError` so `fava-relay` reconnects and replays held work. Calling
  `connection.check_liveness()` triggers that `Ping` probe immediately (idempotent while a probe is
  already pending). `Ping` and `Pong` control frames are excluded from `on_traffic`.
- `document(relay)` fetches the relay's NIP-11 document over HTTP(S) — the same host and port, with
  `ws(s)://` rewritten to `http(s)://` — sending `Accept: application/nostr+json`, with a 20 second
  deadline and no size limit on the body.

## State and lifetimes

- `WebSocketTransport` is a cheap `Clone`/`Default` wrapper around one `reqwest::Client`; cloning it
  shares that client's connection pool. Nothing it holds is tied to any one relay or connection.
- Each `connect()` call owns its session independently. Either side can end it: dropping every
  clone of the returned `TransportSession::connection`, a liveness timeout, or the peer itself
  closing or erroring the socket (observed on the read side, stopping the session first before
  non-blocking delivery of an `Err` item on `incoming` so a full `incoming` channel cannot
  deadlock teardown). Either way the *other* side stops too — ordinary connectivity signaling
  between the two, each ending the other through one shared flag. Nothing joins the two background
  tasks that do the actual socket I/O.
- A `write()` call that is in flight when the session is stopped from elsewhere (the writer or any
  of its clones dropping, or the read side ending) resolves `Err(TransportError)` rather than
  hanging; the same is true of a write made after the session has already stopped.
- `document()`: a 404 response resolves `Ok(None)`; any other non-success status
  resolves `Err` with that status in the message; a successful body that fails to parse as JSON
  also resolves `Err`.

## Observe raw Nostr text

The returned session's `connection.on_traffic(Some(callback)).await` enables a synchronous,
borrowed callback on the existing socket. It reports incoming raw text before decoding and
outgoing write attempts with their local completion or failure. Callbacks from both directions
are serialized in local observation order. The consumer owns any copying, history and display.

`connection.on_traffic(None).await` removes the callback. When unmonitored, normal message
handling performs no monitoring checks, copying, formatting or recording. Installation and
removal use the connection's control path and preserve an in-progress write. Capture is scoped
to this socket; a replacement connection needs its own callback.

## Transport contract

See `fava-relay`'s README, "Implementing `Transport`", for the contract this crate fulfills.

## API

```text
#[derive(Clone, Default)]
struct WebSocketTransport { /* one reqwest::Client */ }

impl WebSocketTransport {
    fn new() -> Self
}

impl fava_relay::Transport for WebSocketTransport {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>>;
}
```

`fava-transport-websocket` re-exports nothing; `Transport`, `TransportSession`, `TransportError`,
`BoxFuture`, `ClientMessage`, `RelayMessage`, `encode` and `decode` are `fava-relay`'s, named here
from that crate's own dependency.

## Using it

### Connect and exchange messages with a real WebSocket peer

```rust
use fava_relay::{RelayMessage, ClientMessage, Transport};
use fava_transport_websocket::WebSocketTransport;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::{accept_async, tungstenite::Message};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();
        // The transport encoded our CLOSE frame with fava_relay::encode.
        assert_eq!(
            socket.next().await.unwrap().unwrap().into_text().unwrap(),
            "[\"CLOSE\",\"records\"]"
        );
        socket
            .send(Message::Text("[\"EOSE\",\"records\"]".into()))
            .await
            .unwrap();
        // A real close frame from the peer, not us dropping our own writer,
        // is what ends this session's read side below.
        socket.send(Message::Close(None)).await.unwrap();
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

    // The peer's close frame surfaces on `incoming` as the session's actual
    // termination — not us dropping our own `connection` — and stops the write
    // side too.
    assert!(session.incoming.recv().await.unwrap().is_err());

    server.await.unwrap();
}
```

### Fetch a relay's NIP-11 document

```rust
use fava_relay::Transport;
use fava_transport_websocket::WebSocketTransport;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0_u8; 2048];
        let read = stream.read(&mut request).await.unwrap();
        let request = String::from_utf8_lossy(&request[..read]).to_ascii_lowercase();
        assert!(request.starts_with("get / http/1.1"));
        assert!(request.contains("accept: application/nostr+json"));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/nostr+json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"name\":\"fixture\"}")
            .await
            .unwrap();
    });

    // `document` rewrites the relay's `ws://` URL to `http://` itself.
    let document = WebSocketTransport::new()
        .document(format!("ws://{address}").parse().unwrap())
        .await
        .unwrap();
    assert_eq!(document, Some(serde_json::json!({"name": "fixture"})));
    server.await.unwrap();
}
```

### Give a real `Relay` the WebSocket transport

This drives the actual `fava-relay`
reconnecting runtime (see that crate's README) against a real, if minimal, WebSocket peer.

```rust
use std::sync::Arc;
use fava_relay::Relay;
use fava_transport_websocket::WebSocketTransport;
use futures_util::{SinkExt, StreamExt};
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
use tokio::net::TcpListener;
use tokio_tungstenite::{accept_async, tungstenite::Message};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();
        let request = socket.next().await.unwrap().unwrap().into_text().unwrap();
        // The relay's REQ arrives as one text frame; answer it with an EOSE for the same id.
        let frame: serde_json::Value = serde_json::from_str(&request).unwrap();
        assert_eq!(frame[0], "REQ");
        socket
            .send(Message::Text(
                serde_json::json!(["EOSE", frame[1]]).to_string().into(),
            ))
            .await
            .unwrap();
        // Keep the socket open until the client has read the EOSE.
        while let Some(Ok(_)) = socket.next().await {}
    });

    let relay = Relay::builder(
        format!("ws://{address}").parse().unwrap(),
        Arc::new(WebSocketTransport::new()),
        fava_event_model::EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        },
    )
    .build();
    // The REQ crosses the socket and the answer comes back as an inbound message.
    let req = relay.request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], Default::default());
    let mut progress = req.progress();
    loop {
        if progress.snapshot().eose {
            break;
        }
        progress.changed().await.unwrap();
    }

    // Dropping the last `req` and `relay` ends the connection; the server's read loop ends.
    drop(req);
    drop(relay);
    server.await.unwrap();
}
```

## Swift

With the `uniffi` feature `webSocketTransport()` returns the transport as an `AnyTransport`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
