[← Top](../README.md) | [← Routing & Outbox](../domains/routing-and-outbox.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-outbox`

**Counterparts:** `fava-router-outbox`, `fava-routing`, `fava-router-fallback`, `fava`.  
**Verdict:** `fava-router-outbox` eliminates NMP's recipient-inbox DoS vector, cold-start indexer re-root storms, and post-resolution blind spots in 740 non-test LOC. Eight verified correctness fixes land in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md); empty-indexer `routing_finished` waits in [Decisions](../decisions.md); shared kind-10002 watch and passive connected-relay preference are deferred notes.

## Contents

- [1. Architecture Delta](#1-architecture-delta)
- [2. Verified Findings](#2-verified-findings)
- [3. Deferred Future Notes](#3-deferred-future-notes)
- [4. Rejected / Superseded in `fava2`](#4-rejected--superseded-in-fava2)
- [5. Where `fava2` Wins](#5-where-fava2-wins)
- [6. Verification Corrections Applied](#6-verification-corrections-applied)

---

## 1. Architecture Delta

| Concern | `nmp-outbox` + collaborators | `fava-router-outbox` (740 non-test LOC) |
|---|---|---|
| **Role & seam** | 106-LOC push-side `AuthorRouteProvider` adapter over `nmp-nip65`; selection lives in `nmp-router`, writes hard-coded in `nmp-engine` (`route_resolution.rs:151-288`) | Self-contained `fava_routing::Router` plugin using `fava.subscribe(...)` directly |
| **Algorithm** | Greedy `k = 2` on reads (`solver.rs`); **unbounded** fan-out on publication `p`-tag recipients (`#837`, unfixed in NMP) | Greedy `k = 2` (`pick_relays`) on reads **and** publication recipients; optional `author_max_write_relays` on author's own writes |
| **Write lanes** | No indexer write lane for `0`/`3`/`1xxxx` (`nmp/docs/known-gaps.md:37-45`); embeds `reply_parent_event_id` in `resolve_outbox` | Sends `0`/`3`/`10000..=19999` publications to indexers; reply parent provenance isolated to `fava-router-hints` ([Plan 007](../../../../specs/007-restore-router-hints/plan.md)) |
| **Live 10002 watch** | Drops authors from `author_route_needs` upon resolution (stops watching live changes!) and triggers re-root storms on every shrinking batch | Keeps cache-only subscriptions so later `kind:10002` events update the 1,000-entry LRU continuously |
| **Runtime mutability** | Indexers frozen for engine lifetime | Live `add`/`remove`/`set`, `relays()`, and `set_author_max_write_relays` via `fava.router::<OutboxRouter>()` |
| **Settlement** | `EOSE` only settles `Absent` (`CLOSED`/timeout never do) | Currently settles `State::NoList` on both `EOSE` and `CLOSED` (fixed in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #8) |

---

## 2. Verified Findings

| # | Finding | Live `fava2` Location | Disposition |
|---|---|---|---|
| **1** | **Strong `Arc` cycle (`OutboxRouter::Shared.fava`):** `Fava -> Arc<fava::Inner> -> FavaRouting -> Routers -> Arc<OutboxRouter> -> Arc<outbox::Shared> -> Fava`. Dropping `Fava` never exits `FavaEvents`/`EventStore` OS threads or `Relay::run` tasks (`1185/transcript^4`). | `crates/fava/src/lib.rs:50-54, 152-157, 220-226`; `crates/routers/outbox/src/lib.rs:25-27, 55-66, 247-254` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #1 — move sibling fields into `Arc<Inner>`, hold `WeakFava` in `Shared`. |
| **2** | **Kind-3 / `10000..=19999` / `>10` `p`-tag inbox fan-out:** Publishing a 500-follow `kind:3` spawns 500 subscriptions/tasks, queries indexers for 500 keys, routes to 500 inboxes, and triggers `FallbackRouter` for every uncovered `p` tag (`11277/transcript^2`, `11725/transcript^27, ^28`). | `crates/fava-routing/src/lib.rs:62-75`; `outbox/src/lib.rs:550-558, 603-606`; `fallback/src/lib.rs:133-140` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #2 — gate in `fava-routing::recipients` so **both** `OutboxRouter` and `FallbackRouter` honor it. |
| **3** | **Nested NIP-22 uppercase `"P"` ignored:** Nested comments put the root author only in `"P"`, never reaching their inbox. | `crates/fava-routing/src/lib.rs:62-75` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #3 — include `"P"` strictly when `event.kind == KIND_COMMENT` (`1111`). |
| **4** | **Cold-start indexer `REQ` fires before local cache backfill:** `:184-186` calls `lookup.search` before `:187-211` drains synchronous cache backfill, violating [routing.md](../../../specs/routing.md) A15 (`794/transcript^10829`), while holding `entries` lock across `.start()`. | `crates/routers/outbox/src/lib.rs:179-217` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #4 — backfill cache first, lock-free `.start()`, **coordinated with #5**. |
| **5** | **LRU eviction strands active routes (`finished == false` forever):** Cached keys whose prior `Lookup` dropped have `lookup.strong_count() == 0`. Naming `{cached_key} ∪ {>= capacity unknown keys}` OR a concurrent route naming `>= capacity` keys evicts `cached_key` under the live route; `entries.peek` returns `None` forever. | `crates/routers/outbox/src/lib.rs:166-174, 220, 259-272, 399-415, 501-505` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #5 — per-entry `active_routes` counter + `RoutePins` drop guard. |
| **6** | **Live `kind:10002` replacement ignored on open routes:** `pick_relays` counts retired relays in `picked` against `RELAYS_PER_AUTHOR = 2`, skipping the author when `[r1, r2]` is replaced by `[r3, r4]` or `[r1, r3]`. | `crates/routers/outbox/src/lib.rs:648-680` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #6 — count only `authors.contains(author) && relays.contains(relay)` (keeps grow-only routes). |
| **7** | **`RelayList::parse` missing dedup:** Duplicate `r` tags consume `author_max_write_relays` slots. | `crates/routers/outbox/src/lib.rs:589-594, 691-707` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #7 — first-seen dedup. |
| **8** | **Indexer `CLOSED` cached permanently as `State::NoList`:** Both `on_eose` and `on_closed` call `answered()` -> `no_list`, permanently poisoning the LRU and violating [routing.md](../../../specs/routing.md) A15/A27. | `crates/routers/outbox/src/lib.rs:314-330, 358-359, 381-396, 478-489` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #8 — finish active route (`finished: true`, preserving test `:942-964`), persist `NoList` on `EOSE` only. |
| **9** | **Empty indexers (`OutboxRouter::build([])`) strand `routing_finished == false`:** Prevents `PublicationRecord::is_terminal()` when no indexer is ever added (`routed.fava:3`). | `crates/routers/outbox/src/lib.rs:381-396, 501-505, 909-929` | [Decisions](../decisions.md) — intentional under [routing.md](../../../specs/routing.md) A27/A29/A31 so `outbox.add(indexer)` works after startup. |

---

## 3. Deferred Future Notes

- **Single shared `KIND_RELAY_LIST` cache watch ([routing.md](../../../specs/routing.md):520):** Replaces up to 1,000+ per-pubkey cache subscriptions/channels/tasks (`outbox/src/lib.rs:187-217`) with one.
  - **Safe pattern:** `Filter::new().kinds(KIND_RELAY_LIST).authors(tracked_live)` with `.use_relays(false)`.
  - **Traps avoided:** Unfiltered `kinds:[10002]` backfills every kind-10002 in SQLite; `.skip_cache()` loses `change.removed` for queried lists (`crates/fava-observations/src/lib.rs:348-368`).
- **Passive connected-relay preference ([routing.md](../../../specs/routing.md):708-712):** Optional, deferred. Note A24's *"no existing passive connected-relay view"* premise (`:904-908`) is now outdated: `Fava::pool().relays()` + `Relay::connection()` (`Connected`/`Retrying`) are already passive reads.

---

## 4. Rejected / Superseded in `fava2`

| `nmp-outbox` Mechanism | Why Rejected / Superseded |
|---|---|
| Single construction-time `AuthorRouteProvider` push adapter + `ProviderReroot` plumbing | Superseded by composable `Router` plugins calling `fava.subscribe(...)` ([routing.md](../../../specs/routing.md):413-597). |
| `AppRouter` suppressing `FallbackRouter` & fallback `< 2` top-up | Changed 2026-09-10 (`794/transcript^1431-1531`, [routing.md](../../../specs/routing.md):560, A11, A18). |
| Global relay cap (`apply_global_relay_cap`) & read/write engine split | Removed from `fava-routing` ([routing.md](../../../specs/routing.md):477-500, A7). |
| Shrinking/withdrawing routes or swapping failed relays mid-route | Settled on grow-only routes ([routing.md](../../../specs/routing.md):384, 516). |
| Replaceable winner ranking inside outbox & reply-parent provenance inside outbox | Single owners: `fava-events` ([routing.md](../../../specs/routing.md):665-671) and `fava-router-hints` (A26). |
| Local/private relay filtering (`nmp-network-policy`) | Deleted in NMP (`191d4a3e`) and declined in `fava2` ([routing.md](../../../specs/routing.md):642, A25). |

---

## 5. Where `fava2` Wins

- **Bounded 2-relay-per-recipient publish fan-out** (eliminates NMP's unfixed `#837` DoS vector).
- **Indexer publish lane (`0`, `3`, `10000..=19999`)** and **authorless `#p` read routing** (both missing in NMP).
- **No cold-start re-root storms** and **continuous `kind:10002` observation** after resolution.
- **Runtime-mutable indexers and `author_max_write_relays`** + 1,000-entry LRU with zero router-only engine plumbing.

---

## 6. Verification Corrections Applied

See [verification.md](../verification.md):
- **Cycle safety (`nmp-canary.md:91` debunked):** `Weak<Shared>` in `run_held` only breaks `run_held -> Shared`; `FavaRouting -> OutboxRouter -> Shared.fava` is a real strong cycle ([Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #1).
- **Cache-before-indexer + LRU pinning trap (`nmp-outbox.md:122`):** Skipping `Lookup` on cache hits without active-route pinning leaves `lookup: Weak::new()` immediately evictable; eviction bug also triggers under concurrent routes. Coordinated in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #4–#5.
- **Shared kind-10002 watch trap (`nmp-outbox.md:142`):** Corrected to live-authors `Filter::new().kinds(KIND_RELAY_LIST).authors(tracked_live).use_relays(false)`.
- **Empty indexers (`nmp-canary.md:76-82`):** Reclassified from bug to intentional A27/A29/A31 behavior -> [Decisions](../decisions.md).
