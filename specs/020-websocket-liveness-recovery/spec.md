# Feature Specification: WebSocket Liveness Recovery, Dial Timeout, and App-Triggered Wake Check

**Feature Branch**: `020-websocket-liveness-recovery`

**Created**: 2026-12-03

**Status**: Confirmed & Implemented

**Input**: Consumer incident report in `feedback/websocket-silent-connection.md` and user confirmation (2026-12-03):

> I think for timing the recommendation is good
> and for scope it would be worth having this dial timeout
>
> some platforms are able to know "I just woke up" so perhaps we can allow apps to call some kind of forced ping or something like that to check if the connections are working or to attempt right now to reconnect? I dont know, but I imagine if I close my laptop for the night and the next morning I open my laptop, an app could have access to see "the computer just woke up" or "the phone just connected to wifi" and the app could tell fava, "bro! I think we're online but we werent a second ago, check your sockets!"

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Automatic Recovery from Silent WebSocket Connections (Priority: P1)

An app holds open relay subscriptions or pending sends over `fava-transport-websocket` and `fava-relay`. The underlying TCP/WebSocket connection silently stops delivering frames (for example after a half-open network drop or system sleep) without sending a WebSocket Close frame or TCP RST. After `30 s` with no inbound frame, `fava-transport-websocket` sends a WebSocket `Ping` frame. If no inbound frame arrives within `10 s` (including when writing the `Ping` itself stalls), `fava-transport-websocket` terminates the session and surfaces a transport failure. `fava-relay` leaves `Connection::Connected`, resets `Req::progress()` (`eose = false`, `state = Pending`) and `Relay::authentication()` (`Unauthenticated`), reconnects, and replays held `REQ`s and pending `EVENT` sends automatically without an app relaunch. Meanwhile, a quiet but responsive relay that answers `Ping` with `Pong` (or sends any non-Close frame) stays connected indefinitely with zero spurious disconnects.

**Why this priority**: Directly resolves the production failure documented in `feedback/websocket-silent-connection.md`, where Infra Monitor's feed stayed falsely `Connected` + `eose = true` for hours after silent socket failure.

**Independent Test**: Run `fava-transport-websocket` and `fava-relay` against a loopback WebSocket server that accepts `REQ`, replies `EOSE`, and then stops responding to frames (silent failure) vs replies `Pong` to client `Ping` (responsive idle control), verifying bounded failure detection, reconnect, `eose` reset, `REQ` replay, and healthy idle retention.

**Acceptance Scenarios**:

1. **Given** a `fava-relay` `Relay` connected via `WebSocketTransport` with an active `Req` that has received `EOSE`, **When** the peer stops sending any frames and ignores client `Ping` frames, **Then** `fava-transport-websocket` sends a WebSocket `Ping` after the idle interval (`30 s` in production), terminates the session with a `TransportError` after the Pong timeout (`10 s` in production), and `fava-relay` transitions out of `Connected`, resets `ReqProgress.eose` to `false`, dials a new connection, and replays the same `REQ`.
2. **Given** an open `WebSocketTransport` session whose peer sends no Nostr events but replies with WebSocket `Pong` to each client `Ping`, **When** multiple idle intervals elapse, **Then** the session stays open with zero reconnects, `Relay::connection()` remains `Connected`, and `ReqProgress.eose` remains `true`.
3. **Given** an open `WebSocketTransport` session receiving regular inbound frames (`Text`, `Binary`, `Ping`, or `Pong`, including unreadable/unhandled text), **When** inbound frames arrive more frequently than `30 s`, **Then** each non-Close frame resets the idle timer and no `Ping` is sent; if a `Ping` probe is already pending, any inbound non-Close frame satisfies it and clears the probe deadline.
4. **Given** an open `WebSocketTransport` session with a `TrafficCallback` attached via `on_traffic`, **When** idle `Ping` and peer `Pong` frames are exchanged, **Then** `Ping` and `Pong` control frames are never passed to the `TrafficCallback` (`docs/specs/relays.md` A63), and attaching or detaching `on_traffic` mid-interval preserves the active idle/probe deadline without cancelling an in-flight write.
5. **Given** an open `WebSocketTransport` session whose write half is stalled (e.g. half-open TCP send buffer full) and/or whose 32-slot `incoming` channel is full, **When** a liveness timeout or terminal read error occurs, **Then** `fava-transport-websocket` stops the session first, does not deadlock waiting for `incoming` space or the stalled `Ping` write, fails any pending `write()` calls, and ends the session within the `10 s` probe deadline.

---

### User Story 2 - Bounded WebSocket Dial Timeout (Priority: P1)

An app connects to a relay whose network path silently drops TCP SYN packets or hangs during TLS/WebSocket handshake (for example a blackholed router or offline captive network). Instead of hanging `Connection::Connecting` indefinitely until the OS TCP stack times out, `fava-transport-websocket` bounds `connect_async` (DNS + TCP + TLS + HTTP 101 WebSocket upgrade) with a `20 s` deadline (`CONNECT_DEADLINE`), returning a `TransportError` so `fava-relay` records `connect_error()`, transitions to `Connection::Retrying`, and enters normal reconnect backoff.

**Why this priority**: Explicitly confirmed in scope by the user (*"for scope it would be worth having this dial timeout"*); without it, a post-wake or offline reconnect attempt can stall `Connection::Connecting` for minutes before `Retrying` or liveness can act.

**Independent Test**: Connect `WebSocketTransport` to a loopback `TcpListener` that accepts the TCP socket and never writes an HTTP 101 upgrade response; verify `connect()` fails with a `TransportError` when `CONNECT_DEADLINE` elapses and `fava-relay` records `connect_error()` and moves to `Connection::Retrying`.

**Acceptance Scenarios**:

1. **Given** a loopback TCP server that accepts a connection and stalls before completing the WebSocket handshake, **When** `WebSocketTransport::connect` dials that relay, **Then** `connect` returns `Err(TransportError)` once `CONNECT_DEADLINE` (`20 s` in production) elapses.
2. **Given** a `fava-relay` `Relay` with active demand dialing that stalled server, **When** `CONNECT_DEADLINE` expires, **Then** `Relay::connect_error()` records the timeout error and `Relay::connection()` transitions from `Connecting` to `Retrying`.

---

### User Story 3 - App-Triggered Wake / Online Connectivity Check (Priority: P2)

A desktop or mobile app receives an OS wake or network-reachability signal (such as macOS `NSWorkspace.didWakeNotification` or iOS/macOS `NWPathMonitor`) and calls `check_connections()` on the pool / `Fava` (or `check_connection()` on an individual `Relay`). Every existing pooled relay reacts immediately according to its current state: `Connected` relays trigger an immediate liveness probe (idempotent if a probe is already pending), `Retrying` relays (or `Connecting` relays in the short post-drop pause) cancel their backoff wait, reset their failure count, and dial immediately, `Connecting` relays with an in-flight dial keep their bounded dial running undisturbed, and `Disconnected` relays with no demand do nothing. No new relays or connection demands are created.

**Why this priority**: Proposed by the user to eliminate up to `40 s` of silent-socket lag or up to `5 min` of `Retrying` backoff after laptop wake or Wi-Fi reconnection, while keeping platform wake detection in the app layer where it belongs.

**Independent Test**: Drive `Relay`, `FavaRelayPools`, `Fava`, `MockTransport`, and `WebSocketTransport` across all four `Connection` states (`Connected`, `Retrying`, `Connecting` in-flight dial vs post-drop pause, `Disconnected`), verifying immediate Ping probing, idempotency under callback bursts, backoff cancellation + failure counter reset, preservation of ordinary demand backoff, and zero created demand on idle relays.

**Acceptance Scenarios**:

1. **Given** a `Connected` relay over `WebSocketTransport` whose idle timer has not yet elapsed, **When** the caller invokes `relay.check_connection()` (or `pool.check_connections()` / `fava.check_connections()`), **Then** `fava-transport-websocket` immediately emits a WebSocket `Ping` and starts the `10 s` probe deadline; if the peer ignores it, the session drops within `10 s` and reconnects.
2. **Given** a `Connected` relay that already has a `Ping` probe in flight, **When** `check_connection()` is called repeatedly in a burst (e.g. multiple `NWPathMonitor` callbacks), **Then** subsequent calls are idempotent no-ops: no duplicate `Ping` is queued and the existing `10 s` deadline is never pushed out.
3. **Given** a `Retrying` relay backed off after multiple failed attempts (e.g. waiting `1600 ms` or `5 min`), **When** `check_connection()` is called, **Then** the backoff wait ends immediately, the consecutive failure counter resets to `0`, and `Relay` dials immediately; if that dial fails, the next backoff starts from the initial `200 ms` step rather than the prior escalated step.
4. **Given** a `Retrying` relay waiting in backoff, **When** a new `Req` or `SendHandle` is opened (normal demand wakeup, **not** `check_connection()`), **Then** backoff is still respected unchanged.
5. **Given** a `Connecting` relay with an in-flight `Transport::connect` dial, **When** `check_connection()` is called (including in rapid bursts), **Then** the in-flight dial is left running undisturbed (bounded by `CONNECT_DEADLINE`) and no stale wakeup is stored to skip backoff if that dial subsequently fails.
6. **Given** a `Disconnected` relay with no active demand (or an empty pool), **When** `check_connection()` / `check_connections()` is called, **Then** it is a no-op: zero transport connect attempts occur and zero relays or demands are created.
7. **Given** a Swift/UniFFI consumer holding `Fava`, **When** the app calls `fava.checkConnections()`, **Then** it invokes `FavaRelayPools::check_connections()` across all pooled relays non-blockingly.

---

### Edge Cases

- **Slow or stalled `Ping` write**: If `sink.send(Message::Ping(...))` blocks (e.g. full TCP send buffer on a half-open socket) or sits behind a stalled `ClientMessage` write, the `10 s` probe deadline started when the probe was initiated still fires in the reader task, stops the session, and cancels the stuck write.
- **`Ping` write fails with immediate socket error**: If `sink.send(Message::Ping(...))` returns `Err` immediately (e.g. `EPIPE` / `ECONNRESET`), `writer_task` calls `session.stop()`, which ends `reader_task` and closes `incoming`, triggering immediate reconnect in `fava-relay` without waiting `10 s`.
- **`on_traffic` switch during pending probe or in-flight `Ping` write**: Switching between `Plain` and `Arc<Monitor>` preserves `idle_deadline` and `probe_deadline` verbatim, finishes an in-flight `Ping` write without reporting it to the `TrafficCallback` (preserving `Sink::send` cancel-safety), and never drops a decoded `RelayMessage` waiting for an `incoming` slot.
- **Full `incoming` channel (32 slots) at terminal error or liveness timeout**: `read_loop` calls `session.stop()` before non-blocking `incoming.try_send(err)`, preventing the read/write deadlock where `fava-relay` is blocked in `write()` while `incoming` is full.
- **`check_connection()` called during post-drop `100 ms` `RECONNECT_AFTER_DROP` pause**: When demand remains (`Connection::Connecting` waiting `RECONNECT_AFTER_DROP`), `check_connection()` cuts the short pause short and dials immediately. When no demand remains (`Connection::Disconnected`), `check_connection()` is a no-op.
- **Rapid `check_connection()` race at the exact moment a backoff wait expires or a dial starts**: Generation-tagged reconnect wakeups guarantee a `check_connection()` cannot leave behind a stale permit that prematurely skips a future failure's backoff.
- **Last `Relay` handle drops while waiting in `wait_to_reconnect`**: `Inner::drop` still wakes and terminates the background task promptly with zero leak.
- **Multiple pooled single-socket `Relay`s for one URL (NIP-42 account split)**: `FavaRelayPools::check_connections()` iterates the full lock-free `relays.snapshot()` (`Arc<[Relay]>`), so every concurrent socket for the same URL is checked.
- **Live E2E scripted relay fixtures**: `fixtures/e2e-support/live/run-scripted-relay.py` must answer WebSocket Ping (`opcode == 9`) with Pong (`0x8A` + payload) so long-running live E2E suites stay connected across the `30 s` idle window (`run-auth-relay.py` and `run-post-handshake-close.py` already reply Pong; `run-publication-relay.py` is audited in `research.md`).

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Default-on WebSocket idle Ping and Pong deadline)**: `fava-transport-websocket` MUST automatically monitor every open WebSocket session by sending a WebSocket `Ping` frame after `30 s` (`IDLE_PING_INTERVAL`) without an inbound non-Close frame and terminating the session with a `TransportError` if no inbound non-Close frame arrives within `10 s` (`PONG_TIMEOUT`) of initiating the probe. This behavior MUST be active by default with no runtime feature flags and no public timeout configuration knobs.
- **FR-002 (Any inbound non-Close frame proves liveness)**: In `fava-transport-websocket`, any inbound non-Close WebSocket frame (`Text`, `Binary`, `Ping`, `Pong`, or raw continuation/data frame — including unreadable or unhandled text frames) MUST reset the `30 s` idle timer and satisfy any pending probe.
- **FR-003 (Bounded `Ping` write and cancel-safe `on_traffic` switching)**: `PONG_TIMEOUT` (`10 s`) MUST bound the entire probe cycle including writing the `Ping` frame itself. `Ping` and `Pong` control frames MUST NOT be reported to `TrafficCallback` (`docs/specs/relays.md` A63). Switching `on_traffic` between `Plain` and `Arc<Monitor>` MUST preserve active liveness timers/deadlines and finish any in-flight `Sink::send` cleanly without dropping decoded inbound messages.
- **FR-004 (Deadlock-free terminal teardown)**: On a liveness timeout or any terminal read error/Close/EOF in `fava-transport-websocket`, `read_loop` MUST call `session.stop()` before attempting non-blocking `incoming.try_send(item)`, and normal `incoming` delivery MUST select `control.changed()` so a full 32-slot `incoming` channel cannot deadlock session shutdown or `on_traffic` switching.
- **FR-005 (Bounded WebSocket dial timeout)**: `fava-transport-websocket` MUST bound `tokio_tungstenite::connect_async` (DNS + TCP + TLS + WS upgrade) with a `20 s` deadline (`CONNECT_DEADLINE`, matching `DOCUMENT_DEADLINE`), returning `Err(TransportError)` on expiry.
- **FR-006 (Transport-level liveness probe hook)**: `fava-relay::TransportConnection` MUST expose `fn check_liveness(&self) {}` with a default no-op implementation. `fava-transport-websocket` MUST implement it to trigger an immediate `Ping` probe (idempotent while a probe is already pending — never resetting the existing `10 s` deadline), `fava-transport-mock` MUST record probe counts for testing, and `examples/fava-repl/modules/network/switch.rs` (`Tracked`) MUST forward it to the wrapped `TransportConnection`.
- **FR-007 (Single-relay connectivity check)**: `fava-relay::Relay` MUST expose synchronous, non-blocking `pub fn check_connection(&self)`:
  - When `Connected`: invokes `check_liveness()` on the active `TransportConnection`.
  - When `Retrying` or waiting in the post-drop pause with remaining demand: cancels the reconnect wait immediately, resets consecutive `failures = 0`, and dials immediately.
  - When `Connecting` with an in-flight dial: leaves the in-flight dial running undisturbed and stores no stale wakeup.
  - When `Disconnected` (no demand): performs a no-op and creates no demand.
  - Ordinary demand wakeups (`request`, `send`, `set_filters`, `Drop`) MUST continue respecting reconnect backoff unchanged.
- **FR-008 (Pool-wide and app-facing connectivity check)**:
  - `fava-relay-pools::FavaRelayPools` MUST expose `pub fn check_connections(&self)` iterating `relays.snapshot()` lock-free and invoking `Relay::check_connection()` on every existing pooled relay without creating relays or connection demand.
  - `fava` MUST expose `Fava::check_connections(&self)` in `crates/fava/src/lib.rs` delegating to `self.inner.relays.check_connections()` and `Fava.checkConnections()` in UniFFI (`crates/fava/src/uniffi.rs`) (Option A, confirmed by the user).
- **FR-009 (Loopback E2E fixture interoperability)**: `fixtures/e2e-support/live/run-scripted-relay.py` MUST reply with a WebSocket `Pong` frame (`0x8A` + payload) whenever it receives a WebSocket `Ping` frame (`opcode == 9`).
- **FR-010 (Canonical specification reconciliation)**: `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relays.md`, `docs/specs/fava.md`, `crates/fava-transport-websocket/README.md`, `crates/fava-relay/README.md`, `specs/crates/fava-transport-websocket/spec.md`, `specs/crates/fava-relay/spec.md`, `specs/crates/fava-relay-pools/spec.md`, `specs/crates/fava/spec.md`, and `docs/notes/nmp-audit/decisions.md` MUST be reconciled to record the user's decision, settled timings, and new API contracts.

### Key Entities

- **`Timings` (crate-internal to `fava-transport-websocket`)**: Holds `connect_deadline` (`20 s`), `idle_ping_interval` (`30 s`), and `pong_timeout` (`10 s`); never exposed publicly, constructed with short durations only in crate-internal tests.
- **`Liveness` (reader-owned state in `fava-transport-websocket`)**: Tracks `timings`, `idle_deadline: Instant`, and `probe_deadline: Option<Instant>`, surviving `on_traffic` observer switches intact.
- **`Wake` (shared wake state in `fava-relay`)**: Extends demand `notify: Notify` with `reconnect_now: Notify` and a single 3-state `reconnect_wait: AtomicU8` (`NOT_WAITING` / `WAITING` / `FORCED`) so forced reconnects cancel only an active reconnect wait without affecting ordinary demand backoff or leaking stale wakeups.
- **`ReconnectWait` (internal enum in `fava-relay`)**: Distinguishes `Elapsed`, `Forced` (resets `failures = 0`), and `Stopped` (exits `run` loop) returned by `wait_to_reconnect`.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A silently stalled WebSocket relay connection with an active `Req` is detected, torn down, reconnected, and its `REQ` replayed with `eose` reset and re-earned within `<= 40 s` under production defaults (`30 s` idle + `10 s` Pong timeout), and within `<= 10 s` after an explicit `check_connections()` call.
- **SC-002**: A quiet but responsive WebSocket relay answering `Ping` with `Pong` remains continuously `Connected` across multiple idle intervals with `0` reconnects and `0` control frames reported to `on_traffic`.
- **SC-003**: A stalled WebSocket dial (accepted TCP socket with no HTTP 101 response) fails with `TransportError` at `CONNECT_DEADLINE` (`20 s` production; `< 200 ms` in deterministic internal tests) instead of hanging indefinitely.
- **SC-004**: Calling `check_connections()` on a `Retrying` relay waiting in multi-second/5-minute backoff triggers a fresh dial immediately and resets backoff to `200 ms` on a subsequent failure, while calling it on `Disconnected` relays triggers `0` dials and calling it in a burst on `Connected` or dialing `Connecting` relays sends at most `1` Ping and cancels `0` in-flight dials.
- **SC-005**: All affected crate test suites (`fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava-transport-mock`, `fava`, `examples/fava-repl`) pass via `tools/bazelw test` and `cargo test` with zero warnings and deterministic fast execution (no multi-second wall-clock waits in unit tests).

## Assumptions

- **No OS sleep/network hooks inside Fava2**: Detecting laptop wake or Wi-Fi transitions is platform/app-specific (`NSWorkspace`, `NWPathMonitor`, Android `ConnectivityManager`) and stays in the app layer; Fava2 provides automatic idle Ping/Pong plus the synchronous `check_connections()` / `check_connection()` entry points.
- **No `SystemTime` suspend-gap polling**: Fava2 does not poll `SystemTime` to guess sleep gaps (avoids polling rules in `docs/specs/boundaries.md` and NTP/clock-jump false positives).
- **Empty Ping payload**: Client `Ping` frames use an empty payload (`Message::Ping(Default::default())`), which is valid RFC 6455 and minimizes wire overhead and crate dependencies.
- **Scope separation from `005-relay-transport-reliability`**: Unrelated items tracked in `005` (`TCP_NODELAY`, NIP-11 URL rewrite / non-object JSON, `SendHandle` 30 s reply timeout, `NOTICE` stream, `User-Agent`) remain outside `020-websocket-liveness-recovery`. Only the `read_loop` deadlock-free terminal teardown is pulled into `020` because liveness timeouts directly rely on it.
