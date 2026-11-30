[← Top](../README.md) | [← Relays & Transport](../domains/relays-and-transport.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-transport`

**Counterparts:** `fava-transport-websocket`, `fava-relay`, `fava-relay-pools`, `fava-events` (signature verification).  
**Verdict:** `fava2` is ~10× simpler and cross-platform. Six concrete bugs go to [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md); connect/write timeout duration, Ping/Pong + iOS suspend-gap keepalive, and `User-Agent` go to [Decisions](../decisions.md).

## Contents

- [1. Architecture Delta](#1-architecture-delta)
- [2. Verified Findings](#2-verified-findings)
- [3. Deferred NIP-42 On-Wire Notes](#3-deferred-nip-42-on-wire-notes)
- [4. Rejected / Superseded in `fava2`](#4-rejected--superseded-in-fava2)
- [5. Where `fava2` Wins](#5-where-fava2-wins)
- [6. Verification Corrections Applied](#6-verification-corrections-applied)

---

## 1. Architecture Delta

| Concern | `nmp-transport` (~5,400 LOC) | `fava2` (~813 LOC in transport+pool + `fava-relay`) |
|---|---|---|
| **Concurrency / I/O** | `mio` + 1 OS thread per relay (`SourceFd`, Unix-only) + translator, reaper, and verifier thread pools (`pool/worker.rs:641-714`, `verify.rs:351-394`) | Portable Tokio tasks: `fava-transport-websocket` (`connection.rs`) + per-relay `Relay::run` actor (`fava-relay/src/relay.rs`) |
| **TLS** | `rustls` + `ring` + `webpki-roots` | `native-tls` (`Cargo.toml:84-85`; Apple Security.framework on macOS/iOS) |
| **Protocol boundary** | NIP-01-ignorant `WireFrame::Text`; 3 outbound lanes (`Send`/`SendDurable`/`SendEphemeral`) + `ReconnectPreamble` + 250 ms gate | `fava-relay` owns NIP-01 state (`pending`, `requests`) + `Transport` trait speaking typed `ClientMessage`/`RelayMessage` (`transport.rs:57-123`) |
| **Identity / lifecycle** | Generational `(slot, generation)` handles, manual `ensure_open`/`close_unrequired_sessions`, `RelaySessionKey(url, pubkey)` | RAII `Req`/`SendHandle` demand + `Weak<Inner>` task exit; `FavaRelayPools` keys solely by `RelayUrl` |
| **Verification & cache** | Multi-threaded secp256k1 verify + BLAKE3 `CommittedObservationCache` inside transport | Signature verification isolated in `fava-events/src/verify.rs:15-31`; zero store coupling in transport |
| **Backoff / liveness** | `CONNECT_TIMEOUT = 10s`, `TCP_NODELAY`, healthy-session reset (300 s), jitter, Ping/Pong (30 s/30 s) + `SystemTime` suspend gap (45 s) | Backoff 200 ms -> `5 min` (`300 s`, `relay.rs:1089`), `RECONNECT_AFTER_DROP = 100ms`; missing connect/write timeouts, jitter, `TCP_NODELAY`, Ping/Pong |

---

## 2. Verified Findings

| ID | Finding | Live `fava2` Location | Disposition |
|---|---|---|---|
| **G1** | **No client Ping/Pong keepalive or `SystemTime` suspend-gap probe:** `rg "Ping\|Pong" crates/` = 0; `tokio-tungstenite` enables no TCP keepalive (`connect.rs:91`); half-open / iOS-suspended sockets hang in `Connected` forever (`Instant` pauses during Apple sleep). | `crates/fava-transport-websocket/src/connection.rs:180-273` | [Decisions](../decisions.md) — real liveness gap, not forbidden by `1220/transcript^8059`, but unspec'd safety/liveness machinery (`AGENTS.md`). |
| **G2a** | **In-flight `connect()` not cancelled on demand drop:** `Relay::run` holds `strong: Arc<Inner>` across `connect().await` without selecting on `wake`, leaking `Inner` after demand/handles drop. | `crates/fava-relay/src/relay.rs:974-990` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #2 — unambiguous bug fix. |
| **G2b** | **Unbounded `connect_async`:** No TCP/TLS/HTTP upgrade timeout (`tokio-tungstenite-0.30.0/src/connect.rs:31-38, 73-98`); stalled handshake hangs `Connecting` forever. | `crates/fava-transport-websocket/src/connection.rs:276` | [Decisions](../decisions.md) — confirm timeout duration (e.g. 10–20 s) in [relays.md](../../../specs/relays.md) A23. |
| **G3** | **Flapping 100 ms hot-reconnect loop + idle 100 ms sleep + zero jitter:** `failures = 0` runs immediately on `connect()` `Ok`; immediate close loops at 10 Hz forever; `!has_demand` still sleeps 100 ms without waking; `failed_attempt_wait` has no jitter (cap stays `5 min` at `:1089`). | `crates/fava-relay/src/relay.rs:1004, 1052-1063, 1083, 1087-1109` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #3 — healthy-session window (`10s`), idle skip, jitter; updates A4 + `tests/relay.rs:1627-1667`. |
| **G4** | **Read/write self-deadlock on stalled writes:** `Relay::run` awaits `write_pending(...).await` inline without polling `incoming.recv()`, while `read_loop` awaits `incoming.send(item).await` (32-slot channel) *before* calling `session.stop()` even on `terminal == true`. | `crates/fava-relay/src/relay.rs:1016-1034`; `connection.rs:205, 267-270, 281` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #4 (`session.stop()` + `try_send` before blocking) + [Decisions](../decisions.md) (write timeout duration). |
| **G5** | **`TCP_NODELAY` disabled:** `connect_async` delegates to `connect_async_with_config(..., None, false)`, leaving Nagle enabled on small `REQ`/`CLOSE`/`EVENT` frames. | `crates/fava-transport-websocket/src/connection.rs:276` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #5 — 1-line `disable_nagle = true`. |
| **G6** | **Missing 30 s `Send` reply timeout:** `Pending` has no send timestamp; silent connected relay hangs `SendHandle` forever at `attempts == 1`. | `crates/fava-relay/src/relay.rs:412-417, 1019-1046, 1207-1220` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #1 — spec'd in [relays.md](../../../specs/relays.md) A15/A16 (`c11cde96~1:sends.rs:58-137`). Updates A16 so `SendProgress.attempts` counts 30 s rewrites. |
| **G7a** | **3-field `["OK", id, true]` silently dropped:** `RelayMessage::Ok.message` is `Option<String>`, yet `wire::decode` requires field 3 (`Some(string(3)?)`), and `connection.rs:255` maps `Err(_) => None`. | `crates/fava-relay/src/wire.rs:61, 221, 249-256`; `connection.rs:253-256` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #6 (`48767/transcript^2287`). |
| **G7b** | **`Relay::notices()` discarded (`_ => {}`):** Decoded `RelayMessage::Notice` is dropped despite explicit user requirement. | `crates/fava-relay/src/relay.rs:1462`; `README.md:158-162` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #7 ([relays.md](../../../specs/relays.md):910, A18). |
| **G9a** | **NIP-11 URL `.replacen` corrupts embedded `ws://` in query/path:** e.g. `wss://r.example/?x=ws://foo`. | `crates/fava-transport-websocket/src/lib.rs:40-43` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #8 (`strip_prefix`). |
| **G9b** | **No app-configurable `User-Agent` header** on WS or NIP-11 requests. | `connection.rs:276`; `lib.rs:44-48` | [Decisions](../decisions.md) (`8309/transcript^1`; confirm API surface). |

---

## 3. Deferred NIP-42 On-Wire Notes

Carry forward when implementing [authentication.md](../../../specs/authentication.md) (`docs/specs/relays.md:1286`):
1. **`strfry` lazy challenge & non-terminal `CLOSED auth-required:`:** Do not withhold `REQ` waiting for a challenge; do not fail/abort in-flight AUTH when `CLOSED auth-required:` arrives before AUTH settles.
2. **Empty `["AUTH", ""]`:** Ignore empty challenge strings (`nmp-transport/src/pool/frame.rs:97-99`).
3. **AUTH `OK` vs publish `OK`:** Match in-flight AUTH event id before `pending` sends; handle early `OK` before write-completion and same-second challenge nonce bump.
4. **Typed HTTP 401/403 status:** Inspect `WsError::Http(resp) => resp.status().as_u16()`, never substring-match `"401"`/`"403"` in error text (`nmp` `#1788`).

---

## 4. Rejected / Superseded in `fava2`

| `nmp-transport` Mechanism | Why Rejected / Superseded |
|---|---|
| Generational handles & `"generation"` term | Banned verbatim ([relays.md](../../../specs/relays.md):165, 293; [authentication.md](../../../specs/authentication.md):220); `fava-relay` uses private `connection: u64`. |
| `DEFAULT_MAX_RELAYS = 10`, retirement reaper, 1,024 mailbox cap, 1–2 MiB frame caps | Anti-arbitrary-limits rulings ([product.md](../../../specs/product.md):465; [relays.md](../../../specs/relays.md):63, 123, 194, 379, 384). |
| Transport-layer signature verify & BLAKE3 `CommittedObservationCache` | Single owner in `fava-events` ([relays.md](../../../specs/relays.md):803, 807). |
| 3 outbound lanes (`Send`/`SendDurable`/`SendEphemeral`), `ReconnectPreamble`, 250 ms gate | NIP-01 lives inside `fava-relay`; reconnect just re-runs `write_pending()` ([relays.md](../../../specs/relays.md):242; [authentication.md](../../../specs/authentication.md):382). |
| Per-account `RelaySessionKey` sockets | Reversed 2026-11-02 ([authentication.md](../../../specs/authentication.md):559-590). |
| `mio` 1-OS-thread-per-relay (`SourceFd`), `thread_census`, `rustls-webpki-roots` | Tokio + `native-tls` (`Cargo.toml:80-85`). |
| Local/private/`.onion` SSRF filtering & `undecodable_frame_count` | Declined ([relays.md](../../../specs/relays.md):905, 910-920; `17541/transcript^12203`). Raw wire text already observable via `on_traffic`. |

---

## 5. Where `fava2` Wins

- **~10× smaller transport** with clear NIP-01 ownership inside `fava-relay` and zero preamble/reaper/thread-pool coordination.
- **Zero-cost runtime `on_traffic` wire tap:** Static `Plain` vs `Arc<Monitor>` loop specialization switched live via `watch::Receiver<Control>` (`connection.rs:24-62, 132-273`, [relays.md](../../../specs/relays.md) A63).
- **RAII demand lifecycle:** Dropping `Req`/`SendHandle`/`Relay` tears down connections/tasks cleanly with no manual `ensure_open`/`close_unrequired_sessions`.
- **Preserves `CloseFrame` reason** (`connection.rs:258-260` vs NMP's hardcoded `"peer closed websocket"`).
- **Object-safe `Transport` seam + `fava-transport-mock`:** Fast, deterministic in-process tests without TCP port races.
- **Native Apple TLS trust store** (`native-tls`) picking up system/user CAs without `rustls` iOS provider panics (`13985/transcript^1743`).

---

## 6. Verification Corrections Applied

See [verification.md](../verification.md):
- **G1 & G2 revised from automatic P0:** Split demand-drop connect cancellation into [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md); moved connect/write timeout durations and Ping/Pong + suspend-gap keepalive to [Decisions](../decisions.md) (`AGENTS.md` safety-machinery rule). Clarified `1220/transcript^8059-8124` targeted `fava-auth`'s own connections, not transport timeouts or Ping.
- **G6 `SendProgress.attempts` nuance:** Explicitly noted A16 semantic update (counting 30 s rewrites alongside connection attempts).
- **Backoff cap verified:** `5 min` (`300 s`, `relay.rs:1089`), correcting `nmp-engine.md`'s erroneous `60 s` claim.
- **`OK false` prefixes:** Moved to [Decisions](../decisions.md) (current factual `Refused` matches [relays.md](../../../specs/relays.md) A16/A21 and [publications.md](../../../specs/publications.md) A9/A12).
