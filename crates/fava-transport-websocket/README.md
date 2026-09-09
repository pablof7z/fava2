# fava-transport-websocket

`fava-transport-websocket` is the production adapter for the transport contracts owned by `fava-relays`.

```rust,ignore
use fava_relays::{OutboundFrame, Transport};
use fava_transport_websocket::WebSocketTransport;

let transport = WebSocketTransport::new();
let mut session = transport.connect(relay).await?;
session.writer.write(OutboundFrame::Close {
    subscription_id: "read-1".into(),
}).await?;
let inbound = session.incoming.recv().await;
```

`TransportWriter::write` resolves only after the WebSocket sink completes the write. Admission to its bounded command channel is not reported as completion. The adapter decodes incoming text with the frame vocabulary exported by `fava-relays` and reports socket failures through the session.

NIP-11 uses the asynchronous `reqwest` client for HTTP/TLS, redirects, and response framing, with an actual deadline and streamed one-MiB body limit. Dropping the returned future cancels the request; no subprocess, hand-maintained HTTP parser, or uncancellable blocking task sits behind the transport contract.

The adapter owns no relay operation identity, retry, authentication, Events acceptance, Subscription, or Publication policy. `Relays` decides when a connection or document fetch is needed and drives it autonomously.
