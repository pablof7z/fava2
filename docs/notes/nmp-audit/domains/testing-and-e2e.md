[← Top](../README.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Testing & E2E

Audit of NMP's loopback harness (`nmp-relay-lab`) and multi-surface consumer driver (`nmp-canary`) against `fava-transport-mock`, `fava-transport-websocket`, `fava-test-support`, `fixtures/nostr-rs-relay/`, `examples/crates/e2e-support`, `examples/fava-repl`, `examples/fava-groups`, and `examples/fava-showcase`.

**Contents:** [1. Crates](#1-crates) · [2. Plan Rollup](#2-plan-rollup) · [3. Owner Decisions](#3-owner-decisions) · [4. Deferred NIP-42 Notes](#4-deferred-nip-42-notes) · [5. Rejected / Superseded](#5-rejected--superseded) · [6. Phase 3 Corrections](#6-phase-3-corrections)

---

## 1. Crates

| NMP Crate | LOC | `fava2` Counterparts | Verdict | Drill-Down |
|---|---:|---|---|---|
| `nmp-relay-lab` | 6,323 | `fava-transport-mock`, `fava-transport-websocket`, `fava-test-support`, `fixtures/nostr-rs-relay/`, `examples/crates/e2e-support` | Do not port crate; extract 6 socket fault tests, demand-drop `connect()` cancel, 3-field `OK`, and Python relay fixes | [nmp-relay-lab.md](../crates/nmp-relay-lab.md) |
| `nmp-canary` | ~4,300 | `examples/fava-repl`, `examples/fava-groups`, `examples/fava-showcase`, `examples/crates/e2e-support` | Do not port monolithic canary; harden `fava-publications-store-json`, wire 4 unused fault relays, add 3 real-process E2E proofs | [nmp-canary.md](../crates/nmp-canary.md) |

`fava2` beats both NMP harnesses structurally: `fava-relay` owns the `Transport` trait, so protocol suites run in milliseconds over `fava-transport-mock` (964 LOC) with zero port churn, while real-wire E2E runs offline against Bazel-pinned, patched `//:nostr-rs-relay` plus real SwiftUI iOS apps (`examples/fava-groups`, `examples/fava-showcase`) and 36+ `.fava` showcases.

---

## 2. Plan Rollup

| Plan | Target Crates / Paths | Work Originating in This Domain |
|---|---|---|
| [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) | `fava-relay`, `fava-transport-websocket` | Add ~80-line raw TCP/RFC 6455 helper + 6 socket fault tests in `crates/fava-transport-websocket/src/connection/tests.rs`; cancel in-flight `connect()` on demand drop (`crates/fava-relay/src/relay.rs:989`); accept 3-field `["OK", id, true]` (`crates/fava-relay/src/wire.rs:221`). |
| [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) | `fava-router-outbox`, `fava` | Break strong `Arc` cycle `Fava -> Inner -> FavaRouting -> OutboxRouter -> Shared.fava` (`crates/routers/outbox/src/lib.rs:58`) so dropping `Fava` actually exits worker threads and closes sockets. |
| [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) | `fava-publications-store-json` | Make `JsonPublicationStore::save` atomic via `<id>.json.<pid>.<seq>.tmp` + `fs::rename` (`crates/publications-store/json/src/lib.rs:51-65`). |
| [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md) | `fava-event-builder` | Export public NIP-10/NIP-22 thread root/parent reader alongside private `ThreadRoot` (`crates/fava-event-builder/src/lib.rs:759`). |
| [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) | `examples/crates/e2e-support`, `examples/fava-repl`, `crates/fava/tests/` | (1) Fix `run-publication-relay.py:94` `>=126`-byte WS framing bug + `opcode == 9` Ping drops (`run-publication-relay.py:84`, `run-scripted-relay.py:93`). (2) Wire 4 already-spawned fault relays (`{failure_indexer}`, `{silence}` + `{silence_receipt_socket}`, `{failure}`, `{later}`) into `routing.fava` and `publication-progress.fava`. (3) Add cross-process `SIGKILL` + `fava-publications-store-json` E2E, `Fava` Drop OS-thread + `/dev/fd` delta-0 check, and external `nak` remote NIP-09 deletion step. |

---

## 3. Owner Decisions

Tracked in [decisions.md](../decisions.md) — not bundled into Plans `005`–`013`:

| Decision | Code / Spec Location | Summary |
|---|---|---|
| **`OK false` prefix policy** *(Tension 1)* | `crates/fava-relay/src/relay.rs:1434-1461`, `crates/fava-publications/src/lib.rs:1080-1097`, [publications.md](../../../specs/publications.md) A9/A12, [relays.md](../../../specs/relays.md) A16/A21 | Current specs report every `OK false` factually as `Refused { message }` (parsing only `auth-required:`). Decide whether `duplicate:` becomes `Accepted` and whether `rate-limited:`/`error:` stay factual `Refused` or retry with bounded backoff. |
| **Connect/write timeout duration & WS Ping/Pong keepalive** *(Tension 2)* | `crates/fava-transport-websocket/src/connection.rs:180-276`, [relays.md](../../../specs/relays.md) A23, [product.md](../../../specs/product.md) A6 | `connect_async` and writes have no timeout; half-open / iOS-suspended sockets stay `Connected` forever. Confirm connect/write deadline (e.g., 10–20 s) and whether to add client Ping/Pong + iOS `SystemTime` suspend-gap probe (`AGENTS.md` requires asking before adding liveness machinery). |
| **`fava-router-outbox` empty-indexer `routing_finished`** | `crates/routers/outbox/src/lib.rs:381-396, 499-505, 909-929`, `examples/fava-repl/commands/routed.fava:3`, [routing.md](../../../specs/routing.md) A27/A29/A31 | Intentionally stays `finished == false` when indexers are empty so `outbox.add(indexer)` works post-startup, which keeps `PublicationRecord::is_terminal()` `false`. Decide whether to keep A29 or conclude `finished: true` when no indexers exist. |

---

## 4. Deferred NIP-42 Notes

NIP-42 AUTH is not yet implemented in `fava-relay` ([relays.md](../../../specs/relays.md#L1286), [authentication.md](../../../specs/authentication.md#L590)). Stock `nostr-rs-relay 0.8.12` carries no `auth-required:` enforcement (`1220/transcript^6130`). When NIP-42 lands:
- Add an `auth-gate` mode to `examples/crates/e2e-support/live/run-scripted-relay.py` covering `on-connect`, `on-request` (`strfry` `["AUTH", challenge]` + `["CLOSED", sub, "auth-required: ..."]`), `never-challenge`, and `reject-auth`.
- Run `nmp-canary`'s 6-case matrix including a slow async `AuthenticationPolicy::decide` (500–900 ms, exercising [authentication.md](../../../specs/authentication.md#L641-L644) A9) and `nmp-relay-lab`'s strict kind-22242 `challenge`/`relay` validation + per-pubkey scoping + ungated-kind positive control.

---

## 5. Rejected / Superseded

| NMP Pattern | Why Rejected / Superseded | Evidence |
|---|---|---|
| Standalone `lab` binary outside `cargo test`/Bazel | Artifact of NMP deleting all `#[test]` files on 2026-08-19; `fava2` has one Bazel test suite | NMP `00bf167c`; [verification.md](../../../specs/verification.md#L767-L775) A1/A29 |
| Committed `mutate` falsifier runner | User explicitly rejected falsifier tools | `1284/transcript^646`; [EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md#L4598-L4600) |
| 6,323-LOC loopback TCP relay as default harness | `fava-relay` owns `Transport`; `fava-transport-mock` runs deterministically in ms across 39 files | [EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md#L4625-L4633); [verification.md](../../../specs/verification.md#L665-L765) A30 |
| Opt-in `--features external-relay` + manual `cargo install nostr-rs-relay` | Superseded by Bazel-pinned, patched `//:nostr-rs-relay` runfile; opt-in live tests rejected | `fixtures/nostr-rs-relay/README.md`; [verification.md](../../../specs/verification.md#L825-L845) A3/A5 |
| Monolithic single canary app & offline-only driver | Explicitly deleted/replaced by vertical `examples/fava-repl/showcase/` scripts + iOS apps against real relays | `1937/transcript^3385`; `1284/transcript^369`; [e2e-apps.md](../../../specs/e2e-apps.md#L326-L370) |
| Auto-widening subscription filters for kind 5 | Explicitly app-owned (`kinds: 5` subscription separate from `kinds: 1` feed) | [events.md](../../../specs/events.md#L79) |
| `redb` publish queue, `ReceiptReplayCursor`, semantic materializers | Killed on 2026-08-19 (`10794/transcript^5-^14`); replaced by `fava-publications-store-json`, `Live<PublicationState>`, `fava-nip51` | [publications.md](../../../specs/publications.md#L177-L178); [roadmap.md](../../roadmap.md#L226-L228) |

---

## 6. Phase 3 Corrections

All 5 audit corrections affecting this domain are enforced in both crate drill-downs (full ledger in [verification.md](../verification.md)):

- **`OK false` prefix tension (`nmp-relay-lab`):** `docs/specs/publications.md:120-126` never mentioned `duplicate:` and grouped `rate-limit` with `relay offline`; moved to [decisions.md](../decisions.md) rather than claiming an explicit user ban.
- **`1220/transcript^8059-8120` timeout misreading (`nmp-relay-lab`):** Verbatim transcript rejected `fava-auth` opening its own connections with `SESSION_DEADLINE`, not transport timeouts or WS Ping (`docs/specs/product.md` A6 permits protocol timeouts). Split demand-drop cancel into [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) and timeout/Ping policy into [decisions.md](../decisions.md).
- **Test-clock citation (`nmp-relay-lab`):** `crates/fava-relay/tests/relay.rs:314` uses `start_paused = true`, whereas `crates/fava-relay/tests/relay.rs:1627` uses real wall-clock `std::time::Instant::now()`.
- **False cycle-safety claim (`nmp-canary`):** `crates/routers/outbox/src/lib.rs:274-292` only breaks `run_held -> Shared`; `Fava -> Inner -> FavaRouting -> OutboxRouter -> Shared.fava` is a real strong cycle (fixed in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md), verified end-to-end in [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)).
- **Empty-indexer `routing_finished` & remote kind-5 mock coverage (`nmp-canary`):** Empty-indexer stall is intentional spec behavior (A27/A29/A31, routed to [decisions.md](../decisions.md)), and remote kind-5 deletion is already mock-tested in both `crates/fava-napplets/src/live_tests.rs:310-346` and `crates/fava/tests/scoped_sdk.rs:1106-1146` (only real-relay E2E is missing -> [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)).
