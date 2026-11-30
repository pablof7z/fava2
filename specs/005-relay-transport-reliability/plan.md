# Implementation Plan: Relay & WebSocket Transport Reliability

- **Branch**: `005-relay-transport-reliability`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land nine surgical, zero-new-dependency reliability fixes across `fava-relay` and `fava-transport-websocket` in one focused PR: restore the 30 s `Send` reply timeout (with explicit A16 `SendProgress.attempts` update), cancel in-flight `Transport::connect` on demand drop, fix flapping-relay reconnect loops / idle 100 ms stalls / missing backoff jitter, break the `read_loop` / `write_pending` shutdown deadlock, enable `TCP_NODELAY`, accept 3-field `OK` frames, expose `Relay::notices()`, harden NIP-11 fetching (preserving existing connection-refresh semantics via task abort), and add 6 real loopback TCP/RFC 6455 fault tests.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Target crates | `fava-relay` (`crates/fava-relay`), `fava-transport-websocket` (`crates/fava-transport-websocket`) |
| New dependencies | None (uses existing `tokio`, `tokio-tungstenite`, `std::collections::hash_map::RandomState`) |
| Public API additions | `Relay::notices(&self) -> Notices` and `pub struct Notices` (`fava_relay::Notices`) — requested by A18; no breaking changes to existing signatures |
| Out-of-scope owner knobs | `OK false` prefix policy, transport connect/write timeout durations, WebSocket Ping/Pong client keepalive & iOS suspend-gap probe, `User-Agent`, `Relay::refresh_nip11()` |
| Validation | `tools/bazelw test //crates/fava-relay:... //crates/fava-transport-websocket:... //crates/fava-publications:...`, `cargo test -p fava-relay -p fava-transport-websocket`, and `tools/bazelw build //...` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly implements explicit user requirements and specs (`relays.md` A15/A16 30 s send timeout, A18 `Relay::notices()`, under-validation on 3-field `OK`). Keeps every unresolved policy knob (`OK false` prefixes, connect/write timeout durations, Ping/Pong keepalive, `User-Agent`, `refresh_nip11()`) cleanly out of scope in Audit Part 2B. Records agent assumptions (`HEALTHY_SESSION = 10s`, -25% jitter range, `SendProgress.attempts` counting 30 s rewrites, passive `Notices`) in `docs/specs/relays.md`. |
| II. One Owner per Concern | `fava-relay` owns send reply timeout, reconnect backoff, connect demand cancellation, `NOTICE` fan-out, and NIP-11 task lifecycle; `fava-transport-websocket` owns TCP socket options (`TCP_NODELAY`), URL scheme rewrite, JSON object check, and split-socket terminal shutdown. Zero leakage into `fava-publications`, `fava-subscriptions`, or `fava`. |
| III. One Way to Do a Thing | Reuses existing `Wake`, `Live<T>`, `Transport` trait, `RelayMessage::Ok.message: Option<String>`, and `RelayMessage::Notice`. No parallel retry channel, no alternate transport trait, no polling loops. |
| IV. Build the Smallest Sound Design | Surgical in-place edits (~150–200 net prod LOC across 4 source files), zero new dependencies, zero arbitrary limits or defensive guardrails, and aborting superseded NIP-11 tasks instead of introducing single-flight state machinery. |
| V. Prefer Clean Breaks to Technical Debt | Replaces `document_fetch_order: Mutex<u64>` cleanly with `document_fetch: Mutex<DocumentFetch>`, replaces `_ => {}` in `receive()` with an exhaustive `RelayMessage::Notice` arm, removes the outdated `README.md` hanging-connect caveat, and updates `reconnect_waits_grow_after_failures_and_reset_after_a_success` alongside A4 without shims. |

All five constitution principles pass.

## File-by-File Edit Plan

### 1. `crates/fava-relay/src/wire.rs`
- **Lines 206–222**: Change `OK` decoding from `message: Some(string(3)?)` to `message: values.get(3).map(|_| string(3)).transpose()?` so 3-field `["OK", id, true]` decodes with `message: None` while a present non-string 4th element still returns `Err(WireError)`.
- **Lines 248–256**: Replace `rejects_an_ok_without_the_required_message` with tests verifying 3-field `OK` decodes to `message: None` and 4-field non-string `OK` returns `Err`.

### 2. `crates/fava-relay/src/relay.rs` & `crates/fava-relay/src/lib.rs`
- **Public `Notices` type (`relay.rs`, re-exported in `lib.rs:12-15`)**:
  - Add `pub struct Notices { receiver: tokio::sync::mpsc::UnboundedReceiver<String> }` with `pub async fn next(&mut self) -> Option<String>`.
  - Add `notices: Mutex<Vec<tokio::sync::mpsc::UnboundedSender<String>>>` on `Inner`.
  - Add `pub fn notices(&self) -> Notices` on `Relay` (passive observation: holds no `Arc<Inner>`, creates no demand).
  - Replace `_ => {}` at `relay.rs:1462` with `RelayMessage::Notice { message } => broadcast_notice(inner, message)`.
- **30 s `Send` reply timeout (`relay.rs:54-67, 412-417, 597-602, 1019-1046, 1131-1146, 1207-1220`)**:
  - Add `const REPLY_TIMEOUT: Duration = Duration::from_secs(30);` and `sent_at: Option<tokio::time::Instant>` on `Pending`.
  - Stamp `pending.sent_at = Some(tokio::time::Instant::now())` right after `writer.write(ClientMessage::Event(..))` succeeds (`relay.rs:1218`); clear `pending.sent_at = None` in `disconnect_pending` (`relay.rs:1140-1142`).
  - Add helper `next_send_retry(inner: &Inner, connection: u64) -> Option<tokio::time::Instant>` returning the minimum `sent_at + REPLY_TIMEOUT` over `!pending.cancelled && pending.sent_on == connection`.
  - Add helper `expire_timed_out_sends(inner: &Inner, connection: u64, now: tokio::time::Instant)` resetting `sent_on = 0` and `sent_at = None` for expired active entries and incrementing `SendProgress.attempts` for their active `PendingAnswer`s.
  - Add `_ = until(retry_at) => { expire_timed_out_sends(&strong, connection, tokio::time::Instant::now()); if write_pending(&strong, &writer, connection).await.is_err() || !has_session_work(&strong, connection) { break; } }` to the active-session `tokio::select!` (`relay.rs:1025-1044`).
  - Update `SendProgress` rustdoc (`relay.rs:54-67`) to document both connection attempts and 30 s reply-timeout rewrites.
- **Cancel in-flight `connect()` on demand drop (`relay.rs:974-1003`)**:
  - Clone `transport` and `relay`, drop `strong`, pin `transport.connect(relay)`, and select against `wake.notify.notified()`.
  - If `inner.upgrade()` returns `None`, drop `connect` (or close newly opened session if raced) and return.
  - If `!has_demand(&strong)`, drop `connect` (or close newly opened session if raced), set `Connection::Disconnected`, drop `strong`, and continue outer loop.
- **Flapping backoff, idle skip, demand-drop wake, and jitter (`relay.rs:1004, 1052-1063, 1083-1109, 1477-1489`)**:
  - Record `let connected_at = tokio::time::Instant::now();` on session open instead of unconditionally setting `failures = 0`.
  - On session end: call `discard_cancelled(&strong)`. If `!has_demand(&strong)`, reset `failures = 0` if `connected_at.elapsed() >= HEALTHY_SESSION`, set `Connection::Disconnected`, drop `strong`, and `continue` immediately (no 100 ms sleep).
  - If `has_demand(&strong)`: if `connected_at.elapsed() >= HEALTHY_SESSION`, reset `failures = 0`, set `Connection::Connecting`, and wait `RECONNECT_AFTER_DROP`; else increment `failures`, set `Connection::Retrying`, and wait `jittered_failed_attempt_wait(failures)`.
  - Update `wait_to_reconnect` to return `ReconnectWait::{Retry, Idle, Exit}`, breaking immediately with `Idle` when `!has_demand` on wake.
  - Add deterministic `failed_attempt_wait_base(failures)` + `apply_jitter(base, sample)` using `std::collections::hash_map::RandomState` (zero new crates) and keep/expand unit tests at `relay.rs:1477-1489`.
- **NIP-11 fetch hygiene (`relay.rs:447, 454-458, 572, 853-902`)**:
  - Replace `document_fetch_order: Mutex<u64>` with `document_fetch: Mutex<DocumentFetch>` holding `{ order: u64, task: Option<tokio::task::AbortHandle> }`.
  - Abort any stored `AbortHandle` in `Drop for Inner` (`relay.rs:454-458`) and whenever `fetch_document` starts a newer fetch (`relay.rs:867-879`).
  - Pass `Weak<Inner>` (not `Arc<Inner>`) into the spawned NIP-11 task; upgrade only after `transport.document(relay).await`.
  - Reject non-object `JsonValue` (`!fields.is_object()`) in `fetch_document` (`relay.rs:889-895`) so any custom `Transport` is guarded too, while keeping A17's preserve-prior-valid-document rule on errors (`relay.rs:897`).
  - Guard `task_inner.document.set(Some(state))` at `relay.rs:900` with `if *task_inner.document.snapshot() != Some(state)`.

### 3. `crates/fava-transport-websocket/src/connection.rs`
- **Line 276**: Change `tokio_tungstenite::connect_async(relay.as_str())` to `tokio_tungstenite::connect_async_with_config(relay.as_str(), None, true)` (`TCP_NODELAY`).
- **Lines 266–272**: In `read_loop`:
  - When `terminal` is `true`: call `session.stop()` first, then `let _ = incoming.try_send(item);` and `return;`.
  - When `terminal` is `false`: `tokio::select! { _ = control.changed() => return, res = incoming.send(item) => if res.is_err() { session.stop(); return; } }`.
- **Server-initiated `Ping` check**: Verify via real-socket test whether `tokio-tungstenite 0.30.0`'s split `(sink, stream)` flushes auto-`Pong` while `write_loop` waits on `commands.recv()`. If `sink.flush()` is required to send the queued `Pong`, add a lightweight internal wake signal to `write_loop` (not a client keepalive timer).

### 4. `crates/fava-transport-websocket/src/lib.rs`
- **Lines 40–43**: Rewrite scheme using `strip_prefix`:
  ```rust
  let url = if let Some(rest) = relay.as_str().strip_prefix("wss://") {
      format!("https://{rest}")
  } else if let Some(rest) = relay.as_str().strip_prefix("ws://") {
      format!("http://{rest}")
  } else {
      return Err(TransportError::new("unsupported relay scheme"));
  };
  ```
- **Lines 64–66**: Reject non-object JSON roots (`if !value.is_object() { return Err(TransportError::new("NIP-11 document must be a JSON object")); }`).

### 5. Tests & Documentation
- **`crates/fava-relay/tests/relay.rs`**:
  - Update `reconnect_waits_grow_after_failures_and_reset_after_a_success` (`:1627-1667`) to paused-clock deterministic assertions covering flapping escalation, healthy-window reset, idle zero-sleep, and demand-drop backoff cancellation.
  - Verify `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch` (`:164-194`) passes unmodified.
  - Add focused tests for: (a) 30 s `Send` reply timeout rewrite + `SendProgress.attempts` increment + `SendReply` non-rewrite, (b) demand drop & `Relay` drop cancelling in-flight `connect()` without leaking `Arc<Inner>`, (c) `Relay::notices()` multi-subscriber delivery, connection preservation, passive non-demand, and clean termination on `Relay` drop, (d) NIP-11 `Weak<Inner>` drop + abort, non-object JSON rejection, and identical-document suppression of `Live::changed()`.
- **`crates/fava-transport-websocket/src/connection/tests.rs` & `src/lib.rs`**:
  - Add test reproducing the stalled-write + full-`incoming` (32 messages) + terminal-close deadlock fix.
  - Add compact (~80-line) raw TCP / RFC 6455 helper and 6 real-socket fault tests: (1) HTTP 200 captive portal on WS upgrade and NIP-11 (+ non-object JSON NIP-11 + embedded `ws://` query URL), (2) mid-frame WS truncation + EOF, (3) illegal opcode `[0x83, 0x00]`, (4) abrupt TCP EOF/RST without Close frame, (5) server-initiated `Ping -> Pong` with idle writer, and (6) fragmented text + binary frames.
- **Docs**:
  - `docs/specs/relays.md`: Reconcile A2 (passive `Notices`), A4 (healthy-session reset + jitter + idle skip), A16 (`SendProgress.attempts` includes 30 s timeout rewrites), A17 (object root + abort superseded fetch + no duplicate notify), A18 (`Relay::notices()` built), A21 (3-field `OK`), A23 (`TCP_NODELAY`, `strip_prefix`, non-blocking terminal read stop).
  - `crates/fava-relay/README.md`: Remove the hanging-connect leak caveat (`:22-24`), move `NOTICE` out of unbuilt Scope (`:158-162`), and document `Relay::notices()` in the API block.
