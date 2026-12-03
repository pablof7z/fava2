# Quickstart Validation Guide: WebSocket Liveness Recovery & Wake Check

**Feature**: `020-websocket-liveness-recovery` | **Date**: 2026-12-03

This guide lists the runnable commands and validation scenarios that prove `020-websocket-liveness-recovery` end-to-end once implemented. For exact state machines and API signatures, see [data-model.md](data-model.md) and [contracts/liveness-and-wake.md](contracts/liveness-and-wake.md).

---

## Prerequisites

- Run all commands inside the feature worktree:
  ```bash
  cd /Users/pablofernandez/Work/fava2/.claude/worktrees/020-websocket-liveness-recovery
  ```
- Rust toolchain `1.99` (edition `2024`) and Bazel wrapper `tools/bazelw` available (no new crates or lockfile changes).

---

## Scenario 1 — WebSocket Liveness, Dial Timeout, `on_traffic` Safety, and Teardown (`fava-transport-websocket`)

### Validation Commands
```bash
cargo test -p fava-transport-websocket
tools/bazelw test //crates/fava-transport-websocket/...
```

### Expected Outcomes
1. **Silent socket recovery (loopback + `Relay`)**: A loopback WebSocket server answers initial `REQ` with `EOSE` and then stops responding (ignoring client `Ping`). After `idle_ping_interval + pong_timeout` (fast crate-internal `Timings`), `WebSocketTransport` sends a `Ping`, drops the session with a liveness timeout `TransportError`, `Relay::connection()` leaves `Connected`, `ReqProgress.eose` resets to `false`, and `Relay` dials a second connection, replays the exact `REQ`, and regains `eose = true`.
2. **Responsive idle control**: A loopback WebSocket server sends no Nostr events after `EOSE` but answers every `Ping` with `Pong`. Across multiple `idle_ping_interval` periods, `Relay` stays continuously `Connected` with `1` connection total and `eose = true`.
3. **Inbound non-Close traffic resets idle timer & satisfies pending probe**: Incoming `Text` (including unreadable text), `Binary`, or server `Ping` resets the idle timer so no unnecessary `Ping` is sent, and satisfies an in-flight probe without disconnecting.
4. **Control-frame exclusion & `on_traffic` switching**: Attaching and detaching `on_traffic` during an active idle/probe window preserves the deadline, finishes any in-flight `Ping` or `Text` write cleanly, never drops a decoded `RelayMessage`, and delivers zero `Ping`/`Pong` frames to `TrafficCallback`.
5. **Stalled `Ping` write & full `incoming` channel teardown**: When the write sink blocks forever and/or all 32 `incoming` slots are full, `probe_deadline` still fires, `session.stop()` unblocks pending `write()` calls with `Err`, and the session terminates without deadlock.
6. **Dial timeout (`CONNECT_DEADLINE`)**: A loopback `TcpListener` that accepts TCP and never replies HTTP 101 causes `WebSocketTransport::connect` to return `Err(TransportError)` at `connect_deadline`, and `Relay` records `connect_error()` and enters `Connection::Retrying`.
7. **Immediate probe (`check_liveness`) & burst idempotency**: Calling `connection.check_liveness()` triggers an immediate `Ping` before `idle_ping_interval` elapses; repeated calls while a probe is pending send only `1` `Ping` and do not extend `probe_deadline`.

---

## Scenario 2 — Single-Relay Wake & Backoff Cancellation (`fava-relay` + `fava-transport-mock`)

### Validation Commands
```bash
cargo test -p fava-transport-mock -p fava-relay
tools/bazelw test //crates/fava-transport-mock/... //crates/fava-relay/...
```

### Expected Outcomes
1. **`Connected` relay**: `relay.check_connection()` increments `mock_session.liveness_checks()` by `1` without disconnecting; calling it repeatedly while connected forwards to `TransportConnection::check_liveness()`.
2. **`Retrying` relay**: After consecutive connect failures escalate backoff (e.g. `200 ms` -> `400 ms` -> `800 ms`), `relay.check_connection()` immediately triggers the next dial (before backoff elapses) and resets `failures = 0` so if that dial fails, the next wait is `200 ms` (not `1600 ms`).
3. **Ordinary demand preserves backoff**: Opening a second `Req` or `SendHandle` while `Retrying` does NOT cancel backoff (`connection_lifecycle.feature` continues to pass unchanged).
4. **In-flight dial (`Connecting`)**: Calling `relay.check_connection()` (even 5 times in a burst) while `transport.connect` is pending does NOT cancel or duplicate the dial, and if that dial subsequently fails, normal `200 ms` backoff still applies (zero stale wakeup).
5. **Post-drop pause (`Connecting`, `RECONNECT_AFTER_DROP`)**: Calling `relay.check_connection()` during the `100 ms` post-drop pause with active demand dials immediately.
6. **`Disconnected` relay**: Calling `relay.check_connection()` with no demand triggers `0` connects and leaves `Connection::Disconnected`.

---

## Scenario 3 — Pool-Wide & `Fava` / UniFFI Wake Dispatch (`fava-relay-pools` + `fava` + `examples/fava-repl`)

### Validation Commands
```bash
cargo test -p fava-relay-pools -p fava -p fava-repl
tools/bazelw test //crates/fava-relay-pools/... //crates/fava/... //examples/fava-repl/...
```

### Expected Outcomes
1. **`FavaRelayPools::check_connections()`**: With mixed pooled relays (`Connected`, `Retrying`, `Connecting` in-flight, `Disconnected`, plus two NIP-42 account-split sockets for one URL), `pool.check_connections()` probes every `Connected` socket (both split sockets), wakes every `Retrying` relay immediately, leaves in-flight dials running, touches no `Disconnected` relay, and creates zero new relays or demands.
2. **`Fava` & UniFFI projection**: `fava.check_connections()` and UniFFI `checkConnections()` compile cleanly under `--features uniffi` and delegate to `FavaRelayPools::check_connections()`.
   ```bash
   cargo test -p fava --features uniffi
   ```
3. **`examples/fava-repl` `Switch` wrapper**: `Tracked::check_liveness()` forwards probes through `Switch` to the inner transport connection.

---

## Scenario 4 — Live E2E Scripted Relay Interoperability & Workspace Lint

### Validation Commands
```bash
# Live E2E fixture check (verifies run-scripted-relay.py replies Pong to Ping and E2E suites stay green)
tools/bazelw test //fixtures/e2e-support/...

# Format and Clippy checks across all touched crates
cargo fmt --check
cargo clippy --no-deps -p fava-transport-websocket -p fava-relay -p fava-relay-pools -p fava -p fava-transport-mock -p fava-repl --all-targets -- -D warnings
```

### Expected Outcomes
- `run-scripted-relay.py` answers WebSocket `Ping` (`opcode == 9`) with `Pong` (`0x8A` + payload).
- Zero formatting diffs, zero Clippy warnings, and 100% passing unit, integration, and Cucumber BDD tests (`fail_on_skipped()`).

---

## Scenario 5 — Real macOS Sleep/Wake Consumer Verification (`feedback/websocket-silent-connection.md`)

1. Launch a consumer app (e.g. Infra Monitor or a loopback live harness) subscribed to a relay (`Relay::connection() == Connected`, `Req::progress().eose == true`).
2. Sleep the Mac (lid close) while a remote publisher continues publishing events.
3. Wake the Mac:
   - **With `check_connections()` / `checkConnections()` hooked to `NSWorkspace.didWakeNotification` / `NWPathMonitor`**: dead sockets are probed immediately and recover within `<= 10 s` (or immediately on OS TCP error / backed-off `Retrying` redial).
   - **Without any app wake hook**: automatic `30 s` idle Ping + `10 s` Pong timeout detects the dead socket within `<= 40 s`, transitions feed out of `Current` while reconnecting, replays the `REQ`, and restores fresh events without relaunching the app.
