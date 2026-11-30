[← Top](../README.md) | [← Routing & Outbox](../domains/routing-and-outbox.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-router`

**Counterparts:** `fava-routing`, `fava-router-outbox`, `fava-router-app`, `fava-router-fallback`, `fava-router-hints` (to restore), `fava-subscriptions`, `fava-relay`.  
**Verdict:** `fava2` unifies read + publication routing in ~half the LOC (~2,850 vs ~5,700) with zero 26-index coherence tax. Three routing fixes go to [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md), `fava-router-hints` goes to [Plan 007](../../../../specs/007-restore-router-hints/plan.md), pick-reason waits in [Decisions](../decisions.md), and pending-REQ superset absorption was **rejected by the owner on 2026-12-01** (exposing a live `cover.rs` follow-up).

## Contents

- [1. Architecture Delta](#1-architecture-delta)
- [2. Verified Findings](#2-verified-findings)
- [3. Rejected 2026-12-01 Proposal & Live `cover.rs` Follow-Up](#3-rejected-2026-12-01-proposal--live-coverrs-follow-up)
- [4. Deferred Future Notes](#4-deferred-future-notes)
- [5. Rejected / Superseded in `fava2`](#5-rejected--superseded-in-fava2)
- [6. Where `fava2` Wins](#6-where-fava2-wins)
- [7. Verification Corrections Applied](#7-verification-corrections-applied)

---

## 1. Architecture Delta

| Concern | `nmp-router` (~5,700 LOC, 22 files) | `fava2` (~2,850 non-test LOC across split crates) |
|---|---|---|
| **Scope & composition** | Pure read-only compiler (`demand + RoutingFacts + CompileBudget -> RelayPlan + WireDelta + RequestReplacement`); 6-variant closed `Lane` enum | Ordered `Router`/`RouterWork` plugin pipeline in `fava-routing` for **both** reads and publications; grow-only monotonic routes |
| **App / fallback / outbox** | Hardcoded lanes; `operator_app_relays` suppresses `operator_fallback_relays`; fallback tops up `< 2` relays and withdraws on later `10002` | Independent `AppRouter` (`covers: []`), `OutboxRouter`, `FallbackRouter` (ordinary last router); routes only grow |
| **Hints & provenance** | `add_projected_candidates` + `RoutingEvidenceKind::{Hint, SourceProvenance}` | Missing on `master` (`fava-router-hints` deleted in `c11cde96`, restoring in [Plan 007](../../../../specs/007-restore-router-hints/plan.md)) |
| **REQ coalescing** | One-axis `StructuralUnion`, `MAX_IDS = 256`, `MAX_TAG_VALUES = 500`, boolean all-or-nothing `physical_filter_covers`, live `RequestReplacement` | `fava-relay` (`cover.rs`, `requests.rs`): 5 ms debounce `absorb`, partial-overlap `subtract`, refcounted `holders`, post-EOSE single-holder `limit: 1` folding |
| **Caps & budgets** | Global relay cap (`apply_global_relay_cap`) + NIP-11 `CompileBudget` (`max_subscriptions`, `max_subid_length < 64`) | No global relay cap; NIP-11 `max_subscriptions` deferred (`"Not now"` 2026-11-04); compact `fava-<n>` wire IDs |
| **Relay backoff / cooldown** | Not in `nmp-router` (lives in `nmp-transport` / `nmp-engine`) | `fava-relay/src/relay.rs:970-1109` (`200 ms -> 5 min`) |

---

## 2. Verified Findings

| ID | Finding | Live `fava2` Location | Disposition |
|---|---|---|---|
| **2.1** | **Restore `fava-router-hints`:** Deleted in `c11cde96` (2026-10-13) after `fd9e4d1c` (2026-10-09), never restored; still specified in [routing.md](../../../specs/routing.md) A12/A26/A27 (`18915/transcript^857`, `17539/transcript^3190`). | Absent from `crates/routers/` | [Plan 007](../../../../specs/007-restore-router-hints/plan.md) — ~110 LOC taking `Arc<dyn EventCache>` (zero `Fava` cycle, zero `fava-routing` changes). NIP-19 read hints stay a separate follow-up (`routing.md:1160-1167`). |
| **2.4** | **`RelayList::parse` missing dedup:** Duplicate `r` tags consume `author_max_write_relays` `take(maximum)` slots before `BTreeMap` collapses them. | `crates/routers/outbox/src/lib.rs:589-594, 691-707` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #7 — order-preserving dedup. |
| **2.5** | **`#p`-only read handoff (`covers: []`):** `OutboxRouter` narrows `#p` reads per relay yet sets `covers: []`, so a fully covered 2-pubkey `#p:[alice, bob]` never matches `destination.filters.contains(filter)` and unconditionally triggers `FallbackRouter`; meanwhile `AppRouter` suppresses `FallbackRouter` even for uncovered `#p` keys. | `crates/routers/outbox/src/lib.rs:527-535`; `crates/routers/fallback/src/lib.rs:122-129`; `crates/routers/app/src/lib.rs:110-114` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #9 — set `covers: served` on `Basis::Tagged` and subtract covered `#p` keys in `FallbackRouter` ([routing.md](../../../specs/routing.md) A13). |
| **2.6** | **Limited filters (`limit.is_some()`) skip narrowing:** `fava-feed` attaches `.limit(limit)` (`fava-feed/src/lib.rs:384, 439`), so `if filter.limit.is_none()` sends all ~1,000 authors (~67 KB) to every relay — letting unrelated authors on a relay crowd out assigned authors' `limit` slots. | `crates/routers/outbox/src/lib.rs:632-646`; `crates/routers/fallback/src/lib.rs:116-120`; `fallback/src/tests.rs:140-154` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #10 — narrow `authors`/`#p` regardless of `limit` (agent choice in [routing.md](../../../specs/routing.md) A13/A18). |
| **2.7** | **Optional runtime-only routing pick reason:** `SelectedDestination` carries only `relay` and `filters` ([routing.md](../../../specs/routing.md):464, 1157-1159). | `crates/fava-routing/src/lib.rs:157-171` | [Decisions](../decisions.md) — open question #11 (`docs/notes/roadmap.md:401`). |

---

## 3. Rejected 2026-12-01 Proposal & Live `cover.rs` Follow-Up

Raw audit item **2.3** (and deleted former Plan `006-relay-pending-req-coalescing`) proposed absorbing an unwritten pending `{kinds:[1], authors:[a]}` into a later `{kinds:[1]}` during the 5 ms debounce window. **Rejected by the owner on 2026-12-01** ([relays.md](../../../specs/relays.md#narrower-filters-do-not-merge-into-broader-unconstrained-filters)):

> *"that's incorrect; those two REQs shouldn't merge into one. (otherwise the one that asked for kinds:1 of author a will potentially get less events than it expected"*

**Live code open follow-up:** `crates/fava-relay/src/cover.rs:117-137` (`covers`) iterates only `fields(open)`, so the reverse arrival order **currently merges them in production**:

```rust
// crates/fava-relay/src/cover.rs:397-403 (currently passing test)
let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE);                // {kinds:[1]}
let new  = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);  // {kinds:[1], authors:[alice]}
assert_eq!(covers(&open, &new), Cover::All);                          // starves alice under relay default limits
```

Tracked in [relays.md](../../../specs/relays.md) A8/A31 (`crates/fava-relay/src/requests.rs:196-205, 256-286`) for reconciliation.

---

## 4. Deferred Future Notes

- **2.2 Per-filter array limit splitting ([relays.md](../../../specs/relays.md):1037-1043, `48860/transcript^180`):** Deferred (*"we'll do that later"*). Split transparently inside `fava-relay` (`Req` already owns `BTreeSet<u64>` wire subs) against the relay's declared limit — never invented `256`/`500` caps.
- **2.8 NIP-11 `max_subscriptions` ([relays.md](../../../specs/relays.md) A32, `"Not now"` 2026-11-04):** Carry forward *"absence is not a number"* (`budget.rs:19-26`) and *"incumbency outranks newcomers"* (`router.rs:165-211`).

---

## 5. Rejected / Superseded in `fava2`

| `nmp-router` Mechanism | Why Rejected / Superseded |
|---|---|
| Live-REQ widening / regrouping / `RequestReplacement` / cross-`Req` post-EOSE merge | Explicitly rejected 2026-08-31 ([relays.md](../../../specs/relays.md):278-291), 2026-09-14 (`1187/transcript^743`), 2026-11-04 (`relays.md` A61). |
| Global relay cap (`apply_global_relay_cap`) & read/write engine split | Rejected ([routing.md](../../../specs/routing.md):477-500, A7). |
| Closed `Lane` enum, `appRelay`-suppresses-fallback, `< 2` fallback top-up, closing fallback REQs on later 10002 | Superseded 2026-09-09/10 ([routing.md](../../../specs/routing.md):384, 451, 462-463, 516, 560). |
| Proactive `max_subid_length < 64` rejection, router-minted sub IDs | `fava-relay` mints `fava-<n>` ([relays.md](../../../specs/relays.md):269-275). |
| `since`/`until` range containment (`physical.since <= cand.since`) | Exact equality ruled 2026-08-15 ([relays.md](../../../specs/relays.md) A8; `cover.rs:123-124`). |
| Local per-REQ event re-filtering (`deliver.rs`) | Banned 2026-09-14 (`164/transcript^3555`); all events flow through `fava-events`. |
| Neutral `RoutingFacts` seam, `RuleRegistry`, `preview_admission`, 26-index ownership machinery | Routers call `fava.subscribe(...)` ([routing.md](../../../specs/routing.md):511-590, A23). |

---

## 6. Where `fava2` Wins

- **Unified read + publication routing** with extensible ordered plugins and zero closed `Lane` enum.
- **Partial-overlap subtraction (`cover.rs:57-163`):** `{authors:[a,b]}` open + `{authors:[b,c]}` arriving sends only `{authors:[c]}` (vs NMP's boolean containment).
- **Post-EOSE single-holder `limit: 1` folding (`requests.rs:430-597`):** Growing filters fold cleanly into 1 REQ without re-downloading history or disturbing sibling `Req`s.
- **Zero 26-index coherence tax** (~half the code) and **address-granular staleness LRU** in `fava-subscriptions` instead of filter-hash watermarks.
- **Streaming incremental routes, `#p` read routing, uniform `matches_nothing()`, runtime router mutability, and honest live diagnostics.**

---

## 7. Verification Corrections Applied

See [verification.md](../verification.md):
- **2.3 Rejected by user (2026-12-01):** Removed pending-REQ superset absorption and flagged live reverse-order `cover.rs:117-137, 397-403`.
- **2.2 Nuance:** Splitting must follow the relay's declared limit (`"exceed its limit"`), not invented `256`/`500` constants, and remains deferred.
- **2.6 Precision fix:** Replaced raw audit's inaccurate *"superset of events"* phrasing: narrowing limited filters prevents unrelated authors on a relay from crowding out assigned authors' `limit` slots.
