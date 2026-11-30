[← Top](../README.md) | [Routing & Outbox →](routing-and-outbox.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Relays & Transport

**Scope:** `nmp-transport`, `nmp-nip11` (+ transport findings from `nmp-engine`, `nmp-router`, `nmp-relay-lab`) vs `fava-relay`, `fava-transport-websocket`, `fava-relay-pools`.  
**Summary:** `fava2` cuts transport complexity ~10× (~813 LOC in `fava-transport-websocket` + `fava-relay-pools` vs ~5,400 LOC in `nmp-transport`) and NIP-11 ~18× (~80 LOC vs ~1,800+ LOC). Nine surgical reliability fixes go to [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md); policy/liveness knobs wait in [Decisions](../decisions.md); reverse-order `cover.rs` absorption is flagged against the 2026-12-01 owner ruling.

## Contents

- [Crates in This Domain](#crates-in-this-domain)
- [Plan 005 — Relay & Transport Reliability](#plan-005--relay--transport-reliability)
- [Live Code Follow-Up: `cover.rs` vs 2026-12-01 Ruling](#live-code-follow-up-coverrs-vs-2026-12-01-ruling)
- [Owner Decisions](#owner-decisions)
- [Deferred Future Notes](#deferred-future-notes)
- [Rejected NMP Patterns](#rejected-nmp-patterns)

---

## Crates in This Domain

| NMP Crate | `fava2` Counterpart(s) | Drill-Down | Disposition |
|---|---|---|---|
| `nmp-transport` | `fava-transport-websocket`, `fava-relay`, `fava-relay-pools` | [crates/nmp-transport.md](../crates/nmp-transport.md) | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) + [Decisions](../decisions.md) |
| `nmp-nip11` | `fava-relay`, `fava-transport-websocket` | [crates/nmp-nip11.md](../crates/nmp-nip11.md) | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) + [Decisions](../decisions.md) |
| `nmp-router` *(REQ coalescing slice)* | `fava-relay` (`cover.rs`, `requests.rs`) | [crates/nmp-router.md](../crates/nmp-router.md) | 2026-12-01 ruling + deferred splitting/caps |

---

## Plan 005 — Relay & Transport Reliability

Full plan: [specs/005-relay-transport-reliability/plan.md](../../../../specs/005-relay-transport-reliability/plan.md)

| # | Fix | Crate(s) | Live Code Ref | Authority / Notes |
|---|---|---|---|---|
| 1 | Restore 30 s `Send` reply timeout | `fava-relay` | `crates/fava-relay/src/relay.rs:412-417, 1019-1046, 1207-1220` | [relays.md](../../../specs/relays.md) A15/A16; previously at `c11cde96~1:sends.rs:58-137`. Updates A16 so `SendProgress.attempts` counts 30 s rewrites (required for `fava-publications`'s 20-attempt give-up). |
| 2 | Cancel in-flight `connect()` on demand drop | `fava-relay` | `crates/fava-relay/src/relay.rs:974-990` | Drops `strong: Arc<Inner>` across dial; prevents leaking `Inner` after demand/handles drop. |
| 3 | Fix flapping 100 ms hot-reconnect loop, idle 100 ms sleep, and missing jitter | `fava-relay` | `crates/fava-relay/src/relay.rs:1004, 1052-1063, 1083, 1087-1109` | Reset `failures` only after healthy window (`HEALTHY_SESSION = 10s`); skip sleep when `!has_demand`; wake on demand drop; add jitter. Backoff cap stays `5 min` (`300 s`, `:1089`). Updates A4 + `tests/relay.rs:1627-1667`. |
| 4 | Break read/write self-deadlock on stalled writes | `fava-transport-websocket`, `fava-relay` | `crates/fava-transport-websocket/src/connection.rs:205, 267-270, 281`; `relay.rs:1016-1034` | Call `session.stop()` + `try_send` on terminal read before blocking on 32-slot `incoming.send(...)`. |
| 5 | Enable `TCP_NODELAY` | `fava-transport-websocket` | `crates/fava-transport-websocket/src/connection.rs:276` | `connect_async_with_config(relay.as_str(), None, true)` (1-line fix; `connect_async` passes `disable_nagle = false`). |
| 6 | Accept 3-field `["OK", id, true]` frames | `fava-relay` | `crates/fava-relay/src/wire.rs:61, 221, 249-256`; `connection.rs:253-256` | `RelayMessage::Ok.message` is already `Option<String>`; fixes silent drop of 3-field `OK` (`48767/transcript^2287`). |
| 7 | Implement `Relay::notices()` | `fava-relay` | `crates/fava-relay/src/wire.rs:223-225`, `relay.rs:1462` | Required by user (2026-10-07, [relays.md](../../../specs/relays.md) A18). Passive `Notices` stream holding no `Arc<Inner>`. |
| 8 | NIP-11 fetch hygiene (5 items) | `fava-relay`, `fava-transport-websocket` | `fava-transport-websocket/src/lib.rs:40-43, 64-66`; `relay.rs:43, 853-900` | (a) `strip_prefix` URL rewrite; (b) reject non-object JSON (`is_object()`); (c) `Weak<Inner>` in fetch task; (d) `!=` guard before `document.set(...)`; (e) abort superseded fetch task (preserves `nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch` at `tests/relay.rs:164-194`). |
| 9 | Add 6 real-socket fault tests | `fava-transport-websocket` | `crates/fava-transport-websocket/src/{lib.rs,connection/tests.rs}` | ~80-LOC raw TCP/RFC 6455 helper: HTTP 200 captive portal (WS + NIP-11), mid-frame truncation, illegal opcode `[0x83, 0x00]`, abrupt EOF/RST, server `Ping -> Pong` with idle writer, fragmented text/binary frames. |

---

## Live Code Follow-Up: `cover.rs` vs 2026-12-01 Ruling

On 2026-12-01, the user rejected absorbing `{kinds:[1], authors:[a]}` into `{kinds:[1]}` during debounce ([relays.md](../../../specs/relays.md#narrower-filters-do-not-merge-into-broader-unconstrained-filters), A7/A8/A31):

> *"that's incorrect; those two REQs shouldn't merge into one. (otherwise the one that asked for kinds:1 of author a will potentially get less events than it expected"*

**Why:** Even without an explicit `limit`, relays enforce default result limits (e.g. 100–500 newest events globally) on `{kinds:[1]}`, starving `{kinds:[1], authors:[a]}` of author `a`'s older events.

```text
Arrive order 1 (pending debounce):  {kinds:[1], authors:[a]} then {kinds:[1]}  -> NOT merged (A7, Plan rejected)
Arrive order 2 (LIVE CODE TODAY):   {kinds:[1]} (pending/open) then {kinds:[1], authors:[a]} -> MERGED by cover::covers!
```

- **Live location:** `crates/fava-relay/src/cover.rs:117-137` (`covers` iterates only `fields(open)`, ignoring extra constraints on `new`), unit-tested at `cover.rs:397-403` (`covers_a_narrower_filter_that_adds_a_constraint`), called via `crates/fava-relay/src/requests.rs:196-205, 256-286`.
- **Status:** Flagged as an open follow-up in [relays.md](../../../specs/relays.md) A8/A31 for reconciliation.

---

## Owner Decisions

Full options & context: [decisions.md](../decisions.md)

| Decision | Live State | Key Nuance |
|---|---|---|
| **`OK false` prefix policy** (`duplicate:`, `rate-limited:`, `error:`) | Every `OK false` reported factually as `Refused { message }`; only `auth-required:` parsed (`relay.rs:1434-1461`, [relays.md](../../../specs/relays.md) A16/A21, [publications.md](../../../specs/publications.md) A9/A12). | `publications.md:120-126` grouped `rate-limit` with `relay offline` as "seemingly temporary" and never ruled on non-NIP-01 `OK false "duplicate:"`. Decide factual `Refused` vs special-casing. |
| **Connect & write timeout durations** | Zero timeout on `connect_async` (`connection.rs:276`) and `sink.send` (`connection.rs:205`). | `1220/transcript^8059-8124` was ONLY against `fava-auth` opening its own connections, NOT transport timeouts (`product.md` A6 allows protocol timeouts; `DOCUMENT_DEADLINE = 20s` exists). Confirm duration (e.g. 10–20 s) in A23. |
| **WebSocket Ping/Pong keepalive + iOS `SystemTime` suspend-gap probe** | Absent (`rg "Ping\|Pong" crates/` = 0); half-open / iOS-suspended sockets hang in `Connected`. | Not forbidden by `1220/transcript^8059`, but new liveness/safety machinery requires owner sign-off (`AGENTS.md`) and intervals. |
| **App-configurable `User-Agent`** | No `User-Agent` sent on WS or NIP-11 (`connection.rs:276`, `lib.rs:44-48`). | Requested in `8309/transcript^1` (2026-06-25); confirm public API surface. |
| **`Relay::refresh_nip11(&self)`** | Transient initial NIP-11 `Err` cached on unconnected relays until WS connects (`relay.rs:854, 898-900`). | Cannot auto-retry inside `relay.nip11()` (called on UI redraw at `relay_cards.rs:452`). Confirm explicit refresh method. |

---

## Deferred Future Notes

- **NIP-42 AUTH on-wire ([relays.md](../../../specs/relays.md) A20–A21, [authentication.md](../../../specs/authentication.md)):** Preserve (1) `strfry` lazy-challenge + non-terminal `CLOSED auth-required:`, (2) ignore empty `["AUTH",""]`, (3) separate AUTH `OK` vs publish `OK` + early `OK` before write-completion, (4) typed HTTP 401/403 status (never string-match `"401"`/`"403"`), (5) same-second challenge nonce bump, (6) read-gating test blueprint.
- **Per-filter array limit splitting ([relays.md](../../../specs/relays.md):1037-1043, `48860/transcript^180`):** Deferred (*"we'll do that later"*). Split transparently inside `fava-relay` (`Req` already holds `BTreeSet<u64>` wire subs) against the relay's declared limit — never invented `256`/`500` caps.
- **NIP-11 `max_subscriptions` ([relays.md](../../../specs/relays.md) A32):** Deferred (*"Not now"*, 2026-11-04). Carry forward fail-open (*"absence is not a number"*) and *"incumbency outranks newcomers"*.

---

## Rejected NMP Patterns

| Rejected Mechanism | Source | Ruling / Evidence |
|---|---|---|
| Generational handles (`RelayHandle { slot, generation }`) & term `"generation"` | `nmp-transport` | Banned verbatim ([relays.md](../../../specs/relays.md):165, 293; [authentication.md](../../../specs/authentication.md):220). |
| Hard relay cap (`10`), 1,024 mailbox cap, 1–2 MiB frame caps, 256 KiB NIP-11 cap | `nmp-transport`, `nmp-nip11` | Anti-arbitrary-limits ruling ([product.md](../../../specs/product.md):465; [relays.md](../../../specs/relays.md):194, 379, 1304; commit `2743c591`). |
| Signature verification & BLAKE3 `CommittedObservationCache` inside transport | `nmp-transport` | `fava-events` owns verification ([relays.md](../../../specs/relays.md):803, 807). |
| 3 wire lanes (`Send`/`SendDurable`/`SendEphemeral`), `ReconnectPreamble`, 250 ms gate | `nmp-transport` | NIP-01 lives inside `fava-relay` ([relays.md](../../../specs/relays.md):242; [authentication.md](../../../specs/authentication.md):382). |
| Per-account `RelaySessionKey` sockets | `nmp-transport` | Reversed 2026-11-02 ([authentication.md](../../../specs/authentication.md):559-590); `FavaRelayPools` keys by `RelayUrl`. |
| One-OS-thread-per-relay `mio` (`SourceFd`) + `thread_census` | `nmp-transport` | Tokio + `native-tls` standardized (`Cargo.toml:80-85`). |
| Separate `nmp-nip11` crate, `Engine::relay_information`, `redirect::Policy::none()`, `no_proxy()`, 250 ms NIP-11 grace timer | `nmp-nip11` | `Relay::nip11()` on `Relay` ([relays.md](../../../specs/relays.md):635, 876); `Transport::document` keeps `reqwest` out of `fava-relay`; no unasked HTTP guardrails. |
| Pending-REQ superset absorption & live-REQ regrouping | `nmp-router` | Rejected 2026-08-31 (`relays.md:278-291`), 2026-09-14 (`1187/transcript^743`), 2026-12-01 (`relays.md:1139-1149`). |
