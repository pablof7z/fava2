# fava-transport-websocket

The production `fava_relay::Transport` implementation: `WebSocketTransport` opens the actual
WebSocket connection a `fava_relay::Relay` asks for and fetches a relay's NIP-11 document over
plain HTTP(S). It does no relay protocol work of its own — no reconnection, no REQ sharing, no
demand tracking, no decision about what to write or when. It only moves bytes: `fava-relay` decides
everything above the wire and this crate carries it.

## What it does

- `connect(relay)` opens one WebSocket to `relay` and gives back a `fava_relay::TransportSession`
  whose `writer` encodes each `OutboundFrame` with `fava_relay::encode` and sends it as a text
  frame, and whose `incoming` is fed one `Result<InboundFrame, TransportError>` for each inbound
  text message `fava_relay::decode` turns into a frame. It performs none of the relay's own
  reconnect-and-retry logic; a `Relay` that wants to stay connected calls `connect` again itself.
  An `encode` failure (as unlikely as it is for a well-formed frame) is itself treated as a write
  failure: `write()` resolves `Err` with it, the same as an actual socket send error.
- `document(relay)` fetches the relay's NIP-11 document over HTTP(S) — the same host and port, with
  `ws(s)://` rewritten to `http(s)://` — sending `Accept: application/nostr+json`, with a 20 second
  deadline and no size limit on the body.

## State and lifetimes

- `WebSocketTransport` is a cheap `Clone`/`Default` wrapper around one `reqwest::Client`; cloning it
  shares that client's connection pool. Nothing it holds is tied to any one relay or connection.
- Each `connect()` call owns its session independently. Either side can end it: dropping every
  clone of the returned `TransportSession::writer`, or the peer itself closing or erroring the
  socket (observed on the read side, surfaced as an `Err` item on `incoming`). Either way the
  *other* side stops too — ordinary connectivity signaling between the two, each ending the other
  through one shared flag. Nothing joins the two background tasks that do the actual socket I/O, and
  there is no separate signal for "both have now actually finished": `fava-relay` itself only ever
  waits on `writer.write()` resolving or `incoming` producing an item, never on anything past that
  (see that crate's `connected()`), so a task still winding itself down after a stop is this crate's
  own business, not something any caller observes.
- A `write()` call that is in flight when the session is stopped from elsewhere (the writer or any
  of its clones dropping, or the read side ending) resolves `Err(TransportError)` rather than
  hanging; the same is true of a write made after the session has already stopped.
- The WebSocket read side treats a decoded text message as the only thing it forwards: an
  unparseable message or one `fava_relay::decode` returns `None` for is read and discarded, not
  reported, so the session's `incoming` stream never surfaces it — matching
  `fava_relay::Transport::connect`'s contract that only real termination (a close frame, a socket
  error, or the stream ending) is a `TransportError`, nothing else.
- `document()` holds nothing across calls beyond the shared HTTP client: each call is independent,
  with its own 20 s deadline. A 404 response resolves `Ok(None)`; any other non-success status
  resolves `Err` with that status in the message; a successful body that fails to parse as JSON
  also resolves `Err`.

## Scope

This crate implements exactly one `Transport`; it has no public API beyond `WebSocketTransport` and
its `Transport` impl. It keeps no registry of relays itself, retries nothing, and makes no protocol
decisions (what to send, when to reconnect, how REQs share a subscription) — all of that is
`fava-relay`'s. A registry does exist in this workspace — `Fava::relay(url, required_account)` — it
is simply nowhere in either of these two crates; see `fava-relay`'s README "Scope" for where it
lives and what remains unsettled about it, and "Implementing `Transport`" for the contract this
crate fulfills (also covering what genuinely isn't built yet: NIP-42 AUTH, NIP-45 COUNT).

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
`BoxFuture`, `OutboundFrame`, `InboundFrame`, `encode` and `decode` are `fava-relay`'s, named here
from that crate's own dependency.

## Using it

### Connect and exchange frames with a real WebSocket peer

```rust
use fava_relay::{InboundFrame, OutboundFrame, Transport};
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

    // The peer's close frame surfaces on `incoming` as the session's actual
    // termination — not us dropping our own `writer` — and stops the write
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

A relay never sees `WebSocketTransport` directly: it is handed to `fava_relay::Relay::new` as the
`Arc<dyn Transport>` the relay reconnects and writes through. This drives the actual `fava-relay`
reconnecting runtime (see that crate's README) against a real, if minimal, WebSocket peer.

```rust
use std::sync::Arc;
use fava_relay::Relay;
use fava_transport_websocket::WebSocketTransport;
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::{Filter, Kind};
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
        assert!(request.starts_with("[\"REQ\",\"fava-1\","));
        socket
            .send(Message::Text("[\"EOSE\",\"fava-1\"]".into()))
            .await
            .unwrap();
        // Wait for `req` dropping, below, to end this connection from its
        // side, then let this task return normally either way.
        while let Some(Ok(_)) = socket.next().await {}
    });

    let relay = Relay::new(
        format!("ws://{address}").parse().unwrap(),
        Arc::new(WebSocketTransport::new()),
        Arc::new(|_record: fava_event_model::EventRecord| {}),
    );
    // Keep `req` alive: its retained demand is what keeps the subscription
    // open and its `progress()` `Live` readable.
    let req = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
    let mut progress = req.progress();
    loop {
        if progress.snapshot().eose {
            break;
        }
        progress.changed().await.unwrap();
    }

    // Dropping `req` removes the only demand, so the relay disconnects this
    // session — but `relay` is still held here, so its background task
    // stays alive, idle, until `relay` itself drops too at the end of `main`.
    drop(req);
    server.await.unwrap();
}
```
