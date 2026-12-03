# Data Model & State Machines: WebSocket Liveness Recovery & Wake Check

**Feature**: `020-websocket-liveness-recovery` | **Date**: 2026-12-03

This feature adds zero persisted schemas or wire protocol changes outside RFC 6455 WebSocket `Ping`/`Pong` control frames. It introduces two small internal runtime state models (`fava-transport-websocket` liveness and `fava-relay` reconnect-wait wakeup) and extends the existing `Relay` / `TransportConnection` lifecycle.

---

## 1. Entities & Ownership

### 1.1 `Timings` (`crates/fava-transport-websocket`, crate-internal)

Owned by `WebSocketTransport` (`Clone, Copy`, defaulting to production constants; configurable only by crate-internal tests via `pub(crate)` constructor).

| Field | Type | Production Default | Purpose |
|---|---|---|---|
| `connect_deadline` | `Duration` | `20 s` (`CONNECT_DEADLINE`) | Upper bound on `tokio_tungstenite::connect_async` (DNS + TCP + TLS + WS upgrade). Matches `DOCUMENT_DEADLINE = 20 s`. |
| `idle_ping_interval` | `Duration` | `30 s` (`IDLE_PING_INTERVAL`) | Silence window before emitting an automatic WebSocket `Ping`. |
| `pong_timeout` | `Duration` | `10 s` (`PONG_TIMEOUT`) | Upper bound from probe initiation (including `Ping` write) until any inbound non-Close frame arrives. |

### 1.2 `Liveness` (`crates/fava-transport-websocket`, owned exclusively by `reader_task`)

Passed across `run_reader` -> `reader_task` -> `read_loop` -> `run_reader` so observer switches (`Plain` <-> `Arc<Monitor>`) never reset or duplicate liveness timers.

| Field | Type | Initial Value at `open()` | Purpose |
|---|---|---|---|
| `timings` | `Timings` | Copied from transport | Session's idle and probe durations. |
| `idle_deadline` | `tokio::time::Instant` | `now + timings.idle_ping_interval` | When to start the next idle probe while `probe_deadline` is `None`. |
| `probe_deadline` | `Option<tokio::time::Instant>` | `None` | Active probe deadline (`Some`) while awaiting any inbound non-Close frame; `None` when idle. |

Beside `Liveness`, `reader_task` carries `pending_incoming: Option<RelayMessage>` across `run_reader` switches so an `on_traffic` switch interrupting backpressured `incoming.reserve()` never drops a decoded `RelayMessage`.

### 1.3 `Session` Signals (`crates/fava-transport-websocket`, shared `Arc<Session>`)

Extends the existing `Session` struct (`relay`, `stopped`, `control`, `switching`, `order`) with two lock-free `tokio::sync::Notify` handles:

| Field | Producer | Consumer | Semantics |
|---|---|---|---|
| `check_liveness: Notify` | `Connection::check_liveness(&self)` | `read_loop` | Requests an immediate probe; coalesces bursts to 1 permit; ignored by `read_loop` when `probe_deadline.is_some()`. |
| `send_ping: Notify` | `read_loop` | `write_loop` | Instructs `write_loop` to send `Message::Ping(Default::default())`; coalesces to 1 permit; never triggers `TrafficCallback`. |

### 1.4 `Wake` & `ReconnectWait` (`crates/fava-relay`, shared `Arc<Wake>`)

Extends `Wake` (already held strongly by `Relay::run` while holding only `Weak<Inner>`) so forced connectivity checks remain distinct from ordinary demand wakeups and cannot leak stale permits across reconnect cycles.

| Field / Type | Type | Initial Value | Purpose |
|---|---|---|---|
| `Wake::notify` | `Notify` | `Notify::new()` | Existing demand & drop wakeup; never cuts `wait_to_reconnect` short. |
| `Wake::reconnect_now` | `Notify` | `Notify::new()` | Wakes `wait_to_reconnect` when `Relay::check_connection()` is called during a reconnect wait. |
| `Wake::reconnect_wait` | `AtomicU8` | `NOT_WAITING (0)` | 3-state machine (`NOT_WAITING = 0`, `WAITING = 1`, `FORCED = 2`). Set to `WAITING` strictly while `Relay::run` is in `Retrying` backoff or post-drop `Connecting` pause (with demand); transitioned `WAITING -> FORCED` via `compare_exchange` in `Relay::check_connection()`; atomically swapped back to `NOT_WAITING` immediately after `wait_to_reconnect()` returns to eliminate TOCTOU and stale-permit races. |
| `ReconnectWait` | `enum { Elapsed, Forced, Stopped }` | — | Return value of `wait_to_reconnect`; `Forced` resets `failures = 0` before dialing immediately. |

### 1.5 Mock Probe Counter (`crates/fava-transport-mock`)

| Field | Owner | Type | Purpose |
|---|---|---|---|
| `Session::liveness_checks` | Per-connection `Session` | `AtomicUsize` | Counts `TransportConnection::check_liveness()` calls on that session; read via `MockSession::liveness_checks()`. |
| `RelayState::liveness_checks` | Per-URL `MockRelay` | `AtomicUsize` | Cumulative count across sessions for that URL; read via `MockRelay::liveness_checks()`. |

---

## 2. State Machines & Transitions

### 2.1 WebSocket Session Liveness State Machine (`fava-transport-websocket`)

```mermaid
stateDiagram-v2
    [*] --> Dialing: "WebSocketTransport::connect(relay)"
    Dialing --> Failed: "connect_async Err or CONNECT_DEADLINE (20 s) elapsed"
    Dialing --> Idle: "WS upgrade Ok (idle_deadline = now + 30 s, probe_deadline = None)"

    Idle --> Idle: "Inbound non-Close frame (idle_deadline = now + 30 s)"
    Idle --> Idle: "on_traffic switch (preserves idle_deadline)"
    Idle --> Probing: "idle_deadline elapsed OR check_liveness() (probe_deadline = now + 10 s, notify send_ping)"
    Idle --> Stopped: "Inbound Close / read Err / EOF / write Err / close()"

    Probing --> Probing: "check_liveness() (idempotent no-op, deadline unchanged)"
    Probing --> Probing: "on_traffic switch (preserves probe_deadline, finishes in-flight Ping)"
    Probing --> Idle: "Any inbound non-Close frame (probe_deadline = None, idle_deadline = now + 30 s)"
    Probing --> Stopped: "probe_deadline (10 s) elapsed (session.stop() + try_send Err)"
    Probing --> Stopped: "Ping or Text write Err / Close / read Err / EOF / close()"

    Stopped --> [*]
    Failed --> [*]
```

#### Liveness Transition Rules

1. **Inbound activity definition**: `Message::Text(_)`, `Message::Binary(_)`, `Message::Ping(_)`, `Message::Pong(_)`, and `Message::Frame(_)` all count as inbound activity. Only `Message::Close(_)`, `Err(_)`, and `None` (EOF) terminate the stream. Unreadable/unhandled `Text` frames still prove liveness even though they produce no `RelayMessage`.
2. **Idempotency rule**: Calling `check_liveness()` when `probe_deadline` is already `Some(_)` MUST NOT modify `probe_deadline` and MUST NOT notify `send_ping`.
3. **Probe write timeout rule**: Because `probe_deadline` is set at transition `Idle -> Probing` in `reader_task`, a `Ping` write blocked in `sink.send` (or queued behind a blocked `Text` write) is terminated when `probe_deadline` expires and `session.stop()` wakes `write_loop` via `Control::Stopped` / `stopped`.
4. **Control-frame visibility rule (`docs/specs/relays.md` A63)**: `Message::Ping` outbound and `Message::Ping` / `Message::Pong` inbound NEVER invoke `TrafficCallback` (`observer.sending`, `observer.finished`, `observer.received`).
5. **Terminal teardown ordering rule**: On every transition into `Stopped` from `read_loop`: `session.stop()` runs **before** `incoming.try_send(Err(...))`. On every transition into `Stopped` from `write_loop` (including a `Ping` write error): `session.stop()` runs, waking `reader_task` on `control.changed()` to drop `incoming`.

---

### 2.2 `Relay::check_connection()` Behavior Matrix (`fava-relay`)

```mermaid
stateDiagram-v2
    [*] --> Disconnected
    Disconnected --> Dialing: "demand added (Connecting)"
    Disconnected --> Disconnected: "check_connection() -> no-op"

    Dialing --> Connected: "connect Ok (failures = 0)"
    Dialing --> RetryingWait: "connect Err / 20 s timeout (failures += 1, reconnect_wait = WAITING)"
    Dialing --> Dialing: "check_connection() -> no-op (in-flight dial kept)"

    Connected --> Connected: "check_connection() -> active_transport.check_liveness()"
    Connected --> PostDropWait: "session ends with demand (Connecting, reconnect_wait = WAITING)"
    Connected --> Disconnected: "session ends without demand (reconnect_wait = NOT_WAITING)"

    RetryingWait --> Dialing: "backoff elapsed (failures preserved)"
    RetryingWait --> Dialing: "check_connection() -> Forced (failures = 0, immediate dial)"
    RetryingWait --> RetryingWait: "new Req/Send demand wakeup (backoff preserved)"

    PostDropWait --> Dialing: "100 ms elapsed"
    PostDropWait --> Dialing: "check_connection() -> Forced (immediate dial)"
```

#### Per-State Truth Table

| `Relay::connection()` | Internal Substate | `active_transport` | `reconnect_wait` | Effect of `Relay::check_connection()` | Effect of Normal Demand Wakeup (`Req`/`Send`) |
|---|---|---|---|---|---|
| `Disconnected` | Idle, no demand | `None` | `NOT_WAITING` | No-op (creates zero demand, opens zero socket) | Transitions to `Connecting` and dials |
| `Connecting` | In-flight `transport.connect` | `None` | `NOT_WAITING` | No-op (leaves bounded `20 s` dial running; zero stale wakeup stored) | Queued for write once connected |
| `Connecting` | Post-drop `100 ms` pause (demand present) | `None` | `WAITING` | CAS `WAITING -> FORCED`, cuts pause short (`ReconnectWait::Forced`), resets `failures = 0`, dials immediately | Waits out `100 ms` |
| `Connected` | Active session | `Some(conn)` | `NOT_WAITING` | Calls `conn.check_liveness()` (idempotent immediate `Ping`) | Writes new `REQ`/`EVENT` on open session |
| `Retrying` | Backoff wait (`200 ms` .. `5 min`) | `None` | `WAITING` | CAS `WAITING -> FORCED`, cancels wait (`ReconnectWait::Forced`), resets `failures = 0`, dials immediately | Preserves backoff wait unchanged |

---

## 3. Cross-Layer Propagation

1. **App / Platform Wake Hook** (`NSWorkspace.didWakeNotification`, `NWPathMonitor`, etc.)
   - Swift/UniFFI: `fava.checkConnections()` -> `FavaRelayPools::check_connections()`
   - Rust: `fava.check_connections()` (delegating to `fava.pool().check_connections()`)
2. **`FavaRelayPools::check_connections(&self)`** (`crates/fava-relay-pools/src/lib.rs`)
   - Reads `self.inner.relays.snapshot()` (`Arc<[Relay]>`, lock-free).
   - Calls `relay.check_connection()` on every pooled single-socket `Relay` (covering all URLs and all NIP-42 account-split sockets).
   - Creates no `Relay` entries and no connection demand.
3. **`Relay::check_connection(&self)`** (`crates/fava-relay/src/relay.rs`)
   - Acts per the truth table in §2.2 above.
4. **`TransportConnection::check_liveness(&self)`** (`crates/fava-relay/src/transport.rs`, implemented in `fava-transport-websocket`, `fava-transport-mock`, and forwarded by `examples/fava-repl/modules/network/switch.rs`)
   - In `fava-transport-websocket`: calls `session.check_liveness.notify_one()` if not stopped.
5. **Recovery on Probe Failure**
   - `fava-transport-websocket` stops session -> `fava-relay` exits session loop -> `Relay::authentication()` resets to `Unauthenticated`, `ReqProgress` resets to `{ state: Pending, eose: false }`, `Relay::connection()` leaves `Connected` -> reconnects and replays all retained `REQ`s and pending `SendHandle`s automatically.
