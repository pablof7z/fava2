# Implementation Plan: WebSocket Liveness Recovery, Dial Timeout, and App-Triggered Wake Check

**Branch**: `020-websocket-liveness-recovery` | **Date**: 2026-12-03 | **Spec**: [spec.md](spec.md)

**Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md), [Contracts](contracts/liveness-and-wake.md), [Quickstart](quickstart.md)

## Summary

Resolve silent WebSocket connection hangs (`feedback/websocket-silent-connection.md`), bound hung dials, and let apps trigger immediate socket checks on OS wake or network transitions across four existing crates with zero new dependencies:

1. **`fava-transport-websocket`**: Bound `connect_async` with `CONNECT_DEADLINE = 20 s`; monitor every open session by default with `IDLE_PING_INTERVAL = 30 s` and `PONG_TIMEOUT = 10 s` (bounding the `Ping` write itself); treat any inbound non-Close frame as proof of liveness; keep `Ping`/`Pong` control frames out of `on_traffic` (`docs/specs/relays.md` A63); persist liveness timers and cancel-safe `Sink::send` across `Plain` <-> `Arc<Monitor>` observer switches; stop the session before non-blocking `incoming.try_send` on terminal teardown (and select `control.changed()` during normal `incoming.reserve()`) so full `incoming` channels never deadlock shutdown; implement `TransportConnection::check_liveness()` for idempotent immediate `Ping` probing.
2. **`fava-relay`**: Add default no-op `TransportConnection::check_liveness(&self) {}` and synchronous `Relay::check_connection(&self)` that probes `Connected` sessions, cuts backoff short + resets `failures = 0` on `Retrying` or post-drop waiting relays using a 3-state atomic `reconnect_wait` (`NOT_WAITING`/`WAITING`/`FORCED`) (leaving normal demand backoff untouched), leaves in-flight dials running, and no-ops when `Disconnected`.
3. **`fava-relay-pools` & `fava`**: Add lock-free `FavaRelayPools::check_connections(&self)` iterating `relays.snapshot()`, `Fava::check_connections(&self)` in `crates/fava/src/lib.rs` (Option A, confirmed by the user), and UniFFI `Fava.checkConnections()` in `crates/fava/src/uniffi.rs`.
4. **Test transport, REPL wrapper, live E2E fixture, & canonical specs**: Record liveness probe counts in `fava-transport-mock`, forward `check_liveness()` in `examples/fava-repl/modules/network/switch.rs` (`Tracked`), add a 3-line `opcode == 9` Pong reply in `fixtures/e2e-support/live/run-scripted-relay.py`, and reconcile `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relays.md`, `docs/specs/fava.md`, crate READMEs, crate specs, and `docs/notes/nmp-audit/decisions.md`.

## Technical Context

**Language/Version**: Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace; Python 3 for live E2E fixture (`fixtures/e2e-support/live/run-scripted-relay.py`).

**Primary Dependencies**: Zero new crates, zero new Cargo/Bazel dependency edges (`tokio`, `tokio-tungstenite 0.30.0`, `futures-util`, `reqwest` already present).

**Storage**: N/A (zero persistence or schema changes).

**Testing**: `cargo test` and `tools/bazelw test` across `fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava-transport-mock`, `fava`, `examples/fava-repl`, and `fixtures/e2e-support` (unit + loopback TCP/WebSocket + Cucumber BDD suites with `fail_on_skipped()`).

**Target Platform**: Cross-platform Rust library workspace + Swift/UniFFI bindings (`--features uniffi`) for macOS/iOS apps.

**Performance Goals**: Zero polling; zero extra wire frames on active connections; 1 tiny WebSocket Ping per 30 s per idle connected relay; lock-free `FavaRelayPools::check_connections()` via `Arc<[Relay]>` snapshot; zero monitoring overhead when `on_traffic` is detached.

**Constraints**:
- Default-on liveness and dial timeout with no runtime feature flags and no public timeout configuration knobs (`AGENTS.md`).
- Strictly preserve `docs/specs/relays.md` A63 (`Ping`/`Pong` excluded from `on_traffic`), `Sink::send` cancel-safety across observer switches, and existing exponential backoff behavior on ordinary demand wakeups.
- Scope kept strictly to silent WebSocket liveness, dial timeout, terminal `read_loop` teardown safety, and app-triggered wake checks (no `005-relay-transport-reliability` scope creep such as `TCP_NODELAY`, NIP-11 `.replacen`, `SendHandle` 30 s reply timeout, `NOTICE`, or `User-Agent`).

**Scale/Scope**: Surgical change across 4 library crates (`fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava`), 1 mock crate (`fava-transport-mock`), 1 REPL transport wrapper (`examples/fava-repl`), 1 Python E2E fixture (`run-scripted-relay.py`), and canonical docs/specs.

## Constitution Check

*GATE: Evaluated before Phase 0 research and re-checked after Phase 1 design.*

### Pre-Design Gate (Before Phase 0)

| Principle | Gate Check |
|---|---|
| **I. Human Decisions Govern Behavior** | Serves the user's 2026-12-03 confirmation of `30 s` idle Ping / `10 s` Pong timeout / `20 s` dial timeout, Part 2 (app-triggered wake/online check), and Option A (`Fava::check_connections(&self)` + UniFFI `Fava.checkConnections()`). |
| **II. One Owner per Concern** | `fava-transport-websocket` owns socket dial timeout, Ping/Pong framing, and liveness timers; `fava-relay` owns reconnect backoff, state transitions, and replay; `fava-relay-pools` owns iterating pooled `Relay` handles; apps own OS sleep/reachability hooks. Zero state polling anywhere. |
| **III. One Way to Do a Thing** | Default-on liveness works identically for every caller with zero config flags. App wake checks compose cleanly down the existing ownership stack (`Fava` -> `FavaRelayPools` -> `Relay` -> `TransportConnection`), with Option A confirmed by the user so Rust and Swift share the same top-level verb. |
| **IV. Build the Smallest Sound Design** | Zero new crates, zero new dependencies, zero third timer task, zero `SystemTime` polling, zero public timeout knobs. |
| **V. Prefer Clean Breaks to Technical Debt** | No feature flags, no compatibility shims; replaces the unbounded `connect_async` and blocking terminal `incoming.send` directly and reconciles all affected canonical specs in the same change. |

**Pre-Design Gate Result**: PASS.

### Post-Design Re-Check (After Phase 1 Design & Contracts)

| Principle | Post-Design Verification |
|---|---|
| **I. Human Decisions Govern Behavior** | Every settled number (`30 s`, `10 s`, `20 s`), Part 2 inclusion, and Option A (`Fava::check_connections`) matches the user's 2026-12-03 confirmation. |
| **II. One Owner per Concern** | Confirmed in `data-model.md`: `Liveness` lives solely inside `fava-transport-websocket`'s `reader_task` (zero shared mutex); `Wake` reconnect cancellation lives solely inside `fava-relay`; `FavaRelayPools::check_connections` reads only its own `relays` snapshot; `fava` adds zero state or transport knowledge. |
| **III. One Way to Do a Thing** | Verified `TransportConnection::check_liveness` has one default no-op contract implemented once per transport; `Relay::check_connection` is the single wake verb per relay; `Fava::check_connections()` and UniFFI `Fava.checkConnections()` delegate directly to `FavaRelayPools::check_connections()`. |
| **IV. Build the Smallest Sound Design** | Verified total production footprint is ~155–205 LOC across 6 files, 0 new deps, 0 background tasks added, and `Message::Ping(Default::default())` avoids even adding `bytes` to `fava-transport-websocket`. |
| **V. Prefer Clean Breaks to Technical Debt** | Confirmed zero shims, zero feature flags, and full spec reconciliation plan across `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/{relays,fava}.md`, `README.md`s, `specs/crates/*/spec.md`, and `docs/notes/nmp-audit/decisions.md`. |

**Post-Design Gate Result**: PASS.

## Project Structure

### Documentation (this feature)

```text
specs/020-websocket-liveness-recovery/
├── spec.md                           # Feature specification (user stories, FRs, success criteria)
├── plan.md                           # This file (Phase 0 + Phase 1 plan)
├── research.md                       # Phase 0 decisions, alternatives, fixture audit, cost table
├── data-model.md                     # Liveness & Wake state machines, entities, truth tables
├── quickstart.md                     # Runnable validation scenarios & verification commands
├── contracts/
│   └── liveness-and-wake.md          # Rust & UniFFI interface contracts
└── tasks.md                          # Phase 2 output (/speckit-tasks — NOT created here)
```

### Source Code (repository root)

```text
crates/
├── fava-transport-websocket/
│   ├── README.md                     # Document 20 s dial timeout, 30 s/10 s liveness, check_liveness, teardown
│   ├── src/
│   │   ├── lib.rs                    # Timings (pub(crate)), CONNECT/IDLE/PONG constants, loopback Relay recovery tests
│   │   ├── connection.rs             # Timed connect_async, Liveness state, Ping write, check_liveness, non-deadlocking teardown
│   │   └── connection/tests.rs       # Deterministic unit tests (idle Ping, Pong, timeout, stalled write, full incoming, on_traffic switch, dial timeout, burst check_liveness)
│   └── tests/
│       ├── bdd.rs                    # Add BDD steps for liveness/check_liveness
│       └── features/                 # Add liveness & wake scenarios
├── fava-relay/
│   ├── README.md                     # Document TransportConnection::check_liveness & Relay::check_connection
│   ├── src/
│   │   ├── transport.rs              # TransportConnection::check_liveness(&self) {}
│   │   └── relay.rs                  # Wake 3-state reconnect_wait, ReconnectWait, Relay::check_connection(&self), unit tests
│   └── tests/
│       ├── bdd.rs                    # Add check_connection BDD steps
│       └── features/                 # Add check_connection scenarios
├── fava-relay-pools/
│   ├── src/lib.rs                    # FavaRelayPools::check_connections(&self) + unit tests
│   └── tests/
│       ├── bdd.rs                    # Add pool check_connections BDD steps
│       └── features/                 # Add pool check_connections scenarios
├── fava/
│   └── src/
│       ├── lib.rs                    # Fava::check_connections(&self) (Option A, confirmed) + unit test
│       └── uniffi.rs                 # Fava::uniffi_check_connections -> checkConnections()
└── fava-transport-mock/
    └── src/lib.rs                    # Session/RelayState liveness_checks counter, Writer::check_liveness, MockSession/MockRelay::liveness_checks

examples/
└── fava-repl/
    └── modules/network/switch.rs     # Forward Tracked::check_liveness(&self) -> self.0.check_liveness()

fixtures/
└── e2e-support/live/
    └── run-scripted-relay.py         # Reply Pong (0x8A + payload) on opcode == 9 Ping

docs/ & specs/crates/
├── docs/EXPLICIT_REQUIREMENTS.md     # Quote user's 2026-12-03 confirmation & wake-check request under fava-relay and fava-relay-pools
├── docs/specs/relays.md              # Update A4, A23, Design; add A67 (WS liveness + dial timeout) & A68 (check_liveness/check_connection/check_connections)
├── docs/specs/fava.md                # Add A59 (Fava check_connections / UniFFI checkConnections)
├── docs/notes/nmp-audit/decisions.md # Update #3: mark dial timeout & Ping/Pong + wake check settled; leave User-Agent open
└── specs/crates/
    ├── fava-transport-websocket/spec.md
    ├── fava-relay/spec.md
    ├── fava-relay-pools/spec.md
    └── fava/spec.md
```

**Structure Decision**: Strictly confined to existing workspace crates, one REPL wrapper, one live E2E fixture, and canonical specs. Zero new crates, zero new dependencies.

---

## Exact File-by-File Edit Plan

### 1. `crates/fava-relay/src/transport.rs`
- Add `fn check_liveness(&self) {}` with doc comment to `TransportConnection` (default no-op).

### 2. `crates/fava-transport-websocket/src/lib.rs` & `connection.rs`
- In `lib.rs`:
  - Define crate-internal `pub(crate) const CONNECT_DEADLINE: Duration = Duration::from_secs(20);`, `IDLE_PING_INTERVAL: Duration = Duration::from_secs(30);`, `PONG_TIMEOUT: Duration = Duration::from_secs(10);`.
  - Define `pub(crate) struct Timings { pub(crate) connect_deadline: Duration, pub(crate) idle_ping_interval: Duration, pub(crate) pong_timeout: Duration }` with `Timings::DEFAULT` (`20 s`, `30 s`, `10 s`).
  - Store `timings: Timings` on `WebSocketTransport` (defaulting to `Timings::DEFAULT`), add `#[cfg(test)] pub(crate) fn with_timings(timings: Timings) -> Self`, and pass `self.timings` to `connection::open(relay, self.timings)`.
  - Add real loopback `Relay` + `WebSocketTransport` recovery tests using short `Timings` covering:
    - silent socket after `EOSE` -> `Ping` -> liveness timeout -> `Relay` reconnects, resets `eose`, replays `REQ`, regains `eose = true`;
    - quiet responsive relay answering `Ping` with `Pong` -> stays `Connected` with `1` connect;
    - blackholed TCP accept (no HTTP 101) -> dial timeout -> `Relay::connect_error()` set and `Connection::Retrying`;
    - `Relay::check_connection()` on a silent `Connected` socket -> immediate `Ping` -> recovery within `pong_timeout`.
- In `connection.rs`:
  - Wrap `tokio_tungstenite::connect_async(relay.as_str())` in `tokio::time::timeout(timings.connect_deadline, ...)`, mapping elapsed timeout to `TransportError::new("WebSocket connect timed out")`.
  - Add `check_liveness: tokio::sync::Notify` and `send_ping: tokio::sync::Notify` to `Session`.
  - Implement `TransportConnection::check_liveness(&self)` on `Connection`: if `!*self.session.stopped.borrow()`, call `self.session.check_liveness.notify_one()`.
  - Introduce `struct Liveness { timings: Timings, idle_deadline: Instant, probe_deadline: Option<Instant> }` and `pending_incoming: Option<RelayMessage>` owned by `reader_task` and passed across `run_reader` -> `reader_task` -> `read_loop` -> `run_reader` so observer switches preserve timers and buffered decoded messages.
  - In `read_loop`:
    - If `pending_incoming` is `Some`, flush it via `tokio::select! { _ = control.changed() => return, permit = incoming.reserve() => ... }` (calling `session.stop(); return;` if `incoming` receiver dropped).
    - Compute `next_deadline = liveness.probe_deadline.unwrap_or(liveness.idle_deadline)`.
    - Select across `control.changed()`, `session.check_liveness.notified()`, `tokio::time::sleep_until(next_deadline)`, and `stream.next()`:
      - `check_liveness.notified()`: if `probe_deadline.is_none()`, arm `probe_deadline = Some(Instant::now() + timings.pong_timeout)` and call `session.send_ping.notify_one()`; if already `Some`, no-op (never resets deadline).
      - `sleep_until(next_deadline)`: if `probe_deadline.is_some()`, call `session.stop()`, `let _ = incoming.try_send(Err(TransportError::new("WebSocket liveness timeout")));`, and return; else arm `probe_deadline` and call `session.send_ping.notify_one()`.
      - `stream.next()`:
        - `Some(Ok(Message::Close(frame)))` / `Some(Err(err))` / `None`: call `session.stop()`, then `let _ = incoming.try_send(Err(...));`, and return.
        - Any other `Some(Ok(msg))` (`Text`, `Binary`, `Ping`, `Pong`, `Frame`): clear `probe_deadline = None`, reset `idle_deadline = Instant::now() + timings.idle_ping_interval`. Only `Message::Text(text)` invokes `observer.received(text.as_str())` and `decode(text.as_str())`; decoded `Ok(Some(relay_msg))` is stored in `pending_incoming` and delivered through the `reserve()` path. `Ping`/`Pong`/`Binary` never touch `observer`.
  - In `write_loop`:
    - Select `biased;` across `control.changed()`, `session.send_ping.notified()`, and `commands.recv()`.
    - On `send_ping.notified()`: send `Message::Ping(Default::default())` via `tokio::pin!(sending)` without invoking `observer`. If `control.changed()` fires mid-send, abort immediately when `*stopped.borrow()` is `true`, otherwise finish `&mut sending` (selecting `stopped.changed()`) before returning to `run_writer` (preserving `Sink::send` cancel-safety). If sending `Ping` returns `Err(_)`, call `session.stop(); return;`.
- In `crates/fava-transport-websocket/src/connection/tests.rs`:
  - Update existing `Session` construction in `switching_finishes_the_existing_write_with_its_original_observer` for the new `Notify` fields.
  - Add focused unit tests covering: idle `Ping` + `Pong` retention, any inbound non-Close frame resetting idle timer and satisfying pending probe, silent peer `probe_deadline` expiry, stalled `Ping` write bounded by `probe_deadline` (`GatedSink`), full 32-slot `incoming` channel teardown without deadlock, `on_traffic` switch preserving `Liveness` + finishing in-flight `Ping` + excluding `Ping`/`Pong` from `TrafficCallback`, `check_liveness()` immediate probe + burst idempotency, and `connect_deadline` expiry.

### 3. `crates/fava-relay/src/relay.rs`
- Extend `Wake` with `reconnect_now: Notify` and a single 3-state `reconnect_wait: AtomicU8` (`NOT_WAITING = 0`, `WAITING = 1`, `FORCED = 2`).
- Add internal `enum ReconnectWait { Elapsed, Forced, Stopped }`.
- Update `wait_to_reconnect(&Weak<Inner>, &Wake, Duration) -> ReconnectWait` to check `wake.reconnect_wait.load(Ordering::Acquire) == FORCED` before and after `forced.as_mut().enable()`, and select across `sleep_until(deadline)`, `forced` (ignoring leftover permits unless state == `FORCED`), and `wake.notify.notified()` (only returning `Stopped` when `inner.strong_count() == 0`, preserving backoff on normal demand).
- Update `Relay::run` at both reconnect-wait call sites:
  - Failed dial (`Retrying`): store `WAITING` before `set_connection(Retrying)`, await `wait_to_reconnect`, atomically swap back to `NOT_WAITING` (`let forced = wake.reconnect_wait.swap(NOT_WAITING, Ordering::AcqRel) == FORCED;`); on `Stopped`, return; if `forced`, reset `failures = 0` and continue.
  - Post-drop pause: only store `WAITING` when `has_demand(&strong)` is `true` (leaving `NOT_WAITING` when transitioning to `Disconnected`); atomically swap back to `NOT_WAITING` after `wait_to_reconnect`; on `Stopped`, return; if `forced`, reset `failures = 0` and continue.
- Add `pub fn check_connection(&self)` on `Relay`:
  - If `active_transport` is `Some(active)`: call `active.check_liveness()` and return.
  - Else if `wake.reconnect_wait.compare_exchange(WAITING, FORCED, Ordering::AcqRel, Ordering::Acquire).is_ok()`: call `wake.reconnect_now.notify_one()`.
- Add unit tests in `crates/fava-relay/src/relay.rs` and Cucumber BDD scenarios in `crates/fava-relay/tests/` covering `Connected`, `Retrying` (backoff cancel + `failures` reset to `200 ms`), ordinary demand preserving backoff, in-flight dial burst safety (no stale wakeup), post-drop pause, and `Disconnected` no-op.

### 4. `crates/fava-transport-mock/src/lib.rs`
- Add `liveness_checks: AtomicUsize` to `Session` and `RelayState`.
- Implement `TransportConnection::check_liveness(&self)` on `Writer`: increment `self.session.liveness_checks` and (if live) `relay.liveness_checks`.
- Expose `pub fn liveness_checks(&self) -> usize` on `MockSession` and `MockRelay`.

### 5. `crates/fava-relay-pools/src/lib.rs`
- Add `pub fn check_connections(&self)` iterating `self.inner.relays.snapshot()` lock-free and calling `relay.check_connection()` on each pooled `Relay`.
- Add unit tests and BDD scenarios verifying mixed states (`Connected`, `Retrying`, `Connecting` in-flight, `Disconnected`), NIP-42 multi-socket per URL coverage, and zero created relays/demand.

### 6. `crates/fava/src/lib.rs` & `crates/fava/src/uniffi.rs`
- `crates/fava/src/lib.rs`: Add `pub fn check_connections(&self)` calling `self.inner.relays.check_connections()` (Option A, confirmed), plus unit test.
- `crates/fava/src/uniffi.rs`: Add `#[uniffi::method(name = "checkConnections")] fn uniffi_check_connections(&self)` calling `self.check_connections()`, plus unit test.

### 7. `examples/fava-repl/modules/network/switch.rs`
- Implement `fn check_liveness(&self) { self.0.check_liveness(); }` on `impl TransportConnection for Tracked`.

### 8. `fixtures/e2e-support/live/run-scripted-relay.py` (+ Audit of `run-publication-relay.py`)
- Update `receive_json(reader, writer, buffer)` in `fixtures/e2e-support/live/run-scripted-relay.py` to reply with WebSocket `Pong` (`writer.write(bytes([0x8A, len(payload)]) + payload); await writer.drain()`) on `opcode == 9` before continuing the frame loop.
- Leave `run-auth-relay.py` and `run-post-handshake-close.py` untouched (verified already replying Pong).
- Leave `run-publication-relay.py` untouched per audit in `research.md` §7 (its `silence` mode deliberately sinks all bytes after the first `EVENT` and finishes in `< 2 s`).

### 9. Canonical Spec & Documentation Reconciliation
- `docs/EXPLICIT_REQUIREMENTS.md`: Under `## fava-relay and fava-relay-pools`, add `### WebSocket liveness, dial timeout, and app-triggered wake checks` quoting the user's exact 2026-12-03 confirmation and wake-check request verbatim.
- `docs/specs/relays.md`:
  - Quote the user's 2026-12-03 words under `## Requested`.
  - Add **A67** (WebSocket liveness `30 s` idle Ping / `10 s` Pong timeout bounding Ping write, `20 s` dial timeout, control frames excluded from `on_traffic`, deadlock-free terminal teardown, default-on with zero public timeout knobs).
  - Add **A68** (App-triggered wake / connectivity check: `TransportConnection::check_liveness`, `Relay::check_connection` per-state behavior & backoff reset, `FavaRelayPools::check_connections`).
  - Update **A4**, **A23**, and `## Design` (`### Connection`, `### Wire and transport`).
- `docs/specs/fava.md`: Add **A59** recording `Fava::check_connections()` (Option A, confirmed) and UniFFI `Fava.checkConnections()`.
- `crates/fava-transport-websocket/README.md` & `crates/fava-relay/README.md`: Update behavior and API tables for dial timeout, idle Ping/Pong liveness, `check_liveness`, and `check_connection`.
- `specs/crates/fava-transport-websocket/spec.md`: Promote connect timeout and client Ping/Pong liveness from "Owner-Gated Decisions" to verified FRs and update BDD scenario descriptions.
- `specs/crates/fava-relay/spec.md`, `specs/crates/fava-relay-pools/spec.md`, `specs/crates/fava/spec.md`: Add FRs and acceptance scenarios for `check_liveness`, `check_connection`, and `check_connections` / `checkConnections()`.
- `docs/notes/nmp-audit/decisions.md`: Update row `#3` to mark (a) dial timeout (`20 s`) and (b) client Ping/Pong (`30 s` / `10 s`) + explicit app-triggered wake check (`check_connections`) as settled in `020-websocket-liveness-recovery`, leaving only (c) `User-Agent` header open.

---

## Complexity & Cost Accounting

Zero Constitution violations. Cost and blast radius are reported per `AGENTS.md` ("say what it would cost before building it") so the user has full visibility into both the confirmed liveness/dial work and the proposed wake-check surface:

| Slice | Crates / Files Touched | Est. Production LOC | New Deps | New Public API | Runtime Overhead |
|---|---|---|---|---|---|
| **Part 1: Auto Ping/Pong (`30 s` / `10 s`) + `20 s` Dial Timeout + Deadlock-Free Teardown** *(user-confirmed)* | `fava-transport-websocket` (`lib.rs`, `connection.rs`), `fixtures/e2e-support/live/run-scripted-relay.py` | ~100–130 LOC | 0 | 0 | 1 ~6-byte Ping per 30 s per idle connected relay; 0 frames when active |
| **Part 2: App-Triggered Wake Check** *(user-confirmed, Option A)* | `fava-relay` (`transport.rs`, `relay.rs`), `fava-transport-websocket` (`connection.rs`), `fava-relay-pools` (`lib.rs`), `fava` (`lib.rs`, `uniffi.rs`), `fava-transport-mock` (`lib.rs`), `examples/fava-repl` (`switch.rs` + module bindings) | ~55–75 LOC | 0 | `TransportConnection::check_liveness`, `Relay::check_connection`, `FavaRelayPools::check_connections`, `Fava::check_connections`, UniFFI `Fava.checkConnections()` | 0 when unused (no tasks, no timers, no polling; 1 `Notify` + 1 `AtomicU8` per `Relay`, 1 `Notify` per open WS session) |

### Confirmed Design Decisions (No Remaining Open Questions)

- **Part 1 timings**: `30 s` idle -> WebSocket `Ping`, `10 s` `Pong`/inbound-activity timeout (bounding `Ping` write), `20 s` dial timeout (`CONNECT_DEADLINE`) — **confirmed**.
- **Part 2 wake/online check**: **Included** — **confirmed**.
- **Rust `Fava` entry point**: **Option A confirmed** — expose `Fava::check_connections(&self)` in `crates/fava/src/lib.rs` (delegating to `self.inner.relays.check_connections()`) alongside UniFFI `Fava.checkConnections()`, `FavaRelayPools::check_connections(&self)`, `Relay::check_connection(&self)`, and `TransportConnection::check_liveness(&self)`.
