# Research & Design Decisions: Relay & WebSocket Transport Reliability

## 1. 30 s `Send` Reply Timeout & A16 `SendProgress.attempts` Semantics

- **Verified live code**:
  - `crates/fava-relay/src/relay.rs:412-417`: `Pending` holds only `{ event, answers, sent_on, cancelled }` with no timestamp.
  - `crates/fava-relay/src/relay.rs:1019-1046`: Active-session `tokio::select!` waits only on `until(flush_at)`, `wake.notify.notified()`, and `incoming.recv()`.
  - `crates/fava-relay/src/relay.rs:1207-1220`: Once `write_pending` sets `pending.sent_on = connection`, the event is never rewritten while that connection remains open.
  - `docs/specs/relays.md:1256-1263` (A15/A16): Explicitly mandates *"The reply timeout for sends is 30 s from the moment the message is written; it is a constant, not settable"* and *"The event is written again after a reconnect and after no answer within the reply timeout, for as long as the future is held."*
- **Decision**:
  1. Add `const REPLY_TIMEOUT: Duration = Duration::from_secs(30);` and `sent_at: Option<tokio::time::Instant>` on `Pending`.
  2. In `Relay::run`'s active-session loop, compute `next_send_retry(inner, connection)` as the earliest `sent_at + REPLY_TIMEOUT` across non-cancelled entries with `sent_on == connection`, and add `_ = until(retry_at) => { expire_timed_out_sends(&strong, connection); ... }` to `tokio::select!`.
  3. On expiry, `expire_timed_out_sends` resets `sent_on = 0` and `sent_at = None` for expired active entries and calls `write_pending`. Released entries (`cancelled == true`) are excluded from `next_send_retry` so `SendReply` does not rewrite (preserving A16).
  4. **A16 `SendProgress.attempts` reconciliation**: `crates/fava-relay/src/relay.rs:54-67` and `docs/specs/relays.md:1261` currently define `SendProgress.attempts` strictly as *connection* attempts. However, `fava-publications` (`crates/fava-publications/src/lib.rs:1207-1209`) gives up after `attempts >= 20` once accepted elsewhere. If a connected relay stays open and silently drops every `EVENT`, `attempts` would remain `1` forever unless timeout rewrites count toward `attempts`. **Chosen rule**: increment `SendProgress.attempts` for active `PendingAnswer`s on each 30 s timeout rewrite (in addition to each connection attempt) and update `docs/specs/relays.md` A16 plus `SendProgress` rustdoc to define `attempts` as *"connection attempts and 30 s reply-timeout rewrites made while this `SendHandle` is retained."*
- **Alternatives considered**:
  - Closing and reconnecting the whole relay socket on a single send timeout: rejected because it disrupts unrelated healthy `Req`s sharing the relay connection.
  - Leaving `SendProgress.attempts` unchanged on timeout rewrites: rejected because it leaves `fava-publications` unable to give up on a silent connected relay.

## 2. Cancelling In-Flight `Transport::connect` on Demand Drop

- **Verified live code**:
  - `crates/fava-relay/src/relay.rs:974-990`: `Relay::run` upgrades `inner` to `strong: Arc<Inner>`, sets `Connection::Connecting`, and awaits `strong.transport.connect(strong.relay.clone()).await` while still holding `strong`.
  - `crates/fava-relay/README.md:22-24` explicitly acknowledges this defect (*"a `Transport::connect` call that never resolves holds the task (and so the relay's whole state) open for exactly that long, whether or not anything still wants the relay by then"*).
- **Decision**:
  - Clone `transport = Arc::clone(&strong.transport)` and `relay = strong.relay.clone()`, drop `strong`, pin `let connect = transport.connect(relay); tokio::pin!(connect);`, and loop on `tokio::select!`:
    - Branch `result = &mut connect`: re-upgrade `inner`. If `None`, close any opened `Ok(session)` and `return`. If `Some(strong)`, run `discard_cancelled(&strong)`; if `!has_demand(&strong)`, close any opened `Ok(session)`, set `Connection::Disconnected`, drop `strong`, and continue outer loop. Otherwise proceed with the session (or connect error).
    - Branch `_ = wake.notify.notified()`: re-upgrade `inner`. If `None`, drop `connect` and `return`. If `Some(strong)`, run `discard_cancelled(&strong)`; if `!has_demand(&strong)`, drop `connect`, set `Connection::Disconnected`, drop `strong`, and continue outer loop. Otherwise drop `strong` and keep polling `connect`.
- **Rationale**: Zero changes to the `Transport` trait; dropping the `connect` future immediately cancels `tokio_tungstenite::connect_async_with_config` (and any `MockTransport` pending dial). Leaves the transport connect-timeout duration cleanly out of scope for Audit Part 2B.

## 3. Reconnect Backoff: Flapping Protection, Idle Skip, and Jitter

- **Verified live code**:
  - `crates/fava-relay/src/relay.rs:1004`: `failures = 0;` runs immediately on `connect()` `Ok`.
  - `crates/fava-relay/src/relay.rs:1052-1063`: Sleeps `RECONNECT_AFTER_DROP` (100 ms) even when `!has_demand(&strong)`.
  - `crates/fava-relay/src/relay.rs:1087-1092`: `failed_attempt_wait` doubles `200 ms -> 5 min` deterministically with zero jitter.
  - `crates/fava-relay/src/relay.rs:1097-1109`: `wait_to_reconnect` only exits early if `inner.strong_count() == 0`, not when demand drops to zero.
  - `crates/fava-relay/tests/relay.rs:1627-1667`: `reconnect_waits_grow_after_failures_and_reset_after_a_success` uses real wall-clock `std::time::Instant::now()` and asserts the old immediate-reset behavior.
- **Decision**:
  - Record `connected_at = tokio::time::Instant::now()` when a session opens.
  - Define `const HEALTHY_SESSION: Duration = Duration::from_secs(10);` (agent assumption recorded in A4).
  - On session exit:
    1. Run `discard_cancelled(&strong)`.
    2. If `!has_demand(&strong)`: set `Connection::Disconnected`, drop `strong`, and `continue` immediately (zero 100 ms idle stall; if the session lasted `>= HEALTHY_SESSION`, reset `failures = 0` so a later fresh demand does not inherit stale failures).
    3. If `has_demand(&strong)`:
       - If `connected_at.elapsed() >= HEALTHY_SESSION`: reset `failures = 0`, set `Connection::Connecting`, and wait `RECONNECT_AFTER_DROP` (100 ms).
       - Else (flapping or immediate write failure): increment `failures = failures.saturating_add(1)`, set `Connection::Retrying`, and wait `jittered_failed_attempt_wait(failures)`.
  - In `wait_to_reconnect`: when `wake.notify.notified()` fires, upgrade `inner`; return `ReconnectWait::Exit` if `None`, return `ReconnectWait::Idle` if `!has_demand(&s)` (transitioning straight to `Connection::Disconnected`), and otherwise keep sleeping until `deadline` (so extra `Req`s arriving against a dead relay do not bypass backoff and hammer the relay, while dropping all demand and later adding demand dials immediately!).
  - Add bounded jitter (`[base * 3 / 4, base]`, i.e., up to -25% full-cap-preserving jitter, using `std::collections::hash_map::RandomState` + `BuildHasher` + `Hasher::finish`, zero new dependencies). Factor pure `failed_attempt_wait_base(failures)` and `apply_jitter(base, sample)` so unit tests verify both exact bounds and cap deterministically.
  - Update `docs/specs/relays.md` A4 and migrate `reconnect_waits_grow_after_failures_and_reset_after_a_success` to `#[tokio::test(start_paused = true)]` covering flapping escalation, healthy-window reset, idle zero-sleep, and demand-drop backoff exit.

## 4. Breaking the `fava-relay` / `fava-transport-websocket` Read/Write Deadlock

- **Verified live code**:
  - `crates/fava-relay/src/relay.rs:1016, 1027, 1034`: `Relay::run` awaits `write_pending(...).await` inline without draining `incoming`.
  - `crates/fava-transport-websocket/src/connection.rs:267-270`:
    ```rust
    let terminal = item.is_err();
    if incoming.send(item).await.is_err() || terminal {
        session.stop();
        return;
    }
    ```
  - `crates/fava-transport-websocket/src/connection.rs:281`: `incoming` is `mpsc::channel(32)`.
- **Deadlock trace**: Peer sends 32+ frames, stops reading TCP, then closes the socket. `Relay::run` is blocked in `write_pending` -> `Connection::write` -> `write_loop` -> `sink.send(...)`. `incoming` is full (32 items), so `read_loop` blocks in `incoming.send(Err(...)).await` and **never** reaches `session.stop()`. Neither half ever wakes.
- **Decision**:
  - In `read_loop`:
    - When `terminal` is `true`: call `session.stop()` **first**, then `let _ = incoming.try_send(item);` and `return;`. Calling `session.stop()` notifies `stopped` and `control` immediately, waking `Connection::write`, `write_loop`, and `Relay::run`.
    - When `terminal` is `false`: select on `control.changed()` alongside `incoming.send(item)` so `session.stop()` or an `on_traffic` mode switch never blocks indefinitely behind a full `incoming` channel.
- **Rationale**: Minimal 10-line surgical fix inside `fava-transport-websocket` with zero API change and zero write-timeout policy decision (write timeout remains deferred to Audit Part 2B).

## 5. `TCP_NODELAY` in `fava-transport-websocket`

- **Verified live code**: `crates/fava-transport-websocket/src/connection.rs:276` calls `tokio_tungstenite::connect_async(relay.as_str())`, which delegates to `connect_async_with_config(request, None, false)` (`tokio-tungstenite 0.30.0`).
- **Decision**: Change to `tokio_tungstenite::connect_async_with_config(relay.as_str(), None, true)`.
- **Rationale**: 1-line fix eliminating Nagle + delayed-ACK latency on small `REQ`/`CLOSE`/`EVENT` control frames.

## 6. Three-Field `OK` Decoding (and Explicit Exclusion of `OK false` Prefix Policy)

- **Verified live code**:
  - `crates/fava-relay/src/wire.rs:61`: `RelayMessage::Ok.message` is already `Option<String>`.
  - `crates/fava-relay/src/wire.rs:221`: `message: Some(string(3)?)` rejects missing element 3, causing `WebSocketTransport` (`connection.rs:255`: `Err(_) => None`) to silently drop 3-field `OK` frames.
  - `crates/fava-relay/src/relay.rs:1447, 1451`: Already unwraps via `message.unwrap_or_default()`.
- **Decision**: Replace `Some(string(3)?)` with `values.get(3).map(|_| string(3)).transpose()?`. Update `wire.rs` tests to verify 3-field `OK` decodes to `message: None` and non-string 4th element still returns `Err(WireError)`.
- **Guardrail**: Do **not** parse `duplicate:`, `rate-limited:`, or `error:` prefixes on `OK false`. Per Phase 3 Verification Ledger 1 (Tension 1), prefix reclassification requires an explicit owner product decision (Audit Part 2B).

## 7. `Relay::notices()` Design & A2/A18 Reconciliation

- **Verified live code & specs**:
  - `docs/specs/relays.md:910`: Verbatim user ruling (2026-10-07): *"`remove the unused notice stream` means that apps wouldn't be able to see NOTICE that relays send? that shouldn't be done, this is something we need to provide as a feature."*
  - `docs/specs/relays.md:1277-1278` (A18): *"`Relay::notices()` streams their text from then on. A `NOTICE` leaves the connection open."*
  - `docs/specs/relays.md:1298` (A22): *"A relay's own queues (messages to write, each subscription's pipeline, notices) are unbounded."*
  - `crates/fava-relay/src/relay.rs:1462`: `_ => {}` currently drops `RelayMessage::Notice`.
- **Decision**:
  - Add `notices: Mutex<Vec<tokio::sync::mpsc::UnboundedSender<String>>>` to `Inner`.
  - Expose `pub struct Notices { receiver: tokio::sync::mpsc::UnboundedReceiver<String> }` with `pub async fn next(&mut self) -> Option<String>` (matching `fava-relay`'s zero-extra-dependency style — `tokio` is already a normal dependency, `futures-core` is not).
  - `Relay::notices(&self) -> Notices` registers a fresh unbounded channel (pruning any closed senders) and returns `Notices`.
  - In `receive()`: replace `_ => {}` with explicit `RelayMessage::Notice { message } => broadcast_notice(inner, message)` which retains only live senders and sends `message` to each (cloning only when >1 subscriber exists).
  - **Passive observation (A2 reconciliation)**: `Notices` does **not** hold `Arc<Inner>` and does **not** create connection demand (consistent with `Relay::connection()`, `Relay::subscriptions()`, and `TransportConnection::on_traffic()`, and safe for status UIs observing notices across every relay in `FavaRelayPools::relays()`). When the last external `Relay` handle drops, `Inner` drops and every `Notices::next()` yields `None`. Update `docs/specs/relays.md` A2 and A18 to state this explicitly.

## 8. NIP-11 Fetch Hygiene & Preservation of Existing Semantics

- **Verified live code & test constraint**:
  - `crates/fava-transport-websocket/src/lib.rs:40-43`: `.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1)` corrupts `wss://host/?x=ws://other`. Fix with `strip_prefix("wss://")` / `strip_prefix("ws://")`.
  - `crates/fava-transport-websocket/src/lib.rs:64-66` & `crates/fava-relay/src/relay.rs:889-895`: Accept any `serde_json::Value` including primitives and arrays. Fix by requiring `value.is_object()` in both `WebSocketTransport::document` and `fava-relay::fetch_document` (preserving A17's rule that a failed later refresh retains an already-cached `Ok(RelayDocument)`).
  - `crates/fava-relay/src/relay.rs:867-901`: Spawns a task holding strong `Arc<Inner>` across `transport.document(relay).await` (`DOCUMENT_DEADLINE = 20s`). Fix by passing `Weak<Inner>` into the task and aborting the stored `AbortHandle` in `Drop for Inner`.
  - `crates/fava-relay/src/relay.rs:900`: Unconditionally calls `task_inner.document.set(Some(state))` even when `fields` and `self_key` are unchanged (`fava-live/src/lib.rs:478-486` always notifies on `Value::set`). Fix by guarding with `if *task_inner.document.snapshot() != Some(state)`.
  - **CRITICAL PHASE 3 VERIFICATION RULING (`crates/fava-relay/tests/relay.rs:164-194`)**: `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch` expects `note_connection_opened` to start a fresh fetch while a lazy fetch is still in flight. Single-flighting (coalescing onto the in-flight lazy fetch) would **break** that test and could stall behind a pre-online lazy fetch. Instead, store `DocumentFetch { order: u64, task: Option<tokio::task::AbortHandle> }` in `Inner`: starting a newer fetch increments `order`, calls `abort()` on the prior `AbortHandle`, and stores the new `AbortHandle`. Keep the `order` check as defense-in-depth in case the prior task completed right before abort took effect. Verified `fava-transport-mock`'s `MockDocument::answer` (`crates/fava-transport-mock/src/lib.rs:609-611`) ignores dropped receivers (`let _ = self.answer.send(document)`), so the existing test passes unmodified.
  - **Out of scope**: `Relay::refresh_nip11()` remains an owner API decision (Audit Part 2B item 6); `ETag`/`304` is omitted to avoid widening `Transport::document`.

## 9. Real-Socket Fault Test Coverage in `fava-transport-websocket`

- **Verified live code**: `crates/fava-transport-websocket/src/lib.rs:74-163` and `connection/tests.rs:1-333` only test clean `accept_async` text frames and clean HTTP 200/404.
- **Decision**: Add a compact (~80-line) test-only raw TCP / RFC 6455 helper inside `crates/fava-transport-websocket/src/connection/tests.rs` (plus NIP-11 HTTP tests in `src/lib.rs`) covering all 6 fault scenarios:
  1. Captive-portal HTTP 200 HTML response on WS upgrade (`connect` returns `Err(TransportError)`) and on NIP-11 (`document` returns `Err(TransportError)`), plus non-object JSON NIP-11 bodies.
  2. Mid-frame WebSocket truncation + EOF (server completes handshake, sends frame header with unfinished payload, shuts down socket -> `incoming` yields terminal `Err` and session stops).
  3. Illegal WebSocket opcode `[0x83, 0x00]` -> `incoming` yields terminal `Err` and session stops.
  4. Abrupt TCP EOF/RST without Close frame -> `incoming` yields terminal `Err` and session stops.
  5. Server-initiated `Ping` while client writer is idle -> server receives matching `Pong` within timeout. *(Implementation verification note: if `tokio-tungstenite 0.30.0`'s split `(sink, stream)` buffers auto-`Pong` until `sink` is polled, flush `sink` cleanly when `stream` yields `Message::Ping` inside `connection.rs` without adding any client-initiated Ping keepalive timer.)*
  6. Fragmented text frame (`FIN=0` text + `FIN=1` continuation carrying valid NIP-01 JSON) delivered intact, and binary frame skipped without ending the session.
