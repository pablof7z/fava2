[← Top](../README.md) | [← Relays & Transport](../domains/relays-and-transport.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip11`

**Counterparts:** `fava-relay` (`Relay::nip11`), `fava-transport-websocket` (`WebSocketTransport::document`).  
**Verdict:** `fava2` is ~18× smaller (~80 LOC vs ~1,800+ LOC across 5 NMP crates) while preserving `reqwest`-free `fava-relay`. Five fetch hygiene fixes go to [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md); `Relay::refresh_nip11()` waits in [Decisions](../decisions.md).

## Contents

- [1. Architecture Delta](#1-architecture-delta)
- [2. Verified Findings](#2-verified-findings)
- [3. Deferred Future Note](#3-deferred-future-note)
- [4. Rejected / Superseded in `fava2`](#4-rejected--superseded-in-fava2)
- [5. Where `fava2` Wins](#5-where-fava2-wins)
- [6. Verification Corrections Applied](#6-verification-corrections-applied)

---

## 1. Architecture Delta

| Concern | `nmp-nip11` + glue (~1,800+ LOC across 5 crates) | `fava2` (~80 LOC) |
|---|---|---|
| **Ownership & deps** | Separate crate `nmp-nip11` (`reqwest` + `httpdate`) + `nmp-runtime` projection into `RelayInformationCapabilityEvidence` | State on `fava_relay::Relay` (`relay.rs:445-447, 853-902`); HTTP behind `Transport::document` (`fava-transport-websocket/src/lib.rs:34-68`). `fava-relay` never links `reqwest`. |
| **Public API** | Pull-only one-shot `Engine::relay_information(&str, CachePolicy)` | Lazy reactive `Relay::nip11(&self) -> Live<Option<Result<RelayDocument, String>>>` (starts fetch without opening WS) |
| **Model** | Strict `WireDocument` struct + `RelayInformationLimitations` + BLAKE3 revision | `RelayDocument { fields: serde_json::Value, self_key: Option<PublicKey> }` (raw JSON preserved) |
| **HTTP client & policy** | New `reqwest::Client` per fetch, `rustls`, `Policy::none()`, `no_proxy()`, rejects userinfo, 3 s deadline, 256 KiB body cap | Shared `reqwest::Client`, `native-tls`, default redirects & proxy, `DOCUMENT_DEADLINE = 20s`, no body cap, HTTP 404 -> `Ok(None)` |
| **Freshness & cache** | 256-entry LRU, single-flight, 8-fetch semaphore, `Cache-Control`/`Expires` (1 h default), `ETag`/`304`, cancel on waiter drop | `Value<DocumentState>` per `Relay`, refetched on `note_connection_opened`; keeps prior `Ok(doc)` on later `Err` |
| **Engine use** | Feeds `max_subscriptions` / `max_subid_length` into `nmp-router::CompileBudget`; vestigial 250 ms grace timer | None (`max_subscriptions` deferred `"Not now"`, [relays.md](../../../specs/relays.md) A32) |

---

## 2. Verified Findings

| ID | Finding | Live `fava2` Location | Disposition |
|---|---|---|---|
| **3.1** | **Transient initial fetch failure cached permanently on unconnected relays:** `document_requested` swaps once; `Some(Err(...))` never retries until a WS connects. Cannot auto-retry inside `relay.nip11()` because `examples/fava-repl/modules/fava_relay/relay_cards.rs:452` calls `relay.nip11().snapshot()` on every redraw. | `crates/fava-relay/src/relay.rs:854, 898-900` | [Decisions](../decisions.md) — confirm explicit `Relay::refresh_nip11(&self)` public API. |
| **3.2** | **Concurrent lazy + connect fetch & flapping refetch churn:** `note_connection_opened` spawns a second fetch while an earlier lazy fetch may still run; flapping reconnects refetch unconditionally. | `crates/fava-relay/src/relay.rs:853-887, 1015` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #8 & #3 — **abort** the superseded fetch task (do NOT single-flight; preserves `tests/relay.rs:164-194`); flapping churn fixed by backoff fix #3. |
| **3.3** | **Spurious `Live` wake on identical refetched document:** `fava_live::Value::set` (`fava-live/src/lib.rs:478-486`) always increments `revision`; `relay.rs:900` omits the `!=` guard used by `connection`/`connect_error`/`subscriptions` (`:926-928, 992-994, 1076-1080`). | `crates/fava-relay/src/relay.rs:43, 900` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #8 — 2-line `!=` guard (`RelayDocument` already derives `PartialEq`). |
| **3.4** | **Strong `Arc<Inner>` pins dropped `Relay` for up to 20 s:** Spawned fetch task captures `Arc<Inner>` across `DOCUMENT_DEADLINE = 20s`, defeating `Relay::run`'s `Weak<Inner>` exit design. | `crates/fava-relay/src/relay.rs:867, 878-880`; `fava-transport-websocket/src/lib.rs:12` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #8 — pass `Weak<Inner>` + abort handle in `Drop for Inner`. |
| **3.5** | **Non-object JSON accepted as valid `RelayDocument`:** `serde_json::from_slice::<Value>` accepts `null`, `true`, `123`, `[]`, `"ok"` as `Ok(RelayDocument)`. | `crates/fava-transport-websocket/src/lib.rs:64-66`; `relay.rs:889-895` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #8 — check `fields.is_object()` without over-validating inner fields. |
| **G9a** | **URL `.replacen` corrupts embedded `ws://` in path/query.** | `crates/fava-transport-websocket/src/lib.rs:40-43` | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) #8 — `strip_prefix("wss://")` / `strip_prefix("ws://")`. |

---

## 3. Deferred Future Note

- **A32 `max_subscriptions` ([relays.md](../../../specs/relays.md):1330-1338, `"Not now"` 2026-11-04):** When implemented, keep NMP's fail-open rule (*"absence is not a number"*, `nmp-router/src/budget.rs:19-26`): missing NIP-11 or missing `limitation.max_subscriptions` means unbudgeted, never a fabricated cap.

---

## 4. Rejected / Superseded in `fava2`

| `nmp-nip11` Mechanism | Why Rejected / Superseded |
|---|---|
| Standalone `nmp-nip11` crate & `RelayInformationCapabilityEvidence` mirror | `Transport::document` keeps `reqwest` out of `fava-relay`; user declined separate HTTP/NIP-11 crate (2026-11-30, `docs/specs/blossom.md:58`). |
| Centralized `Engine::relay_information` service cache | User placed NIP-11 on `Relay` ([relays.md](../../../specs/relays.md):635, 876). |
| 256 KiB body cap, 256-entry LRU cap, 8-fetch semaphore | Anti-arbitrary-limits ruling ([boundaries.md](../../../specs/boundaries.md):449, 457); `fava2` deleted its 1 MiB cap in `2743c591`. |
| `CredentialedRelayUrl`, `redirect::Policy::none()`, `no_proxy()`, `referer(false)` | Unasked guardrails (`AGENTS.md`; `17541/transcript^12203`; [relays.md](../../../specs/relays.md):905); breaks proxies and canonical 301/308 redirects. |
| `max_subid_length < 64` diagnostic & 250 ms `Nip11DecisionState` grace timer | `fava-<n>` IDs are 6–10 bytes ([relays.md](../../../specs/relays.md):273-275); no NIP-50 or auto-NIP-77 (`relays.md:178, 880`). |
| `RelayDocumentState` / `RelayInformationFreshness` enums, `block_on_caller`, `test-instrumentation` census | Plain `Option<Result<RelayDocument, String>>` ruled verbatim ([relays.md](../../../specs/relays.md):623-625). |

---

## 5. Where `fava2` Wins

- **Reactive `Live` cell (`relay.nip11()`):** UI widgets (`relay_cards.rs:451-482`) stay in sync automatically without polling or stream illusion.
- **Reuses one `reqwest::Client`:** `nmp-nip11` rebuilt a fresh `reqwest::Client` (TLS + pool) on every fetch (`service.rs:195-204`).
- **Tolerates quirky relay fields:** Raw `serde_json::Value` doesn't fail the whole document if one field has an unexpected type.
- **Clean 404 semantics:** HTTP 404 -> `Ok(None)` clears removed documents instead of preserving stale data forever as an HTTP error.
- **18× smaller** with zero cross-crate projection boilerplate and native system TLS/proxy/redirect support.

---

## 6. Verification Corrections Applied

See [verification.md](../verification.md):
- **3.2 Single-flight revised to task abort:** Single-flighting lazy + connect fetches directly conflicts with `crates/fava-relay/tests/relay.rs:164-194` (`nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch`). [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) aborts the superseded fetch task instead, preserving first-connection refresh semantics.
- **3.1 Gated as owner API decision:** `Relay::refresh_nip11(&self)` is new public API -> [Decisions](../decisions.md).
