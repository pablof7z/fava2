# fava-transport-websocket

The production WebSocket and NIP-11 adapter for the `Transport` contract in
`fava-relay`.

```rust,no_run
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let relay = "wss://relay.example".parse()?;
use fava_relay::{OutboundFrame, Transport};
use fava_transport_websocket::WebSocketTransport;

let transport = WebSocketTransport::new();
let mut session = transport.connect(relay).await?;
session.writer.write(OutboundFrame::Close {
    subscription_id: "fava-1".into(),
}).await?;
let inbound = session.incoming.recv().await;
# Ok(())
# }
```

- `TransportWriter::write` resolves only after the socket write completes, not
  when the frame is queued.
- Incoming text is decoded with `fava_relay::decode`. A message of a type fava
  does not handle, such as `NEG-MSG`, or text that cannot be parsed is skipped;
  the connection stays open for later messages. A close frame or socket error
  ends the session.
- `document(relay)` fetches NIP-11 with `reqwest` over HTTP(S), with
  `Accept: application/nostr+json` and a 20-second deadline. A 404
  means the relay serves no document. Dropping the future cancels the request.

The adapter decides nothing. `fava-relay` decides when to connect, what to
write, and when to fetch a document.
