# Validate Relay & WebSocket Transport Reliability

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava-relay:tests \
  //crates/fava-relay:integration \
  //crates/fava-relay:bdd \
  //crates/fava-relay:doc \
  //crates/fava-transport-websocket:tests \
  //crates/fava-transport-websocket:doc \
  //crates/fava-publications:tests
cargo test -p fava-relay -p fava-transport-websocket
tools/bazelw build //...
```

1. **30 s `Send` reply timeout**: On a paused Tokio clock with `fava-transport-mock`, send an event without replying `OK`, advance 30 s, and verify `fava-relay` rewrites `EVENT` on the same connection and increments `SendProgress.attempts` for active handles while skipping rewrites for a `release()`d `SendReply`.
   [`crates/fava-relay/src/relay.rs`](../../crates/fava-relay/src/relay.rs#L1019-L1046)
2. **In-flight `connect()` cancellation**: Hold a stepped `MockTransport` connect open, drop the last demand (and in a second case drop `Relay` itself), and verify the connect future drops immediately, `connection()` turns `Disconnected`, and `Weak::strong_count` reaches `0`.
   [`crates/fava-relay/src/relay.rs`](../../crates/fava-relay/src/relay.rs#L974-L1003)
3. **Flapping backoff, idle skip, and jitter**: Verify immediate post-upgrade drops escalate backoff with jitter instead of spinning every 100 ms, a session lasting past `HEALTHY_SESSION` resets backoff to 100 ms, an idle disconnect skips the 100 ms wait, and dropping demand exits backoff immediately.
   [`crates/fava-relay/tests/relay.rs`](../../crates/fava-relay/tests/relay.rs#L1627-L1667)
4. **Read/write deadlock & `TCP_NODELAY`**: Fill the 32-item `incoming` channel while a socket write stalls, close the peer socket, and confirm `read_loop` calls `session.stop()` before any blocking send so `Connection::write` fails promptly without hanging. Confirm `open()` calls `connect_async_with_config(..., None, true)`.
   [`crates/fava-transport-websocket/src/connection.rs`](../../crates/fava-transport-websocket/src/connection.rs#L266-L281)
5. **3-field `OK` & `Relay::notices()`**: Verify `decode` accepts `["OK", "<id>", true]` with `message: None` while rejecting a non-string 4th element, and verify `Relay::notices()` delivers `NOTICE` strings to multiple subscribers without closing the connection or holding idle demand.
   [`crates/fava-relay/src/wire.rs`](../../crates/fava-relay/src/wire.rs#L206-L226)
6. **NIP-11 hygiene**: Verify `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch` passes unmodified, superseded fetches abort, dropping `Relay` aborts an in-flight fetch without leaking `Inner`, embedded `ws://` query URLs rewrite only the scheme prefix, non-object JSON is rejected, and identical refetched documents do not wake `Live::changed()`.
   [`crates/fava-relay/tests/relay.rs`](../../crates/fava-relay/tests/relay.rs#L164-L194) ·
   [`crates/fava-transport-websocket/src/lib.rs`](../../crates/fava-transport-websocket/src/lib.rs#L40-L67)
7. **Real-socket fault suite**: Verify all 6 loopback TCP / RFC 6455 fault tests pass in `fava-transport-websocket` (HTTP 200 captive portal on WS + NIP-11, mid-frame truncation + EOF, illegal opcode `[0x83, 0x00]`, abrupt EOF/RST without Close, server `Ping -> Pong` on idle writer, and fragmented text / binary frames).
   [`crates/fava-transport-websocket/src/connection/tests.rs`](../../crates/fava-transport-websocket/src/connection/tests.rs#L1-L80)
