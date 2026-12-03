# Research & Design Decisions: WebSocket Liveness Recovery, Dial Timeout, and App-Triggered Wake Check

**Feature**: `020-websocket-liveness-recovery` | **Date**: 2026-12-03

All technical unknowns from `feedback/websocket-silent-connection.md`, the user's 2026-12-03 confirmation, and the current codebase in `fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava`, `fava-transport-mock`, `examples/fava-repl`, and `fixtures/e2e-support/live` are resolved below.

---

## 1. Liveness Timings, Dial Timeout, and Zero Public Config Knobs

- **Decision**:
  - `IDLE_PING_INTERVAL = Duration::from_secs(30)`
  - `PONG_TIMEOUT = Duration::from_secs(10)`
  - `CONNECT_DEADLINE = Duration::from_secs(20)` (matching `DOCUMENT_DEADLINE = Duration::from_secs(20)` at `crates/fava-transport-websocket/src/lib.rs:12`)
  - Enabled by default on every `WebSocketTransport` connection with zero runtime feature flags and zero public timeout configuration API.
  - Crate-internal `pub(crate) struct Timings { connect_deadline, idle_ping_interval, pong_timeout }` with `WebSocketTransport::with_timings` / `connection::open_with_timings` gated to crate-internal tests so real loopback socket tests run deterministically in milliseconds.
- **Rationale**:
  - User explicitly confirmed on 2026-12-03: *"I think for timing the recommendation is good and for scope it would be worth having this dial timeout"*.
  - `30 s` idle + `10 s` Pong timeout recovers silent sockets within `40 s` worst-case while sending zero Ping frames on active connections and keeping idle overhead to one tiny RFC 6455 control frame every 30 s (well below typical NAT/mobile carrier idle eviction windows of 45–60 s).
  - `20 s` dial timeout matches `DOCUMENT_DEADLINE` already chosen in `crates/fava-transport-websocket/src/lib.rs:12` and bounds DNS + TCP + TLS + HTTP 101 WebSocket upgrade in one `tokio::time::timeout`.
  - No public timeout knobs matches `AGENTS.md` (*"Never invent product surface... Requested behavior works by default, never behind a runtime feature flag"*).
- **Alternatives considered**:
  - *Exposing builder setters on `WebSocketTransport`*: Rejected; adds unrequested public API surface and violates minimal-surface rules.
  - *`tokio::time::pause()` alone without `Timings`*: `tokio::time::pause()` works for mock streams (`GatedSink`), whereas real kernel loopback TCP sockets benefit from short real durations (`50–100 ms`) via crate-internal `Timings` to exercise full `tokio-tungstenite` framing and TCP teardown deterministically in `< 1 s`. Both can be used together.
  - *TCP `SO_KEEPALIVE` instead of WebSocket Ping/Pong*: OS TCP keepalive defaults to 2 hours on Linux/macOS, cannot be reliably tuned identically across iOS/macOS/Android, and fails to detect L7 proxies/relays whose TCP stack is alive while the WebSocket process is wedged.

---

## 2. Liveness State Ownership, `Sink::send` Cancel-Safety, and `on_traffic` Switches

- **Decision**:
  - `reader_task` exclusively owns `Liveness { timings, idle_deadline: Instant, probe_deadline: Option<Instant> }` and passes it across `run_reader` -> `reader_task` -> `read_loop` -> `run_reader` when switching between `Plain` and `Arc<Monitor>` observers (just as `stream` and `incoming` are handed off today in `crates/fava-transport-websocket/src/connection.rs:360-412`).
  - `Session` holds two `tokio::sync::Notify` signals:
    - `check_liveness: Notify` (signalled by `Connection::check_liveness(&self)`, consumed by `read_loop`)
    - `send_ping: Notify` (signalled by `read_loop` when initiating a probe, consumed by `write_loop`)
  - When `read_loop` initiates a probe (either `idle_deadline` expires or `check_liveness` fires while `probe_deadline.is_none()`):
    1. Sets `liveness.probe_deadline = Some(Instant::now() + liveness.timings.pong_timeout)`.
    2. Calls `session.send_ping.notify_one()`.
  - Because `probe_deadline` is set **before** `write_loop` writes `Message::Ping(Default::default())`, `PONG_TIMEOUT` (`10 s`) bounds both a stalled `Ping` write (or a `Ping` queued behind a stalled `Text` write) and the peer's response.
  - Any inbound non-Close frame from `stream.next()` (`Text`, `Binary`, `Ping`, `Pong`, `Frame` — including unreadable or unhandled text) clears `liveness.probe_deadline = None` and resets `liveness.idle_deadline = Instant::now() + liveness.timings.idle_ping_interval`.
  - In `write_loop`:
    - Selects `biased;` on `control.changed()`, `session.send_ping.notified()`, and `commands.recv()`.
    - Sends `Message::Ping(Default::default())` without calling `observer.sending` / `observer.finished` (`docs/specs/relays.md` A63 excludes WebSocket control frames from `on_traffic`).
    - When `control.changed()` fires while `sink.send(Message::Ping(...))` is in flight: checks `*session.stopped.borrow()`. If stopped, aborts immediately and exits; if switching `on_traffic` observer (`!stopped`), finishes `&mut sending` (selecting `stopped.changed()`) before returning to `run_writer`, preserving `Sink::send` cancel-safety identically to `Message::Text` (`connection.rs:207-229`).
    - If `sink.send(Message::Ping(...))` returns `Err(_)`, calls `session.stop()` and exits (which wakes `reader_task` via `Control::Stopped`, drops `incoming`, and notifies `fava-relay` immediately).
- **Rationale**:
  - Single owner (`reader_task`) for `Liveness` means zero mutexes, zero lock contention, zero timer drift across `on_traffic` switches, and trivial idempotency (`if liveness.probe_deadline.is_some() { continue; }`).
  - Using `Message::Ping(Default::default())` works cleanly with `tokio-tungstenite 0.30.0` (`bytes::Bytes` payload) without adding a direct `bytes` dependency to `crates/fava-transport-websocket/Cargo.toml`.
  - `Notify` stores a single permit across `on_traffic` task handoffs, so a `check_liveness()` or `send_ping` signal arriving during a mode switch is never dropped.
  - Zero overhead on the hot `Plain` path: when traffic is flowing, `idle_deadline` simply moves forward by `30 s` on each received frame with no allocations or syscalls beyond `Instant::now()`.
- **Alternatives considered**:
  - *Spawning a third background timer task per WebSocket session*: Rejected; adds an extra task and shared synchronization state across three tasks instead of keeping timer ownership cleanly in `reader_task`.
  - *Starting `PONG_TIMEOUT` only after `sink.send(Message::Ping)` returns `Ok(())`*: Rejected; if a half-open socket has a full TCP send buffer or an earlier `ClientMessage` write is stalled, `sink.send` blocks forever and the probe timeout would never arm.
  - *Matching opaque Ping payload bytes against Pong payload*: Rejected; RFC 6455 allows any inbound frame to prove peer liveness, and a peer streaming live Nostr `EVENT` frames while a `Ping` is in flight is undeniably alive.

---

## 3. Terminal Teardown Deadlock Prevention (`incoming` Backpressure)

- **Decision**:
  - On any terminal read event in `read_loop` (`Message::Close`, `Err(ws_err)`, `None` EOF, or `probe_deadline` expiry):
    1. Call `session.stop()` **first** (unblocking any in-flight `Connection::write` and stopping `writer_task` immediately).
    2. Deliver the error via non-blocking `let _ = incoming.try_send(Err(...));` and return.
  - For normal non-terminal `Ok(RelayMessage)` delivery when `incoming` (capacity 32) may be full:
    - Hold `pending_incoming: Option<RelayMessage>` in reader state (persisted across `run_reader` switches alongside `Liveness`).
    - Acquire a slot via `tokio::select! { _ = control.changed() => return, permit = incoming.reserve() => ... }` so a `session.stop()` or `on_traffic` switch never blocks behind a full `incoming` channel, and an `on_traffic` switch never drops the already-decoded `RelayMessage`.
- **Rationale**:
  - Today `crates/fava-transport-websocket/src/connection.rs:268-271` awaits `incoming.send(item).await` *before* calling `session.stop()`. If `fava-relay` is blocked in `write_pending` on a stalled socket while `incoming` holds 32 unread items, `read_loop` blocks forever on `incoming.send`, `session.stop()` never runs, and `write_pending` never wakes. Calling `session.stop()` first + `try_send` for terminal errors and `reserve()` + `control.changed()` for normal frames breaks the cycle cleanly without losing any decoded frame during observer switches.
- **Alternatives considered**:
  - *Dropping `Ok(msg)` when `control.changed()` interrupts `incoming.send(Ok(msg))`*: Rejected; an `on_traffic` attach/detach would silently lose an event or `EOSE`. Carrying `pending_incoming: Option<RelayMessage>` with `incoming.reserve()` costs 1 `Option` and loses zero messages.
  - *Making `incoming` unbounded*: Rejected; changes the backpressure contract documented in `docs/specs/relays.md` A22.

---

## 4. `Relay::check_connection` State Machine and Stale-Wake Prevention

- **Decision**:
  - Extend `Wake` in `crates/fava-relay/src/relay.rs:530` with a single 3-state `AtomicU8` (`NOT_WAITING = 0`, `WAITING = 1`, `FORCED = 2`):
    ```rust
    const NOT_WAITING: u8 = 0;
    const WAITING: u8 = 1;
    const FORCED: u8 = 2;

    struct Wake {
        notify: Notify,
        reconnect_now: Notify,
        reconnect_wait: AtomicU8,
    }
    ```
  - Add internal `enum ReconnectWait { Elapsed, Forced, Stopped }` returned by `wait_to_reconnect`.
  - In `Relay::check_connection(&self)`:
    1. Read `active_transport` (`let active = self.0.active_transport.lock().unwrap().clone();`). If `Some(transport)`, call `transport.check_liveness()` and return.
    2. Else if `self.0.wake.reconnect_wait.compare_exchange(WAITING, FORCED, Ordering::AcqRel, Ordering::Acquire).is_ok()`: call `reconnect_now.notify_one()`.
    3. Otherwise (either `Disconnected`, `Connecting` with an in-flight `transport.connect` dial, or already `FORCED`): no-op.
  - In `Relay::run`:
    - Before entering `wait_to_reconnect` on `Retrying` (failed dial) or post-drop `Connecting` pause (ONLY when `has_demand(&strong)` is true):
      1. Store `wake.reconnect_wait.store(WAITING, Ordering::Release)` **before** publishing `set_connection(&strong, Connection::Retrying)` (or post-drop `Connection::Connecting`).
      2. Run `wait_to_reconnect(&inner, &wake, wait).await`, which checks `wake.reconnect_wait.load(Ordering::Acquire) == FORCED` before and after `forced.as_mut().enable()` and on the `forced` select arm (ignoring any leftover `reconnect_now` permit unless state == `FORCED`).
      3. Immediately on return, atomically clear and read `let forced = wake.reconnect_wait.swap(NOT_WAITING, Ordering::AcqRel) == FORCED;` (restoring `NOT_WAITING` even on `Stopped`).
      4. If `ReconnectWait::Stopped`: return. Otherwise if `forced`: set `failures = 0;` and loop to dial immediately.
    - When a session ends with **no** remaining demand (`!has_demand(&strong)` -> `Connection::Disconnected`): leave `reconnect_wait` at `NOT_WAITING`, so `check_connection()` while `Disconnected` is strictly a no-op.
- **Rationale**:
  - **No TOCTOU or stale wakeups**: Using a single atomic 3-state machine (`NOT_WAITING` / `WAITING` / `FORCED`) with `compare_exchange(WAITING, FORCED)` in `check_connection()` and `swap(NOT_WAITING)` on exit eliminates the TOCTOU window where `check_connection()` could see `waiting == true` and bump a separate generation counter after `wait_to_reconnect` exited. Any leftover `reconnect_now` permit from a racing wake is ignored unless `reconnect_wait == FORCED`, so it can never skip a future failure's backoff.
  - **Safe under OS callback bursts**: `NWPathMonitor` and `NSWorkspace` frequently fire multiple callbacks within milliseconds. In `Connected`, `TransportConnection::check_liveness()` is idempotent; in `Retrying`, the first call wins `CAS(WAITING -> FORCED)` while calls 2..N see `FORCED` or `NOT_WAITING` and leave the new bounded dial running; in `Disconnected`, all calls see `NOT_WAITING` and are no-ops.
  - **Preserves ordinary demand backoff**: `wake.notify` never touches `reconnect_wait`, so adding a new `Req` or `SendHandle` during `Retrying` still respects the exponential backoff schedule (`200 ms`, `400 ms`, …, `5 min`) verified by `crates/fava-relay/tests/features/connection_lifecycle.feature`.
- **Alternatives considered**:
  - *Aborting an in-flight `transport.connect` on `check_connection()`*: Rejected; under `NWPathMonitor` bursts, aborting and restarting dials repeatedly can thrash DNS/TCP handshakes and delay reconnection. Because `CONNECT_DEADLINE = 20 s` already bounds every dial, leaving an in-flight dial running is simpler and safer.
  - *Single `Notify` without state gating or two separate atomics (`AtomicBool` + `AtomicU64`)*: Rejected; a raw `Notify` permit stored right as `sleep_until` expires leaks into the next `Retrying` sleep, and two separate atomics leave a TOCTOU gap between reading `waiting` and bumping the counter.

---

## 5. Why Explicit App-Triggered Wake Instead of `SystemTime` Suspend-Gap Polling

- **Decision**: Expose explicit, synchronous `check_connections()` / `check_connection()` / `check_liveness()` rather than adding an internal `SystemTime` suspend-gap polling loop.
- **Rationale**:
  - On macOS/iOS, `tokio::time::Instant` (`mach_absolute_time`) pauses during system sleep, so an automatic idle Ping waits up to `30 s + 10 s = 40 s` after wake if the app does nothing.
  - Polling `SystemTime::now()` periodically violates Constitution Principle II (*"State polling is prohibited"*) and misfires on NTP adjustments, DST/timezone edits, or manual clock changes.
  - The user specifically proposed an explicit app-side trigger (*"some platforms are able to know 'I just woke up' so perhaps we can allow apps to call some kind of forced ping or something like that..."*).
  - Together, automatic `30 s / 10 s` Ping/Pong (handles silent drops with zero app integration, like the Dec 3 incident) + explicit `check_connections()` (cuts post-wake/Wi-Fi recovery to instant reconnect or `<= 10 s` probe) solve both failure modes with zero polling and zero OS-specific dependencies in Rust.
- **Alternatives considered**:
  - *Platform-specific `NSWorkspace`/`NWPathMonitor` listeners inside `fava-transport-websocket`*: Rejected; couples a cross-platform Rust transport crate to macOS/iOS AppKit/Network frameworks and violates `docs/specs/boundaries.md` (apps own platform lifecycle signals).

---

## 6. Rust Entry-Point Surface: `Fava::check_connections()` (Option A — Confirmed)

- **Context**:
  - `FavaRelayPools` is **not** exported as a runtime object in UniFFI (`crates/fava-relay-pools/src/uniffi.rs` exports only `FavaRelayPoolsBuilder`). In Swift/UniFFI, `Fava` is the sole runtime entry point — which is why `crates/fava/src/uniffi.rs:188-191` exposes `Fava.openRequests()` delegating to `self.pool().open_requests()`, even though Rust `Fava` (`crates/fava/src/lib.rs`) does **not** have `Fava::open_requests()`.
  - `FavaRelayPools::check_connections(&self)` is definitely needed on `fava-relay-pools` (single owner of the pooled `Relay` handles, lock-free via `self.inner.relays.snapshot()`).
  - UniFFI `Fava.checkConnections()` in `crates/fava/src/uniffi.rs` is definitely needed for macOS/iOS apps.
- **Decision (Option A — Confirmed by User)**:
  - Expose `pub fn check_connections(&self)` on `Fava` in `crates/fava/src/lib.rs` (delegating to `self.inner.relays.check_connections()`), `Fava.checkConnections()` in `crates/fava/src/uniffi.rs`, `FavaRelayPools::check_connections(&self)`, `Relay::check_connection(&self)`, and `TransportConnection::check_liveness(&self)`.
  - Matches the user's stated mental model (*"the app could tell fava, 'bro! I think we're online... check your sockets!'"*) and keeps Rust and Swift ergonomics identical (`fava.check_connections()` / `fava.checkConnections()`).
- **Alternative considered (Option B)**:
  - Omitting `Fava::check_connections(&self)` from `crates/fava/src/lib.rs` so Rust callers use `fava.pool().check_connections()` exclusively while UniFFI keeps `Fava.checkConnections()`. Declined in favor of Option A per user confirmation.

---

## 7. Audit of Live E2E Python Fixtures & `TransportConnection` Implementors

### Live E2E Python Fixtures (`fixtures/e2e-support/live/`)
Audited all four WebSocket server scripts in `fixtures/e2e-support/live/`:
1. `run-auth-relay.py` (lines 178–180): **Already compliant** — replies `0xA` Pong with echoed payload on `opcode == 9`.
2. `run-post-handshake-close.py` (lines 50–52): **Already compliant** — replies `0x8A` Pong with echoed payload on `opcode == 9`.
3. `run-scripted-relay.py` (lines 91–94): **Needs 3-line fix** — currently skips `opcode == 9` (`if opcode != 1: continue`). Pass `writer` into `receive_json(reader, writer, buffer)` and reply `writer.write(bytes([0x8A, len(payload)]) + payload); await writer.drain()` on `opcode == 9` (RFC 6455 Ping payload is `<= 125` bytes).
4. `run-publication-relay.py` (lines 82–85, 136–144): **Audited — intentionally silent after EVENT**:
   - `receive_json` skips `opcode == 9` before the first `EVENT` (which arrives in milliseconds on connect).
   - After receiving the `EVENT`, `mode == "refuse"` sends `OK false` (client drops demand and disconnects immediately), and `mode == "silence"` sets `silence_event`, drains `await reader.read()`, and intentionally raises `RuntimeError("silence relay received more than one event")` if a second event arrives.
   - Live publication tests complete in `< 2 s`, well under `30 s` idle Ping. Leaving `run-publication-relay.py` untouched preserves its exact intentional-silence behavior unless a future E2E test keeps `silence` open for `> 40 s` or calls `check_connections()` during it (in which case `silence` *should* either reply Pong if modelling an L7-silent-on-EVENT relay or expect a reconnect if modelling a silent socket). Note: adding Ping->Pong in `receive_json` wouldn't hurt pre-EVENT, while post-EVENT `await reader.read()` is intentionally a raw sink. Recommend keeping `run-publication-relay.py` unchanged and noting this behavior in `plan.md`.

### All `TransportConnection` Implementors in Workspace
Verified via workspace-wide search for `TransportConnection`:
1. `crates/fava-transport-websocket/src/connection.rs` (`Connection`) — implements `check_liveness(&self)`.
2. `crates/fava-transport-mock/src/lib.rs` (`Writer`) — implements `check_liveness(&self)` incrementing atomic probe counters exposed on `MockSession::liveness_checks()` and `MockRelay::liveness_checks()`.
3. `examples/fava-repl/modules/network/switch.rs` (`Tracked`) — implements `check_liveness(&self)` forwarding to `self.0.check_liveness()`.
Zero other implementors exist in the repository; the default no-op in `crates/fava-relay/src/transport.rs` also guarantees external/test stubs need no boilerplate.

---

## 8. Cost & Blast-Radius Accounting (`AGENTS.md`)

Because the user confirmed Part 1 (liveness + dial timeout) and casually proposed Part 2 (app-triggered wake check), both parts are accounted for explicitly:

| Dimension | Part 1: Auto Ping/Pong (`30 s` / `10 s`) + `20 s` Dial Timeout | Part 2: App-Triggered Wake Check (`check_liveness` / `check_connection` / `check_connections`) |
|---|---|---|
| **Crates touched** | 1 library crate (`fava-transport-websocket`) + 1 Python E2E fixture (`run-scripted-relay.py`) | 4 library crates (`fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava`) + `fava-transport-mock` + `examples/fava-repl` (`switch.rs`) |
| **Estimated production LOC** | ~100–130 LOC | ~55–75 LOC across all 6 files |
| **New dependencies** | 0 | 0 |
| **New public API surface** | 0 (default-on behavior only) | `TransportConnection::check_liveness`, `Relay::check_connection`, `FavaRelayPools::check_connections`, `Fava::check_connections` (Option A) / UniFFI `Fava.checkConnections()` |
| **Runtime overhead when idle/unused** | 1 Ping frame (~6 B masked) per 30 s per idle connected relay; 0 frames while traffic flows | Zero tasks, zero polling, zero timers; 1 `Notify` + 1 `AtomicU8` per `Relay`, 1 `Notify` per open WebSocket session |
| **Recovery speedup** | Silent socket: `∞ -> <= 40 s`; hung dial: OS timeout (minutes) `-> 20 s` | Post-wake silent socket: `40 s -> <= 10 s` (or instant on OS TCP error); backed-off `Retrying` relay: up to `5 min -> instant` |
