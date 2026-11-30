# Feature Specification: Relay & WebSocket Transport Reliability

- **Feature Branch**: `005-relay-transport-reliability`
- **Created**: 2026-12-01
- **Status**: Draft
- **Spec Reference**: `docs/specs/relays.md` (A2, A4, A15, A16, A17, A18, A21, A22, A23, A51)
- **Audit Input**: [NMP vs `fava2` Verified Architectural Audit](../../docs/notes/nmp-audit/README.md) (Part 1 — Plan `005-relay-transport-reliability`, Part 4 Verification Log items 1–6)

## Problem & Goal

`fava-relay` and `fava-transport-websocket` replaced NMP's heavy transport layer with a lean, single-owner design, but several concrete reliability and wire-protocol defects remain in production code:

1. A connected relay that silently drops an `EVENT` frame hangs `SendHandle` forever because the spec-mandated 30 s reply timeout (A15/A16) was never restored after the `c11cde96` rewrite.
2. Dropping all demand or all `Relay` handles while `Transport::connect` is in flight leaks `Arc<Inner>` and pins the background task until the dial settles.
3. A flapping relay that closes right after WebSocket upgrade spins in a tight 100 ms reconnect loop forever, idle disconnects stall for 100 ms before returning to idle, and failed-attempt backoff has zero jitter.
4. A stalled write combined with a full `incoming` channel (cap 32) deadlocks `fava-relay` and `fava-transport-websocket` because `read_loop` awaits `incoming.send(...).await` before calling `session.stop()` on terminal read errors.
5. `fava-transport-websocket` leaves Nagle's algorithm enabled (`disable_nagle = false`), adding delayed-ACK latency to small Nostr control frames.
6. `fava-relay::decode` rejects valid 3-field `["OK", id, true]` frames even though `RelayMessage::Ok.message` is already `Option<String>`, causing `WebSocketTransport` to drop them silently.
7. Decoded `NOTICE` frames are discarded (`_ => {}`) even though `Relay::notices()` is an explicit user requirement (A18).
8. NIP-11 fetching has five small hygiene bugs: `.replacen` corrupts embedded `ws://` in paths/queries, non-object JSON is accepted as a `RelayDocument`, spawned fetch tasks hold strong `Arc<Inner>` for up to 20 s, identical refetched documents trigger spurious `Live` notifications, and superseded fetch tasks continue running after a newer connection-triggered fetch starts.
9. `fava-transport-websocket` lacks real loopback TCP / RFC 6455 fault tests covering malformed upgrades, mid-frame truncation, illegal opcodes, abrupt EOF/RST, server-initiated `Ping -> Pong` on idle writers, and fragmented/binary frames.

This plan fixes all nine issues surgically within `fava-relay` and `fava-transport-websocket` in a single, pragmatically small PR.

### Explicitly Out of Scope (Owner Decisions Deferred to Audit Part 2B)

- **`OK false` prefix policy (`duplicate:`, `rate-limited:`, `error:`):** `fava-relay` continues reporting every `OK false` factually as `SendOutcome::Refused { message }` (parsing only `auth-required:` when NIP-42 lands, per A16/A21).
- **Transport connect and write timeout durations:** No new connect or socket-write timeout constant is introduced in `fava-transport-websocket` until the owner confirms timeout values for A23.
- **WebSocket Ping/Pong client keepalive and iOS `SystemTime` suspend-gap probe:** Not added without owner sign-off on new liveness machinery and intervals.
- **App-configurable `User-Agent` header:** Deferred until public API surface is confirmed.
- **`Relay::refresh_nip11()` public API:** Not added here; remains an owner API decision.
- **NIP-42 `AUTH` and NIP-11 `max_subscriptions`:** Unbuilt / deferred per A20 and A32.

## User Scenarios & Testing

### User Story 1 — Recover from a Silent Relay During Publish (Priority: P1)

An app publishes a signed event via `Relay::send(event)` to a relay whose WebSocket stays open, and the relay silently drops the `EVENT` without sending `OK`. After 30 seconds (`REPLY_TIMEOUT`), `fava-relay` rewrites the `EVENT` on the active connection and keeps retrying every 30 seconds (or across reconnects) until an `OK` arrives or the caller drops/releases `SendHandle`.

**Why this priority**: Silently dropped `EVENT` frames currently hang publishing forever with no recovery path.

**Independent Test**: Using `fava-transport-mock` on a paused Tokio clock (`start_paused = true`), send an event, observe the first `EVENT` write, advance virtual time by 30 s with no `OK`, and verify a second `EVENT` write occurs on the same connection and settles as soon as `OK` arrives.

**Acceptance Scenarios**:

1. **Given** an active `SendHandle` whose `EVENT` was written on the current connection and no `OK` arrives within 30 s, **When** 30 s elapses, **Then** `fava-relay` rewrites the `EVENT` on the same connection and resets the 30 s timer.
2. **Given** an `OK` arrives before the 30 s deadline, **When** the reply is processed, **Then** the send resolves with `Some(SendOutcome::Accepted { .. })` or `Some(SendOutcome::Refused { .. })` and no rewrite occurs.
3. **Given** a `SendHandle` that was released via `release()` into a `SendReply`, **When** 30 s elapses without an `OK`, **Then** `fava-relay` does **not** rewrite the event for that released waiter (matching A16's rule that `release()` stops rewrites).
4. **Given** two concurrent `SendHandle`s for the same event, **When** one is released and the other remains active and 30 s elapses, **Then** the active handle still drives the 30 s rewrite and both resolve when `OK` arrives.
5. **Given** a silent connected relay and the A16 `SendProgress.attempts` rule adopted in this plan, **When** each 30 s timeout rewrite executes, **Then** `SendProgress.attempts` increments for active handles so downstream callers such as `fava-publications` (20-attempt give-up) can bound retries against silent relays.

---

### User Story 2 — Clean Teardown & Stable Reconnects Under Flapping or Stalled Relays (Priority: P1)

An app drops all subscriptions and sends (or drops `Relay` itself) while dialing a slow relay, or stays subscribed to a relay that flaps right after upgrade or stalls while reading/writing. `fava-relay` aborts in-flight dialing immediately, never spins in a 100 ms hot loop on flapping relays, skips unnecessary 100 ms idle waits, jitters backoff, and never deadlocks when a peer stops draining writes while closing the socket.

**Why this priority**: Prevents leaked tasks, tight reconnect storms, idle stalls, and permanent socket deadlocks.

**Independent Test**: Drive `fava-relay` with stepped `MockTransport` connects (cancelled before resolving, flapping immediately after upgrade, staying healthy past the reset window, disconnecting with no demand) and drive `fava-transport-websocket` with a stalled write + full `incoming` channel + terminal peer close.

**Acceptance Scenarios**:

1. **Given** `Relay::run` is awaiting `Transport::connect`, **When** the last demand drops while `Relay` is still held, **Then** the in-flight connect future is dropped promptly and `Relay::connection()` transitions to `Connection::Disconnected`.
2. **Given** `Relay::run` is awaiting `Transport::connect`, **When** the last `Relay` handle and all demand handles drop, **Then** the in-flight connect future is dropped promptly and the background task exits (`Arc<Inner>` is not leaked).
3. **Given** a relay that accepts TCP/WebSocket upgrade and immediately closes the session before the healthy-session window elapses, **When** demand remains, **Then** `failures` is not reset to `0`, backoff grows exponentially with jitter up to 5 minutes, and `connection()` reports `Connection::Retrying`.
4. **Given** a relay that stays connected across the healthy-session window and later drops while demand remains, **When** the session ends, **Then** `failures` resets to `0`, `connection()` transitions to `Connection::Connecting`, and reconnect waits `RECONNECT_AFTER_DROP` (100 ms).
5. **Given** an open session ends with no remaining demand, **When** the session closes, **Then** `connection()` transitions to `Connection::Disconnected` immediately with zero 100 ms sleep, and any subsequent new demand dials immediately.
6. **Given** a relay waiting in reconnect backoff (`Connection::Retrying` or `Connection::Connecting`), **When** all demand drops, **Then** the wait ends immediately and `connection()` transitions to `Connection::Disconnected` rather than sleeping through a multi-minute backoff.
7. **Given** `fava-transport-websocket` has a stalled socket write and a full 32-item `incoming` channel, **When** `read_loop` observes a terminal close/error/EOF, **Then** `session.stop()` runs before any blocking channel send, waking `Connection::write` and terminating the session without deadlock.
8. **Given** a new WebSocket connection opened by `fava-transport-websocket`, **When** `tokio-tungstenite` connects, **Then** `TCP_NODELAY` is enabled (`disable_nagle = true`).

---

### User Story 3 — Interoperable Wire `OK` Decoding & Observable `NOTICE` Stream (Priority: P1)

A relay sends a 3-field `["OK", "<id>", true]` acknowledgement without the optional 4th message field, or sends `["NOTICE", "..."]` frames on an active connection. `fava-relay` decodes the 3-field `OK` into `SendOutcome::Accepted { message: "" }` and delivers `NOTICE` strings to every caller holding `Relay::notices()`.

**Why this priority**: 3-field `OK` frames currently hang sends against relays that omit empty reasons, and `Relay::notices()` is a directly requested feature (A18).

**Independent Test**: Unit-test `decode` on 3-field and 4-field `OK` frames (plus malformed 4th elements), and integration-test `Relay::notices()` receiving multiple notices across reconnects without dropping the connection or keeping idle relays open.

**Acceptance Scenarios**:

1. **Given** wire text `["OK","<64-hex>",true]` or `["OK","<64-hex>",false]`, **When** `fava_relay::decode` runs, **Then** it returns `Ok(Some(RelayMessage::Ok { event_id, accepted, message: None }))` and `Relay::send` resolves with `message: ""`.
2. **Given** wire text `["OK","<64-hex>",true,123]` (4th element present but not a string), **When** `fava_relay::decode` runs, **Then** it returns `Err(WireError)`.
3. **Given** one or more callers holding `let mut notices = relay.notices()`, **When** the relay sends `["NOTICE","rate limit approaching"]`, **Then** each stream yields `"rate limit approaching"`, the WebSocket session stays open, and prior notices sent before `relay.notices()` was called are not replayed.
4. **Given** a caller holds `Notices` with no `Req` or `SendHandle`, **When** no other demand exists, **Then** `Notices` alone does not open or keep a WebSocket connection open, and when the last `Relay` handle drops, `Notices` terminates cleanly (`None`).

---

### User Story 4 — Safe, Non-Leaking NIP-11 Fetches & Real-Socket Fault Coverage (Priority: P2)

An app inspects `Relay::nip11()` for relays with unusual URLs, malformed JSON responses, slow HTTP endpoints, or repeated reconnects, and `fava-transport-websocket` faces real TCP/WebSocket socket faults. NIP-11 never corrupts URLs, rejects non-object JSON, never pins a dropped `Relay`, suppresses identical-document wakeups, and aborts superseded fetches; `fava-transport-websocket` passes real-socket fault tests for all six failure modes.

**Why this priority**: Eliminates subtle memory/task leaks, UI redraw churn, and blind spots that `fava-transport-mock` cannot exercise.

**Independent Test**: Run `fava-relay` tests (including existing `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch`) and new loopback TCP fault tests in `fava-transport-websocket`.

**Acceptance Scenarios**:

1. **Given** a relay URL containing `ws://` in a path or query parameter (for example `wss://relay.example/?proxy=ws://foo`), **When** `WebSocketTransport::document` rewrites the scheme, **Then** only the leading `wss://` (or `ws://`) prefix is replaced with `https://` (or `http://`).
2. **Given** an HTTP 200 NIP-11 response body containing valid non-object JSON (`null`, `true`, `123`, `[]`, `"ok"`), **When** fetched via `WebSocketTransport::document` or delivered by any `Transport`, **Then** it is rejected as an error rather than stored as `Ok(RelayDocument)` (and if a previous valid document was cached, the cached document is retained per A17).
3. **Given** a NIP-11 HTTP fetch is in flight and the last `Relay` handle drops, **When** `Inner` drops, **Then** the spawned fetch task does not keep `Inner` alive and its `AbortHandle` aborts the in-flight fetch immediately.
4. **Given** a connection opens while an earlier lazy NIP-11 fetch is still in flight, **When** `note_connection_opened` starts the refresh fetch, **Then** the earlier fetch task is aborted (not single-flighted), the new fetch runs and updates `nip11()`, and `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch` continues to pass unchanged.
5. **Given** a refetched NIP-11 document equals the currently stored `Some(Ok(document))`, **When** the fetch completes, **Then** `Live<DocumentState>` is not republished (watchers do not receive a spurious `changed()`).
6. **Given** a raw loopback TCP peer in `fava-transport-websocket` tests, **When** it injects (a) HTTP 200 captive-portal HTML on upgrade and NIP-11, (b) mid-frame WS truncation + EOF, (c) illegal opcode `[0x83, 0x00]`, (d) abrupt TCP EOF/RST without Close frame, (e) server-initiated `Ping` while client writer is idle, and (f) fragmented text frames + binary frames, **Then** `WebSocketTransport` handles each deterministically without hanging or panicking.

---

### Edge Cases

- **Connect race on simultaneous wake + connect completion**: If `transport.connect` resolves on the exact poll that demand dropped to zero, `Relay::run` must call `session.connection.close()` before looping back to `Connection::Disconnected` so the newly opened socket is never leaked.
- **Healthy-session boundary on immediate write failure**: If `connect()` succeeds but the initial `write_pending` fails immediately, elapsed time is ~0 ms (`< HEALTHY_SESSION`), so `failures` increments and backoff engages rather than hot-looping every 100 ms.
- **Clock monotonicity for send reply timeout & healthy session**: Both use `tokio::time::Instant` so `#[tokio::test(start_paused = true)]` exercises them deterministically without wall-clock sleeps.
- **Multiple `SendHandle`s for one event across timeout**: When two active handles wait on the same `EventId`, one wire rewrite occurs at 30 s and every active handle's `SendProgress.attempts` increments by 1; released handles (`active == false`) do not increment.
- **Jitter determinism in unit tests**: Split pure deterministic base calculation (`failed_attempt_wait_base(failures)`) from the bounded jitter helper so unit tests verify both exact doubling/5-min cap and jitter bounds (`[base * 3 / 4, base]` or `[base, min(base + base / 4, CAP)]`) without flakes.
- **`read_loop` backpressure during `on_traffic` switch or `session.stop()`**: Selecting `control.changed()` alongside `incoming.send(item)` for non-terminal frames ensures a monitoring switch or `close()` never deadlocks behind a full `incoming` channel.
- **Unbounded `Notices` with dropped receivers**: When a `Notices` stream drops, its closed sender is pruned on the next notice broadcast or `relay.notices()` call so sender slots do not accumulate.
- **Server-initiated `Ping` on split `(sink, stream)`**: Test verifies whether `tokio-tungstenite 0.30.0` flushes its queued auto-`Pong` while `write_loop` is idle at `commands.recv()`; if split `stream` buffers the `Pong` without flushing `sink`, surface or handle flush cleanly in `fava-transport-websocket` (see Research §8).

## Requirements

### Functional Requirements

- **FR-001**: `fava-relay` MUST enforce the 30 s send reply timeout constant (`REPLY_TIMEOUT = Duration::from_secs(30)`, A15) on active pending sends, rewriting `ClientMessage::Event` on the open connection when 30 s elapse without `OK`, and updating `SendProgress.attempts` per the reconciled A16 rule.
- **FR-002**: `fava-relay` MUST release its strong `Arc<Inner>` before awaiting `Transport::connect` and select against `Wake`, aborting the connect future immediately when demand drops to zero or the last external `Relay` handle drops.
- **FR-003**: `fava-relay` MUST reset reconnect `failures` to `0` only after a session stays open for at least `HEALTHY_SESSION`, apply bounded jitter to `failed_attempt_wait` (capped at 5 minutes), skip `wait_to_reconnect` when no demand remains, and exit `wait_to_reconnect` immediately if demand drops to zero.
- **FR-004**: `fava-transport-websocket` MUST call `session.stop()` before attempting non-blocking `incoming.try_send(item)` on terminal read errors/close/EOF in `read_loop`, and MUST select `control.changed()` when awaiting `incoming.send(item)` for non-terminal messages.
- **FR-005**: `fava-transport-websocket` MUST connect with `TCP_NODELAY` enabled via `tokio_tungstenite::connect_async_with_config(relay.as_str(), None, true)`.
- **FR-006**: `fava-relay::decode` MUST accept 3-field `["OK", <event_id>, <bool>]` frames with `message: None` while still rejecting a present non-string 4th element.
- **FR-007**: `fava-relay` MUST expose `Relay::notices(&self) -> Notices` delivering decoded `RelayMessage::Notice` texts from subscription time onward over an unbounded channel without closing the connection, without holding connection demand, and without keeping `Inner` alive after the last `Relay` handle drops.
- **FR-008**: `fava-transport-websocket` and `fava-relay` MUST rewrite NIP-11 URL schemes using `strip_prefix`, reject non-object JSON roots, run spawned NIP-11 fetch tasks with `Weak<Inner>`, abort any prior in-flight fetch task when a newer fetch starts (or when `Inner` drops), and skip `document.set(...)` when the new state equals the current snapshot.
- **FR-009**: `fava-transport-websocket` MUST include real loopback TCP / RFC 6455 fault tests covering captive-portal HTTP 200 (upgrade + NIP-11), mid-frame truncation + EOF, illegal opcode `[0x83, 0x00]`, abrupt EOF/RST without Close frame, server-initiated `Ping -> Pong` with idle writer, and fragmented text / binary frames.
- **FR-010**: `docs/specs/relays.md` (A2, A4, A16, A17, A18, A21, A23) and `crates/fava-relay/README.md` MUST be updated in the same change to reflect every reconciled behavior.

### Key Entities

- **`Pending`** (`crates/fava-relay/src/relay.rs`): Adds `sent_at: Option<tokio::time::Instant>` tracking when the current connection last wrote the event.
- **`DocumentFetch`** (`crates/fava-relay/src/relay.rs`): Replaces `document_fetch_order: Mutex<u64>` with `{ order: u64, task: Option<tokio::task::AbortHandle> }`.
- **`Notices`** (`crates/fava-relay/src/relay.rs`, re-exported from `fava_relay`): Public stream/receiver handle returned by `Relay::notices(&self)` yielding `Option<String>` via `pub async fn next(&mut self) -> Option<String>`.

## Success Criteria

- **SC-001**: All existing and new unit, integration, BDD, and doc tests in `fava-relay` and `fava-transport-websocket` pass under both `tools/bazelw test //crates/fava-relay:... //crates/fava-transport-websocket:...` and `cargo test -p fava-relay -p fava-transport-websocket`.
- **SC-002**: `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch` (`crates/fava-relay/tests/relay.rs:164-194`) passes unmodified.
- **SC-003**: Zero new crate dependencies are added to `fava-relay` or `fava-transport-websocket`.
- **SC-004**: `fava-publications` tests (`tools/bazelw test //crates/fava-publications:...`) pass with zero regressions and can now observe `SendProgress.attempts` advancing on a silent connected relay.
- **SC-005**: Full workspace build (`tools/bazelw build //...`) passes cleanly with zero warnings.
