# Interface Contracts: WebSocket Liveness Recovery & Wake Check

**Feature**: `020-websocket-liveness-recovery` | **Date**: 2026-12-03

This document specifies the Rust and UniFFI public contracts introduced or updated by `020-websocket-liveness-recovery`, along with behavioral guarantees across `fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava`, `fava-transport-mock`, and `examples/fava-repl`.

---

## 1. `fava-relay`: `TransportConnection::check_liveness`

**Location**: `crates/fava-relay/src/transport.rs`

```rust
pub trait TransportConnection: Send + Sync + 'static {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>>;
    fn close(&self);
    fn on_traffic(
        &self,
        _callback: Option<TrafficCallback>,
    ) -> BoxFuture<Result<(), TransportError>> { /* existing default */ }

    /// Prompts the transport to verify liveness on this open session (for example by sending a
    /// WebSocket Ping). Idempotent while a probe is already in flight. Transports without a
    /// liveness probe keep this default no-op.
    fn check_liveness(&self) {}
}
```

### Contract Guarantees
- **Synchronous & non-blocking**: Returns immediately without awaiting I/O; safe to call from any thread or synchronous callback.
- **Idempotent**: Repeated calls while a probe is already pending MUST NOT reset the pending probe deadline or send duplicate probe frames.
- **No-op on stopped connections**: Calling `check_liveness()` after the connection has closed or failed does nothing and never panics.
- **Non-breaking trait addition**: Default empty body means custom/test `TransportConnection` implementations compile unchanged.
- **Forwarding wrappers**: Any delegating `TransportConnection` wrapper (specifically `Tracked` in `examples/fava-repl/modules/network/switch.rs`) MUST forward `check_liveness(&self)` to its inner `TransportConnection`.

---

## 2. `fava-transport-websocket`: Default-On Liveness & Dial Timeout

**Locations**: `crates/fava-transport-websocket/src/lib.rs`, `crates/fava-transport-websocket/src/connection.rs`

No new public types, constructors, or configuration setters are added to `WebSocketTransport`.

### Behavioral Contract
1. **Dial timeout (`CONNECT_DEADLINE = 20 s`)**:
   - `WebSocketTransport::connect(relay)` wraps `tokio_tungstenite::connect_async(relay.as_str())` in a `20 s` timeout covering DNS, TCP connect, TLS handshake, and WebSocket upgrade.
   - Expiry resolves `Err(TransportError::new("WebSocket connect timed out"))`.
2. **Idle Ping (`IDLE_PING_INTERVAL = 30 s`)**:
   - Measured from session open and reset on every inbound non-Close WebSocket frame (`Text`, `Binary`, `Ping`, `Pong`, `Frame` — including unreadable or unhandled text).
   - When `30 s` elapses with no inbound non-Close frame, the session initiates a liveness probe: sets `probe_deadline = now + 10 s` and sends `Message::Ping(Default::default())`.
3. **Probe deadline (`PONG_TIMEOUT = 10 s`)**:
   - Starts when the probe is initiated (whether by the `30 s` idle timer or by `TransportConnection::check_liveness()`), bounding both writing the `Ping` frame and waiting for peer activity.
   - Any inbound non-Close frame clears `probe_deadline` and resets `idle_deadline = now + 30 s`.
   - If `probe_deadline` expires with no inbound non-Close frame, `read_loop` calls `session.stop()`, attempts non-blocking `incoming.try_send(Err(TransportError::new("WebSocket liveness timeout")))`, and exits.
   - If writing `Message::Ping` returns an immediate socket error, `write_loop` calls `session.stop()` and exits, closing `incoming` and terminating the session immediately.
4. **Control-frame exclusion from `on_traffic` (`docs/specs/relays.md` A63)**:
   - Outbound `Ping` and inbound `Ping`/`Pong` frames NEVER invoke `TrafficCallback`.
   - Switching `on_traffic` (`Some` / `None`) preserves `idle_deadline`, `probe_deadline`, any in-flight `Sink::send`, and any pending decoded `RelayMessage` waiting on `incoming`.
5. **Deadlock-free terminal teardown**:
   - Every terminal read path (`Message::Close`, stream `Err`, stream `None` EOF, `probe_deadline` expiry) calls `session.stop()` before non-blocking `incoming.try_send(err)`.
   - Normal `Ok(RelayMessage)` delivery selects `control.changed()` alongside `incoming.reserve()` so a full 32-slot `incoming` channel cannot block `session.stop()` or `on_traffic` switching.

---

## 3. `fava-relay`: `Relay::check_connection`

**Location**: `crates/fava-relay/src/relay.rs`

```rust
impl Relay {
    /// Checks this relay's connection immediately:
    /// - `Connected`: prompts the active transport to run a liveness probe (`check_liveness`).
    /// - `Retrying` or post-drop reconnect wait (with active demand): cancels the wait, resets
    ///   consecutive failures to `0`, and dials immediately.
    /// - `Connecting` with an in-flight dial: leaves the bounded dial running undisturbed.
    /// - `Disconnected`: no-op; creates no connection demand.
    pub fn check_connection(&self);
}
```

### Contract Guarantees
- **Synchronous & non-blocking**: Acquires at most the short `active_transport` mutex (never held across `.await`) or performs atomic loads/increments; returns immediately.
- **Creates zero demand**: Never opens a connection on a `Disconnected` relay with no active `Req` or `SendHandle`.
- **Safe under rapid callback bursts**:
  - `Connected`: delegates to idempotent `TransportConnection::check_liveness()`.
  - `Retrying` / post-drop wait: first call transitions `reconnect_wait` `WAITING -> FORCED`, cancels the wait, and resets `failures = 0`; subsequent calls see `FORCED` or `NOT_WAITING` while the new dial is in flight and leave the dial running.
  - A single 3-state atomic `reconnect_wait` (`NOT_WAITING` / `WAITING` / `FORCED`) prevents a `check_connection()` call from leaving behind a stale permit that would skip backoff on a later failure.
- **Normal demand backoff unchanged**: Opening a new `Req` or `SendHandle` while `Retrying` does NOT cancel backoff or reset `failures`.

---

## 4. `fava-relay-pools`: `FavaRelayPools::check_connections`

**Location**: `crates/fava-relay-pools/src/lib.rs`

```rust
impl FavaRelayPools {
    /// Prompts every existing pooled relay to check its connection (`Relay::check_connection`).
    /// Lock-free snapshot traversal; creates no relays and no connection demand.
    pub fn check_connections(&self);
}
```

### Contract Guarantees
- Reads `self.inner.relays.snapshot()` (`Arc<[Relay]>`, lock-free) and calls `relay.check_connection()` on each element, covering every known URL and every concurrent NIP-42 account-split socket.
- Creates no new `Relay` instances, mutates no pool map, and creates no connection demand.
- Synchronous, non-blocking, safe to invoke from UI/platform wake callbacks.

---

## 5. `fava`: App-Facing & UniFFI Surface

### 5.1 UniFFI / Swift (`crates/fava/src/uniffi.rs`) — Settled

```rust
#[fava_uniffi::export]
impl Fava {
    /// Checks every pooled relay connection after system wake or network change:
    /// `fava.pool().check_connections()`.
    #[uniffi::method(name = "checkConnections")]
    fn uniffi_check_connections(&self) {
        self.pool().check_connections();
    }
}
```

Projected in Swift as:
```swift
fava.checkConnections()
```

### 5.2 Rust `Fava` (`crates/fava/src/lib.rs`) — Settled (Option A)

```rust
impl Fava {
    /// Checks every pooled relay connection (`self.pool().check_connections()`):
    /// probes `Connected` sockets immediately, cancels backoff on `Retrying` relays,
    /// and does nothing on `Disconnected` relays.
    pub fn check_connections(&self) {
        self.inner.relays.check_connections();
    }
}
```

---

## 6. `fava-transport-mock`: Test Introspection Contract

**Location**: `crates/fava-transport-mock/src/lib.rs`

```rust
impl MockRelay {
    /// Total `TransportConnection::check_liveness` calls received across sessions of this relay.
    pub fn liveness_checks(&self) -> usize;
}

impl MockSession {
    /// Total `TransportConnection::check_liveness` calls received on this specific session.
    pub fn liveness_checks(&self) -> usize;
}
```

Enables deterministic unit and Cucumber BDD tests in `fava-relay`, `fava-relay-pools`, and `fava` to verify `check_connection()` / `check_connections()` dispatch without real network sockets.
