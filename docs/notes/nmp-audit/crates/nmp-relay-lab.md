[← Top](../README.md) | [← Testing & E2E](../domains/testing-and-e2e.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-relay-lab`

- **Source:** `/Users/pablofernandez/Work/nmp/crates/nmp-relay-lab` (6,323 LOC, 22 files)
- **`fava2` counterparts:** `fava-transport-mock` (964 LOC), `fava-transport-websocket`, `fava-test-support` (52 LOC), `fixtures/nostr-rs-relay/`, `examples/crates/e2e-support`
- **Verdict:** Do **not** port as a crate. Extract 6 socket fault tests, demand-drop `connect()` cancellation, 3-field `OK` decoding ([Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)), and Python E2E relay fixes ([Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)); route timeout/keepalive and `OK false` prefix policy to [decisions.md](../decisions.md).

**Contents:** [1. Origin & Why Not to Port](#1-origin--why-not-to-port) · [2. Capability Matrix](#2-capability-matrix) · [3. Actionable Learnings](#3-actionable-learnings) · [4. Rejected / Superseded](#4-rejected--superseded) · [5. Where `fava2` Is Better](#5-where-fava2-is-better) · [6. Phase 3 Corrections](#6-phase-3-corrections)

---

## 1. Origin & Why Not to Port

- **Why NMP built it (2026-08-19, `10794/transcript^43-47`, commits `6faa41e6`..`291f6c46`):** NMP deleted its entire test estate (`d80d16d9`..`6d54171d`) and lacked a `Transport` trait seam, forcing every engine test onto raw loopback TCP sockets (paying `PRODUCTION_RECONNECT_FLOOR = 8s` wall-clock sleeps per reconnect). Commit `00bf167c` hid 44 scenarios inside a standalone `lab` binary with `mutate` mode solely to avoid re-adding `#[test]` targets after the teardown.
- **Why `fava2` does not need it:** `fava-relay` owns `Transport` (`crates/fava-relay/src/transport.rs:116-123`). `fava-transport-mock` (requested 2026-11-06, [EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md#L4625-L4633)) exercises 15+ crates across 39 files deterministically with auto + stepped modes, while real-wire interop runs offline against Bazel-pinned, patched `//:nostr-rs-relay` under `examples/crates/e2e-support`.
- **Where `fava-transport-mock` is blind:** It implements `fava_relay::Transport` directly, bypassing `crates/fava-transport-websocket/src/connection.rs` (415 LOC), `tokio-tungstenite`, and `fava_relay::decode` (`crates/fava-relay/src/wire.rs:171-229`).

---

## 2. Capability Matrix

| Fault / Capability | `nmp-relay-lab` | `fava2` Today | Status / Destination |
|---|---|---|---|
| Silent truncation (`limit` ignored + EOSE) | `Reply::truncate_at(n)` | `MockRelay::cap(n)`, `run-scripted-relay.py --mode capped`, `fava-feed/src/tests.rs:808` | Covered |
| Accept REQ, never EOSE / EOSE then live / CLOSED mid-stream / stray events | `never_eose`, `eose_then`, `Step::Closed`, `Reply::serve` | `MockRelay::stepped`, `push`, `refuse`, `stray`; `run-scripted-relay.py --mode closed` | Covered |
| Forged body (same ID) & bad signature | `forge::different_body_same_id`, `bad_signature` | `fava-events/src/verify.rs:15-128`, `fava-events/src/lib.rs:787-875` | Covered |
| `OK: true` forget / unanswered write | `ok_but_forget`, `silence` | `MockRelay` never stores writes; `run-publication-relay.py --mode silence` + Unix receipt socket | Covered |
| `OK: false` prefixes (`duplicate:`, `rate-limited:`, `error:`) | `scenarios/write.rs:91-143` (prefix FSM) | `fava-relay/src/relay.rs:1449-1452`, `fava-publications/src/lib.rs:1092-1094` (all factual `Refused`, only `auth-required:` parsed per [relays.md](../../../specs/relays.md) A16/A21 & [publications.md](../../../specs/publications.md) A9/A12) | **Owner call** ([decisions.md](../decisions.md)) |
| Short 3-field `["OK", id, true]` | `wire.rs:269` (`unwrap_or_default()`) | `fava-relay/src/wire.rs:221, 249-256` rejects as `WireError`; `fava-transport-websocket/src/connection.rs:255` drops `Err(_)` silently | **[Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)** |
| HTTP 200 captive portal on WS upgrade / NIP-11 | `Upgrade::Http { status: 200 }` | Only HTTP 503 in E2E (`run-failure-endpoint.py`); zero tests in `fava-transport-websocket` | **[Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)** |
| Upgrade hang (`Upgrade::Hang`) | `relay.rs:329-334` | `fava-relay/src/relay.rs:989` holds `Arc<Inner>` across `connect().await` without demand-drop cancel; `connection.rs:276` has no connect timeout | Demand-drop cancel: **[Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)**; timeout duration: **[decisions.md](../decisions.md)** |
| Mid-frame WS truncation + EOF / illegal frame `[0x83, 0x00]` / abrupt TCP EOF-RST / fragmented text & binary | `Step::PartialEvent`, `Step::Bytes([0x83, 0x00])`, `Step::Disconnect` | Untested in `fava-transport-websocket` (`lib.rs:74-163`, `connection/tests.rs:1-333` only test clean `accept_async` + `Message::Close(None)`) | **[Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)** |
| Server `Ping` -> client `Pong` on split `(sink, stream)` | `relay.rs:431-435` | `tungstenite` auto-queues Pong (`protocol/mod.rs:668-675`), never tested on split `(sink, stream)`; `run-scripted-relay.py:93` & `run-publication-relay.py:84` drop Ping | Test: **[Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)**; Python fix: **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)** |
| Half-open / mid-frame stalled socket (`Step::Stall`) | `relay.rs:510-515` | `connection.rs:240-273` has no client Ping keepalive or read liveness check (`Connected` forever) | **Owner call** ([decisions.md](../decisions.md)) |
| NIP-11 on same address (200 JSON / 404) | `relay.rs:323-326, 458-472` | `fava-transport-websocket/src/lib.rs:121-162`, `fava-relay/tests/relay.rs:139-194` | Covered (+ 200 HTML in [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md)) |
| `max_subscriptions` cap / time-sharing | `cap_subscriptions`, `Nip11::limits` | Explicitly deferred (*"Not now"*, 2026-11-04, [relays.md](../../../specs/relays.md#L1330-L1338) A32) | Deferred |
| NIP-42 read gating (`AUTH` + `CLOSED auth-required:`) | `ReadGate` + strict kind-22242 check + `scope_to_involved_pubkey` | Unbuilt in `fava-relay` ([relays.md](../../../specs/relays.md#L1286)); `nostr-rs-relay 0.8.12` lacks enforcement | Deferred blueprint |
| Third-party `nostr-rs-relay` interop | `--features external-relay` + manual `cargo install` | Bazel-pinned, patched `//:nostr-rs-relay` runfile + `run-supervised.py` | `fava2` strictly better |
| Deterministic time / reconnect tests | `EngineConfig::clock` + 8 s `PRODUCTION_RECONNECT_FLOOR` | `tokio::time::pause()` for debounce (`crates/fava-relay/tests/relay.rs:314`); backoff test (`relay.rs:1627`) uses real wall-clock `Instant::now()` | `fava2` faster & cleaner |
| Two-sided wire witnessing | `WireLog` (panics on decode error) | `MockTransport::{sent,reqs,events}` + zero-cost `on_traffic` callback in both mock and production | `fava2` strictly better |

---

## 3. Actionable Learnings

### Rolled into [Plan 005 (`005-relay-transport-reliability`)](../../../../specs/005-relay-transport-reliability/plan.md)
1. **Six real-socket fault tests (`crates/fava-transport-websocket/src/connection/tests.rs`):** Add a ~80-line test-only raw TCP/RFC 6455 helper using `tokio_tungstenite::tungstenite::handshake::derive_accept_key` (zero new dependencies) covering:
   - Captive-portal HTTP 200 HTML on WS upgrade (`connection.rs:276`) and NIP-11 (`lib.rs:54-66`) -> prompt `Err(TransportError)`.
   - Mid-frame WS truncation + TCP EOF -> event 1 delivered, truncated frame yields `Err`, writer stops, `Relay` reconnects & replays `REQ`.
   - Complete illegal WS frame `[0x83, 0x00]` (FIN + reserved opcode `0x3`) -> terminal `Err`, `Relay` redials.
   - Abrupt TCP EOF/RST without WS Close frame -> `incoming` yields `Err`, writer stops.
   - Server-initiated `Ping` while client `write_loop` is idle -> masked `Pong` with matching payload flushed over split `(sink, stream)`, excluded from `on_traffic`.
   - Fragmented text frame (`FIN=0` + continuation) reassembles; `Message::Binary` ignored without closing session.
2. **Cancel in-flight `connect()` on demand drop (`crates/fava-relay/src/relay.rs:989`):** `Relay::run` holds `strong: Arc<Inner>` across `strong.transport.connect(...).await` without selecting on `wake`, leaking `Inner` and the task when demand drops (acknowledged in `crates/fava-relay/README.md:22-24`). Select on `wake` and abort when `!has_demand`.
3. **Accept 3-field `["OK", id, true]` (`crates/fava-relay/src/wire.rs:61, 221, 249-256`):** `RelayMessage::Ok.message` is already `Option<String>`, yet `decode` requires field 3 via `Some(string(3)?)`, causing `connection.rs:255` (`Err(_) => None`) to silently drop 3-field `OK`s forever (`48767/transcript^2287, ^2315`). Treat missing 4th field as `None`.

### Rolled into [Plan 013 (`013-blossom-cli-and-e2e-hardening`)](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)
4. **Fix `examples/crates/e2e-support/live/run-publication-relay.py:92-95` framing bug + Ping drops:**
   ```python
   # Current (line 94) — corrupts >=126-byte frames (refuse OK is already 104 bytes); ValueError >=256
   writer.write(bytes([0x81, len(payload)]) + payload)
   ```
   Copy the 3-branch RFC 6455 length encoder from `run-scripted-relay.py:101-109`, and answer `opcode == 9` Ping with Pong (matching `run-post-handshake-close.py:50-52`) in both `run-publication-relay.py:84` and `run-scripted-relay.py:93`.

### Owner Decisions ([decisions.md](../decisions.md)) & Deferred
5. **Connect/write timeout duration (`connection.rs:205, 276`) & WS Ping/Pong keepalive + iOS suspend-gap probe (`connection.rs:240-273`):** `docs/specs/product.md` A6 permits protocol timeouts (`DOCUMENT_DEADLINE = 20s` already exists at `fava-transport-websocket/src/lib.rs:12`). Confirm timeout duration (record in `relays.md` A23) and whether to add client Ping/Pong liveness machinery (`AGENTS.md`).
6. **`OK false` prefix policy (`duplicate:`, `rate-limited:`, `error:`):** Confirm keeping factual `Refused` (A12/A16) vs special-casing `duplicate:` or bounded retries.
7. **NIP-42 read-gating blueprint (deferred until AUTH work):** Gate reads with `["AUTH", challenge]` + `["CLOSED", sub, "auth-required: ..."]`, validate `kind:22242` sig/`challenge`/`relay`, test `scope_to_involved_pubkey` + ungated-kind control + unsolicited connect challenge restraint.

---

## 4. Rejected / Superseded

| `nmp-relay-lab` Feature | Why Rejected / Superseded in `fava2` | Evidence |
|---|---|---|
| Standalone `lab` binary (`src/bin/lab.rs`) | Existed only because NMP deleted all `#[test]`s; `fava2` runs one Bazel test workflow | NMP `00bf167c`; [verification.md](../../../specs/verification.md#L767-L775) A1/A29 |
| Built-in `mutate` falsifier runner | User explicitly rejected committed falsifiers | `1284/transcript^646`; [EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md#L4598-L4600) |
| 6,323-LOC loopback relay crate | `fava-transport-mock` (964 LOC) tests 15+ crates without sockets or sleeps | [EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md#L4625-L4633); [verification.md](../../../specs/verification.md#L718-L765) A30 |
| Opt-in `--features external-relay` + manual `cargo install` | Superseded by Bazel-pinned, patched `//:nostr-rs-relay`; opt-in live tests rejected | `fixtures/nostr-rs-relay/README.md`; [verification.md](../../../specs/verification.md#L825-L845) A3/A5 |
| NDJSON `RelayStore` (`src/store.rs`) & `PortVerdict` (`src/probe.rs`) | `MockRelay` retains events across `disconnect()`/`offline()`; real crash tests use SQLite `//:nostr-rs-relay` | `crates/fava-transport-mock/src/lib.rs:359-361, 437-446` |
| Public `EngineConfig::clock` + 8 s reconnect floor | `fava2` adds zero production clock surface; uses `tokio::time::pause()` where needed | `crates/fava-relay/tests/relay.rs:314`; [relays.md](../../../specs/relays.md#L1696) A62 |

---

## 5. Where `fava2` Is Better

- **`fava_relay::Transport` + `fava-transport-mock`:** Decouples protocol verification from TCP; eliminates `nmp-relay-lab`'s 250 ms `QUIET` / 3 s polling windows and 24 s reconnect test budgets.
- **Hermetic `//:nostr-rs-relay` + `e2e-support`:** Offline Bazel build with post-bind ephemeral-port FIFO (`FAVA_E2E_READY_FIFO`), SQLite checkpoint-lock EOSE fix, and strict process-group teardown (`run-supervised.py`).
- **Zero-overhead `on_traffic` witnessing:** Statically specialized `Plain` vs `Arc<Monitor>` loops (`crates/fava-transport-websocket/src/connection.rs:178-412`) shared identically by `fava-transport-mock` and live REPL showcases without buffering ([e2e-apps.md](../../../specs/e2e-apps.md#L1065)).
- **52-LOC `fava-test-support`:** Deterministic named `TestAccount`s over real `fava-signer-local` ([verification.md](../../../specs/verification.md#L851) A7).
- **Independent verification boundary:** `fava-events/src/verify.rs` verifies every relay arrival (`25.4 µs/event` with `secp256k1` `opt-level = 3`) and rejects forged bodies under cached IDs (`crates/fava-events/src/lib.rs:787-875`).

---

## 6. Phase 3 Corrections

| Draft Claim (`scratch/audits/nmp-relay-lab.md`) | Correction Enforced Here ([verification.md](../verification.md)) |
|---|---|
| `§3/§5` called `OK false` prefix taxonomy "deliberately rejected" by `publications.md:120-126` | Overstated: `publications.md:120-126` never mentioned `duplicate:` and grouped `rate-limit` with `relay offline`. Current specs (`relays.md` A16/A21, `publications.md` A9/A12) keep factual `Refused`; prefix policy moved to [decisions.md](../decisions.md). |
| `§4.2` cited `1220/transcript^8059-8120` as rejecting hardcoded transport/idle deadlines | Misread: `1220/transcript^8059-8124` rejected `fava-auth` opening its own relay connections with `SESSION_DEADLINE`, not transport timeouts or WS Ping (`product.md` A6 allows protocol timeouts). Split into [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) (demand-drop cancel) + [decisions.md](../decisions.md) (timeout duration & Ping keepalive). |
| `§3` (`:85`) & `§5` (`:144`) cited `fava-relay/tests/relay.rs:1627` as using `tokio::time::pause()` | `relay.rs:314` uses `start_paused = true`, but `relay.rs:1627` uses real wall-clock `std::time::Instant::now()`. |
| `§4.3` noted `run-publication-relay.py:94` `>=126`-byte framing bug (~100 bytes) | Verified exact payload size: `["OK", event_id, False, "refused by owned fixture"]` is 104 bytes (22 bytes below corruption; `>=256` raises `ValueError`). |
