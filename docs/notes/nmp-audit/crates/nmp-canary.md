[← Top](../README.md) | [← Testing & E2E](../domains/testing-and-e2e.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-canary`

- **Source:** `/Users/pablofernandez/Work/nmp/crates/nmp-canary` (~4,300 LOC, 15 files + binary)
- **`fava2` counterparts:** `examples/fava-repl` (36+ `.fava` showcases, 4 interactive PTY clients), `examples/fava-groups` (iOS + `fava-groups-native`), `examples/fava-showcase` (iOS + `fava-showcase-native`), `examples/crates/e2e-support`
- **Verdict:** Do **not** port the monolithic canary. Apply targeted fixes across [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md), [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md), [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md), and [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md); route empty-indexer `routing_finished` to [decisions.md](../decisions.md).

**Contents:** [1. Origin & Irony](#1-origin--irony) · [2. Scenario Coverage Matrix](#2-scenario-coverage-matrix) · [3. Actionable Learnings](#3-actionable-learnings) · [4. Rejected / Superseded](#4-rejected--superseded) · [5. Canary Findings Eliminated by `fava2`](#5-canary-findings-eliminated-by-fava2) · [6. Phase 3 Corrections](#6-phase-3-corrections)

---

## 1. Origin & Irony

- **Why built (2026-08-19, `10794/transcript^37-47`, commits `f59b8078`..`3b77e69b`):** `apps/canary` bloated to 13k LOC; Pablo asked for a sleek Rust consumer to give immediate API-surface feedback ([e2e-apps.md](../../../specs/e2e-apps.md#L39-L56)). Four commits built a 7-surface offline client, multi-process `restart`/`crash` (`SIGKILL`)/`contend`/`teardown` checks, a 4-config routing matrix, and `authgate.rs` (6-case NIP-42 read-gating matrix catching NMP's `strfry` `AUTH`+`CLOSED` epoch bug).
- **Why abandoned in `fava2`:** Pablo explicitly killed monolithic canary apps (`1937/transcript^3385`: *"delete the apps/canary and just use many e2e apps"*; `1284/transcript^369`: *"canary should be totally ignored"*, [e2e-apps.md](../../../specs/e2e-apps.md#L326-L370)) and unified vertical showcases into `examples/fava-repl/showcase/` on 2026-10-28 ([e2e-apps.md](../../../specs/e2e-apps.md#L998-L1016)).
- **Historical irony:** `nmp-canary` ran against unmerged NMP `master` on the same day Pablo killed semantic replaceable materializers (`10794/transcript^14`) and `redb` publish transactions (`10794/transcript^5-^7`), so findings praising `ReplaceableMaterializerSpec` already contradicted active direction.

---

## 2. Scenario Coverage Matrix

| Scenario Class | `nmp-canary` | `fava2` Today | Destination |
|---|---|---|---|
| **Cross-process clean restart durability** | Writer child writes 3 events to `redb` & exits -> cold reader reopens and verifies 3/3 | `crates/fava/tests/scoped_sdk.rs:581-739` restarts **in-process only** (3 Tokio runtimes over `fava-transport-mock`); `examples/fava-repl/BUILD.bazel:7-34` links only `fava-publications-store-memory` | **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)** |
| **Cross-process `SIGKILL` crash atomicity** | `child.kill()` (status 9, no `Drop`) after 4 accepted writes -> cold 3rd process verifies 4/4 | None; `crates/publications-store/json/src/lib.rs:51-65` overwrites `<id>.json` with non-atomic `fs::write` (truncated file aborts `Fava::new` at `crates/fava/src/lib.rs:184`) | Atomic save: **[Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md)**; `SIGKILL` E2E: **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)** |
| **Cross-process store contention** | `redb` lock returns `StoreAlreadyOpen` | None (`fava-event-store-sqlite` uses WAL concurrent readers by design) | Low priority |
| **Teardown: OS-thread exit & `/dev/fd` delta 0** | Measures `/dev/fd` delta `== 0` and `nmp_threads_live: 0 -> 13 -> 0` | **Real leak today:** `Fava -> Inner -> FavaRouting -> OutboxRouter -> Shared.fava` is a closed strong `Arc` cycle (`crates/routers/outbox/src/lib.rs:58`), so dropping `Fava` never exits `fava-events`/`fava-event-store` OS threads (`crates/fava-events/src/lib.rs:109`, `crates/fava-event-store/src/lib.rs:273`) or relay tasks; zero `/dev/fd` tests exist | Cycle fix: **[Plan 006](../../../../specs/006-outbox-router-correctness/plan.md)**; E2E check: **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)** |
| **4-config routing matrix & empty-indexer `routing_finished`** | 4-config matrix (`nothing`, `app`, `indexers`, `both`) | `routing.fava` & `publication-progress.fava` skip `{failure_indexer}` and empty-indexer tests; `OutboxRouter::build([])` (`routed.fava:3`) leaves `routing_finished == false` **by spec** ([routing.md](../../../specs/routing.md) A27/A29/A31, `outbox/src/lib.rs:909-929`) | Wire `{failure_indexer}`: **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)**; A29 policy: **[decisions.md](../decisions.md)** |
| **Relay & publication fault E2E** | Only `gated_relay.rs` + dead `wss://127.0.0.1:1` | `feed-relay-cases.fava`, `offline-first.fava`, `blossom-media.fava` cover live faults — **but** `run-supervised.py:397-462` spawns `{failure_indexer}`, `{silence}` (+ `{silence_receipt_socket}`), `{failure}`, and `{later}` with **zero** test references | **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)** |
| **Remote NIP-09 deletion E2E** | Local kind-5 only (no relay) | Mock-tested in **both** `crates/fava-napplets/src/live_tests.rs:310-346` and `crates/fava/tests/scoped_sdk.rs:1106-1146`; showcases (`subscriptions-subscribe.fava:51-58`, `napplets-resolve.fava:192-202`) publish kind-5 **locally** only — zero real-wire remote kind-5 E2E | **[Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)** |
| **NIP-10/NIP-22 thread-parent reading** | Finding #8 (`ThreadPosition::read` was `#[doc(hidden)]`) | `ThreadRoot::of` is private (`crates/fava-event-builder/src/lib.rs:759`); zero public thread-parent readers | **[Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md)** |
| **NIP-42 read-gating matrix (`strfry` + slow policy)** | 6-case matrix in `authgate.rs` + `gated_relay.rs` | NIP-42 unbuilt ([authentication.md](../../../specs/authentication.md#L590)); `run-scripted-relay.py:179` has no `auth-gate` mode | Deferred until NIP-42 |
| **NIP-29 rooms & multi-surface real-wire flows** | Offline local-store only (zero real relays) | Real `nostr-rs-relay`, Blossom, enforcing NIP-29 relay + `nak` round trips (`examples/fava-groups/ios/verify.py`), 36+ showcases, 4 PTY TUIs, 2 iOS apps | `fava2` strictly better |

---

## 3. Actionable Learnings

| # | Learning | Scope | Destination | Target `fava2` Paths |
|---|---|---|---|---|
| 1 | Atomic `JsonPublicationStore::save` (`<id>.json.<pid>.<seq>.tmp` + `fs::rename`) | **S** | [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) | `crates/publications-store/json/src/lib.rs:51-65` |
| 2 | Break `OutboxRouter::Shared.fava` strong `Arc` cycle | **S** | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) | `crates/routers/outbox/src/lib.rs:25-27, 55-66`, `crates/fava/src/lib.rs:152-157` |
| 3 | Expose public NIP-10/NIP-22 thread root/parent reader | **S** | [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md) | `crates/fava-event-builder/src/lib.rs:759` |
| 4 | Wire 4 already-spawned fault relays (`{failure_indexer}`, `{silence}`, `{failure}`, `{later}`) | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) | `examples/fava-repl/showcase/{routing,publication-progress}/`, `modules/{fava_router_outbox,fava_publications}/tests/scripts.rs` |
| 5 | Bind `fava-publications-store-json` in `examples/fava-repl` + add cross-process `SIGKILL` durability E2E | **M** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) | `examples/fava-repl/BUILD.bazel`, `crates/fava/tests/` or `examples/fava-repl/tests/` |
| 6 | Add `Fava` Drop teardown test asserting OS worker threads exit & `/dev/fd` delta == 0 | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) | `crates/fava/tests/` |
| 7 | Add external `nak` remote kind-5 deletion step to `subscriptions-subscribe.fava` | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) | `examples/fava-repl/showcase/subscriptions-subscribe/subscriptions-subscribe.fava:51-58` |
| 8 | Confirm empty-indexer `routing_finished` policy (keep A29 vs conclude `finished: true`) | — | [decisions.md](../decisions.md) | `crates/routers/outbox/src/lib.rs:381-396, 499-505` |
| 9 | Keep 6-case `strfry` + slow async policy matrix as pre-implementation NIP-42 falsifier | **S** | Deferred | `examples/crates/e2e-support/live/run-scripted-relay.py` |

---

## 4. Rejected / Superseded

| `nmp-canary` Pattern | Why Rejected / Superseded in `fava2` | Evidence |
|---|---|---|
| Monolithic single canary app | Replaced by vertical `examples/fava-repl/showcase/` + real iOS apps | `1937/transcript^3385`; `1284/transcript^369`; [e2e-apps.md](../../../specs/e2e-apps.md#L326-L370) |
| Offline-only / dead-relay driver | Real relays (`//:nostr-rs-relay`, Blossom, enforcing NIP-29, `nak`) | [e2e-apps.md](../../../specs/e2e-apps.md#L73-L113) |
| `ReplaceableMaterializerSpec` semantic deltas | Killed 2026-08-19 (`10794/transcript^14`); replaced by pure `fava-nip51::List` / `fava-follows::FollowList` | [roadmap.md](../../roadmap.md#L226-L228) |
| Auto-widening subscription filters for kind 5 | App-owned (`kinds: 5` subscription avoids polluting `kinds: 1` feeds) | [events.md](../../../specs/events.md#L79) |
| `redb` publish queue & `ReceiptReplayCursor` | Killed 2026-08-19 (`10794/transcript^5-^7`); replaced by `fava-publications-store-json` + `Live<PublicationState>` | [publications.md](../../../specs/publications.md#L177-L178) |
| Global `nmp_threads_live` counters & `Engine::shutdown()` | No god-object `Engine`; RAII `Drop` + `Weak` + `CancellationToken` | `crates/fava/src/lib.rs:1` |
| In-process Rust WS relay inside example crate (`gated_relay.rs`) | Centralized disposable fixtures under `examples/crates/e2e-support/live/` | `examples/crates/e2e-support/live/run-supervised.py` |
| Closed `SetAlgebra::Diff` & `IdentityField` AST | Composable `fava-live::Live<T>` + `LiveQuery<T>::flat_map` closures | `crates/fava-follows/src/lib.rs:29-32` |
| Kind-dumping `nmp-nip51` mute crate | `fava-nip51` is strictly a kind-agnostic list edit primitive | [wanted-capabilities.md](../../wanted-capabilities.md#L196-L207) |

---

## 5. Canary Findings Eliminated by `fava2`

| Canary Finding | NMP Pain | Eliminated by `fava2` |
|---|---|---|
| **#1** Parallel `RowTable` on every screen | Unordered `RowDelta`s require manual `BTreeMap` + re-sort | `fava-feed::Feed` maintains newest-first list + positional `FeedChange` (`crates/fava-feed/src/lib.rs:78-110`) |
| **#2** No `kind:0` owner (`serde_json` in apps) | Manual JSON parsing & latest-wins reduction | `fava-profile` owns `kind:0` (`fava.profile(key) -> Live<Option<Profile>>`, `crates/fava-profile/src/lib.rs:19-46`) |
| **#4** 40-line `FifoReceiver` lag/replay fold | `ReceiptStream` drops intermediate publish states | `fava.publication(id) -> Option<Live<PublicationState>>` (`crates/fava-publications/src/lib.rs:711-717`) |
| **#9** Pending rows can't be replied/reacted to | `Row::signed_event()` returns `None` for pending writes | `fava-primitives::Event` has `sig: Option<Signature>` natively (`crates/fava-primitives/src/lib.rs:35-54`) |
| **#10, #13, #19, #20** Stringly filters, untyped tags, two kind types | `.to_hex()`, `&[String]` scans, `u16` vs `Kind` | Typed `fava::Filter`, `SingleLetterTag::LOWERCASE_*`, single `u16` everywhere |
| **#12, #14, #15, #16** Blocking vs async APIs, static author sets, 1 thread/sheet, 40-line follow literal | `recv`/`next`/`latest` mismatch; cancel-reopen on growth | Uniform `Live<T>` (`.snapshot()` + `.changes()`), reactive `Filter::authors(fava.follows(...))` in 1 line |
| **#21, #23, #24, #27** 6/9 constructors, capability cold-start trap, JSON-matched diagnostics, no bech32 encode | Combinatorial startup & blind diagnostics | Single `Fava::new`, zero capability registration, per-sub/feed/relay status + `on_traffic`, `fava-nip19` |

---

## 6. Phase 3 Corrections

| Draft Claim (`scratch/audits/nmp-canary.md`) | Correction Enforced Here ([verification.md](../verification.md)) |
|---|---|
| `:91` claimed `crates/routers/outbox/src/lib.rs:274-292` prevents cycles keeping `Fava` alive | **False.** `Weak<Shared>` only breaks `run_held -> Shared`; `Fava -> Inner -> FavaRouting -> OutboxRouter -> Shared.fava` is a real strong cycle leaking threads & tasks ([Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) fixes it; [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) proves teardown). |
| `:76-82` framed empty-indexer `routing_finished == false` as an accidental bug | Behavior is real (`routed.fava:3`, `outbox/src/lib.rs:381-396, 499-505`), **but intentionally specified** in [routing.md](../../../specs/routing.md) A27/A29/A31 and tested at `outbox/src/lib.rs:909-929`. Moved to [decisions.md](../decisions.md). |
| `:48, 96` claimed remote kind-5 deletion is mock-tested *only* in `fava-napplets/src/live_tests.rs:310-346` | Also mock-tested in `crates/fava/tests/scoped_sdk.rs:1106-1146`. Real-wire E2E coverage is still zero -> [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md). |
