# Recover Fava relay subscriptions after a silent WebSocket failure

## Consumer impact

Infra Monitor keeps one NIP-29 group's kind `1555` report subscription open.
It treats the feed as current when `Relay::connection()` says `Connected` and
`Req::progress()` says `Active` with `eose = true`. This lets it flag overdue
heartbeats only after the relay has caught up. A silent socket can leave those
states unchanged indefinitely, so normal report aging appears to be a fleet
outage. [Consumer subscription and feed status](../../infra-monitor/native/src/monitor.rs#L253)

On December 2, the Mac app's last report timestamps stopped at lid close
around 17:54. After wake, the old process still showed reports from before
sleep while an independent read of `wss://mon.f7z.io` in `infra-live` found all
six publishers reporting. Relaunching the app brought in fresh reports. This
is consistent with a silent WebSocket failure. The live Mac app showed the
same symptom again on December 3. Its six rows were about nine hours old
at 12:10 EET, and its relay socket remained `ESTABLISHED`. The relay had
reports 3–42 seconds old from all six publishers. No sleep or network
transition was identified at the second cutoff. The live socket's wire
traffic was not captured, so the exact cause of either incident remains
unverified.

## Reproduction

A macOS loopback probe used the real `fava-transport-websocket` and `fava-relay`
at `59cd1c33da825afe2b2e82ccc458c2a81a775bb8`.

1. Bind a `tokio::net::TcpListener` to `127.0.0.1:0` and upgrade the first
   connection with `tokio_tungstenite::accept_async`. Construct a `Relay` using
   `WebSocketTransport::new()` and keep a `Relay::request` handle alive with one
   `FilterSnapshot::new().kind(KIND_TEXT_NOTE)` filter and default `ReqOptions`.
2. Save the `REQ` received on the wire and return `EOSE` for its subscription
   ID. Wait for `req.progress().snapshot().eose` on the client.
3. Keep the WebSocket open for 65 seconds with no frames sent by the server.
   Watch the socket for any client frame and the listener for any second dial.
   Observe `relay.connection()` and `req.progress()` throughout the interval.
4. Send an explicit WebSocket Close on the first connection. Accept another
   WebSocket, compare its `REQ` with the original, and send `EOSE` again.

After 65 seconds of silence, the client had sent no probe and made no
reconnect attempt. The relay still appeared `Connected` and the request
`Active` with `eose = true`. After explicit Close, the existing request
replayed the same `REQ` over a new connection in 103 ms and caught up again.

A separate macOS Swift probe linked the exact dylib in the installed app and
called its `GroupMonitor` binding. The fixture answered all initial requests
with EOSE, then paused reads and sent no frames while leaving TCP open. The
feed stayed `Current` for 30 seconds with no second connection. After a normal
WebSocket Close, the feed changed to `CatchingUp`, the same filters were
reissued, and the feed returned to `Current` after new EOSE within 0.13 seconds.

`fava-transport-websocket` turns a Close, read error, or EOF into a transport
failure. Its read loop has no liveness deadline and its write loop does not
initiate a probe while idle. `fava-relay` retries and replays requests after
it receives a failure. The known gap was documented in the transport audit
and client keepalive was deferred in the reliability spec.
[Transport read loop](../crates/fava-transport-websocket/src/connection.rs#L240)
[Relay session loop](../crates/fava-relay/src/relay.rs#L1241)
[Transport audit](../docs/notes/nmp-audit/domains/relays-and-transport.md#L73)
[Reliability spec](../specs/005-relay-transport-reliability/spec.md#L25)

## Comparable SDK

On native transports that support WebSocket Ping, rust-nostr enables Ping
and reconnect by default. A caller uses `Relay::new`, `connect`, and
`subscribe`. The SDK sends a Ping every 55 seconds and ends the session if
its previous Ping received no matching Pong. The reconnect path restores
existing subscriptions. This comparison is based on the public API and
implementation.
[Relay API](https://docs.rs/nostr-sdk/0.45.7/nostr_sdk/relay/struct.Relay.html)
[Option defaults](https://github.com/nostrdevkit/nostr/blob/e9962d68d5c1a2548b90ad30ed612a785a42f6c9/nostr-sdk/src/relay/options.rs#L49-L57)
[Ping handling](https://github.com/nostrdevkit/nostr/blob/e9962d68d5c1a2548b90ad30ed612a785a42f6c9/nostr-sdk/src/relay/inner.rs#L1270-L1293)
[Reconnect and subscription restoration](https://github.com/nostrdevkit/nostr/blob/e9962d68d5c1a2548b90ad30ed612a785a42f6c9/nostr-sdk/src/relay/inner.rs#L1129-L1165)

## Resolution and verification

Have `fava-transport-websocket` detect an unresponsive peer within a bounded
interval and signal the failure through the existing transport channel. Let
`fava-relay` reconnect and replay the pending subscriptions, with catch-up
progress scoped to the new connection. A responsive relay with no matching
events must stay connected. A Ping/Pong deadline is one mechanism. A relay
that still answers control frames while dropping a specific subscription is
a separate failure to investigate if it is observed.

Verify with a silent loopback connection and a responsive idle control.
Verify the Mac workflow by sleeping and waking with the app running while
another publisher continues to send reports. The app should show the feed as
unverified while reconnecting and return to current after the new catch-up,
without a relaunch. Infra Monitor's automatic recovery is blocked on this
Fava2 behavior under the consumer project's constitution.
