[← Top](../README.md) | [← Relays & Transport](relays-and-transport.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Routing & Outbox

**Scope:** `nmp-router`, `nmp-outbox`, `nmp-nip65` (+ routing findings from `nmp-runtime`, `nmp-canary`, `nmp-nip22`) vs `fava-routing`, `fava-router-outbox`, `fava-router-app`, `fava-router-fallback`, `fava-router-hints` (to restore), `fava-subscriptions`, `fava-profile`, `fava`.  
**Summary:** `fava2` replaces `nmp-router`'s 5,700-LOC 26-index read-only compiler + `nmp-outbox`/`nmp-nip65` push-side adapter with ~2,850 LOC of composable, reactive read+write router plugins eating `fava.subscribe(...)` dogfood. Eleven correctness fixes go to [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md); restoring `fava-router-hints` goes to [Plan 007](../../../../specs/007-restore-router-hints/plan.md); crate/policy calls wait in [Decisions](../decisions.md).

## Contents

- [Crates in This Domain](#crates-in-this-domain)
- [Plan 006 — Outbox Router Correctness & Routing Hygiene](#plan-006--outbox-router-correctness--routing-hygiene)
- [Plan 007 — Restore `fava-router-hints`](#plan-007--restore-fava-router-hints)
- [Owner Decisions](#owner-decisions)
- [Deferred Future Notes](#deferred-future-notes)
- [Rejected NMP Patterns](#rejected-nmp-patterns)

---

## Crates in This Domain

| NMP Crate | `fava2` Counterpart(s) | Drill-Down | Disposition |
|---|---|---|---|
| `nmp-router` | `fava-routing`, `fava-router-outbox`, `fava-router-app`, `fava-router-fallback`, `fava-router-hints`, `fava-relay` | [crates/nmp-router.md](../crates/nmp-router.md) | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) + [Plan 007](../../../../specs/007-restore-router-hints/plan.md) + [Decisions](../decisions.md) |
| `nmp-outbox` | `fava-router-outbox`, `fava-routing`, `fava-router-fallback` | [crates/nmp-outbox.md](../crates/nmp-outbox.md) | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) + [Plan 007](../../../../specs/007-restore-router-hints/plan.md) + deferred notes |
| `nmp-nip65` | `fava-router-outbox` (internal `RelayList`); no public `fava-relay-list` yet | [crates/nmp-nip65.md](../crates/nmp-nip65.md) | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) + [Decisions](../decisions.md) |

---

## Plan 006 — Outbox Router Correctness & Routing Hygiene

Full plan: [specs/006-outbox-router-correctness/plan.md](../../../../specs/006-outbox-router-correctness/plan.md)

| # | Fix | Crate(s) | Live Code Ref | Authority / Coordination |
|---|---|---|---|---|
| 1 | Break `OutboxRouter::Shared.fava` strong `Arc` cycle (`WeakFava` + move sibling fields into `Arc<Inner>`) | `fava-router-outbox`, `fava`, `fava-subscriptions` | `crates/fava/src/lib.rs:50-54, 152-157, 220-226`; `crates/routers/outbox/src/lib.rs:25-27, 55-66, 247-254` | Leaks `FavaEvents`/`EventStore` OS threads and `Relay::run` tasks on `Fava` drop (`1185/transcript^4`, `docs/specs/fava.md:870-871`). Also guards unrouted refilter task in `fava-subscriptions`. |
| 2 | Skip `p`-tag inbox fan-out for `kind:3`, `10000..=19999`, and `>10` distinct `p` tags | `fava-routing`, `fava-router-outbox`, `fava-router-fallback` | `crates/fava-routing/src/lib.rs:62-75`; `outbox/src/lib.rs:550-558`; `fallback/src/lib.rs:133-140` | User rulings `11277/transcript^2` & `11725/transcript^27, ^28`. Gate in `fava-routing::recipients` so **both** `OutboxRouter` and `FallbackRouter` stop fanning out. (`>10` skip-all recorded in `routing.md`; `^27` vs `^28` 10-cap noted.) |
| 3 | Include uppercase `"P"` in `recipients()` for `KIND_COMMENT` (`1111`) only | `fava-routing` | `crates/fava-routing/src/lib.rs:62-75`; `fava-event-builder/src/lib.rs:442-477` | Nested NIP-22 replies put root author only in `"P"`. Scoped strictly to `1111` (not universal; NIP-57 `9735` uses `"P"` for zap sender). |
| 4 | Backfill local cache before firing cold-start indexer queries | `fava-router-outbox` | `crates/routers/outbox/src/lib.rs:179-217` | [routing.md](../../../specs/routing.md) A15; `794/transcript^10829`. Starts cache subscriptions & network lookups outside `entries` lock. **Coordinated with #5** so cache hits stay pinned. |
| 5 | Pin active-route keys against LRU eviction (`active_routes` + `RoutePins`) | `fava-router-outbox` | `crates/routers/outbox/src/lib.rs:166-174, 220, 259-272, 501-505` | Evicting a cached key with `lookup.strong_count() == 0` (same route `>= capacity` OR concurrent route `>= capacity`) strands `finished == false` forever. |
| 6 | Fix live `kind:10002` replacement ignored on open routes in `pick_relays` | `fava-router-outbox` | `crates/routers/outbox/src/lib.rs:648-680` | Count only still-valid relays (`authors.contains(author) && relays.contains(relay)`) so full/partial replacement adds new relays while keeping routes grow-only ([routing.md](../../../specs/routing.md):516). |
| 7 | Deduplicate `RelayList::parse` in first-seen order before `author_max_write_relays` | `fava-router-outbox` | `crates/routers/outbox/src/lib.rs:589-594, 691-707` | Prevents duplicate `r` tags (incl. trailing-slash variants) from consuming `take(maximum)` slots. |
| 8 | Stop caching indexer `CLOSED` permanently as `State::NoList` | `fava-router-outbox` | `crates/routers/outbox/src/lib.rs:314-330, 358-359, 381-396, 478-489` | [routing.md](../../../specs/routing.md) A15/A27. Active route still finishes (`finished: true`, preserving test `:942-964`), but `State::NoList` persists only when every indexer answered `EOSE`. |
| 9 | Fix `#p`-only read handoff (`covers: []`) to `fava-router-fallback` | `fava-router-outbox`, `fava-router-fallback` | `crates/routers/outbox/src/lib.rs:527-535`; `crates/routers/fallback/src/lib.rs:122-129` | Report `covers: served` on `Basis::Tagged` and subtract covered `#p` keys in `FallbackRouter` (unreviewed agent choice in [routing.md](../../../specs/routing.md) A13). |
| 10 | Narrow `authors`/`#p` on limited filters (`limit.is_some()`) | `fava-router-outbox`, `fava-router-fallback` | `outbox/src/lib.rs:632-646`; `fallback/src/lib.rs:116-120`; `fava-feed/src/lib.rs:384, 439` | Stops sending ~67 KB 1,000-author filters to every relay and prevents unrelated authors from crowding out assigned authors' `limit` slots. Updates `fallback/src/tests.rs:140-154`. |
| 11 | Fix inaccurate `fava-profile` indexer-read docs | `fava-profile` | `crates/fava-profile/src/lib.rs:23-24`, `README.md:92` | Matches `outbox/src/lib.rs:508-537`, [routing.md](../../../specs/routing.md):1127-1128, and the 2026-11-06 user ruling ([EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md):5264). |

---

## Plan 007 — Restore `fava-router-hints`

Full plan: [specs/007-restore-router-hints/plan.md](../../../../specs/007-restore-router-hints/plan.md)

- **Gap:** `crates/fava-router-hints` (simplified in `fd9e4d1c`, 2026-10-09) was deleted in `c11cde96` (2026-10-13) and never restored alongside `app`, `fallback`, `outbox`.
- **Authority:** Still specified in [routing.md](../../../specs/routing.md) A12/A26/A27 (`:790, 845-855, 1118`), [product.md](../../../specs/product.md):1260, [boundaries.md](../../../specs/boundaries.md):1439, `18915/transcript^857`, and `17539/transcript^3190` (*"Not publishing a reply to the relay where the parent event was read is a bug"*).
- **Shape:** ~110 LOC at `crates/routers/hints` (`RelayHints::build(Arc<dyn EventCache>) -> PreparedRouter`). Zero `Fava` cycle, zero `fava-routing` changes.
  - **Publications:** explicit `e`/`a` tag hints (+ `E`/`A` on `KIND_COMMENT` `1111`) + one `EventCache::query` for referenced `e` (and `1111` `E`) confirmed provenance relays.
  - **Reads:** one `EventCache::query` for `ids`, `#e`, `#q`, `#E` confirmed provenance relays.
  - **Result:** empty `covers`, `finished: true`, `changes() -> None`. *(NIP-19 `nevent`/`naddr`/`nprofile` read hints stay a separate follow-up per [routing.md](../../../specs/routing.md):1160-1167.)*

---

## Owner Decisions

Full options & context: [decisions.md](../decisions.md)

| Decision | Live State | Authority / Trade-Off |
|---|---|---|
| **New `fava-relay-list` protocol crate (kind `10002`)** | `RelayList` is private in `fava-router-outbox`; `routing.fava:33` shells out to `nak`. | Requested (`10272/transcript^3`, `protocols.md:160`, A21). Gated on owner crate-creation boundary rule (`docs/notes/roadmap.md:403`, `AGENTS.md`). Avoid `"nip65"` in app-facing names ([routing.md](../../../specs/routing.md):117-121). |
| **Empty-indexer `routing_finished == false`** | `OutboxRouter::build([])` (`routed.fava:3`) leaves unknown authors `Pending` and `finished == false` forever (`outbox/src/lib.rs:381-396, 501-505`), preventing `PublicationRecord::is_terminal()`. | **Intentional** per [routing.md](../../../specs/routing.md) A27/A29/A31 and test `:909-929` so `outbox.add(indexer)` works after startup. Decide: keep A29 or conclude `finished: true` when indexers are empty. |
| **`goes_to_indexers` on reads (kinds `0`, `3`, `1xxxx`)** | Publication-only (`outbox/src/lib.rs:559-563, 682-684`). | Matches [routing.md](../../../specs/routing.md):1127-1128 and **2026-11-06 user ruling** ([EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md):5264: *"no, it's ok to read the 1xxxx for now from the normal relays"*). Revisit only if owner reverses that deferral. |
| **Optional runtime-only routing pick reason** | `SelectedDestination` (`fava-routing/src/lib.rs:157-171`) drops router/reason text. | Hedged ask ([routing.md](../../../specs/routing.md):464, 1157-1159); open question #11 in `docs/notes/roadmap.md:401`. |

---

## Deferred Future Notes

- **Single shared `KIND_RELAY_LIST` cache watch (`fava-router-outbox`):** Collapses up to 1,000+ per-pubkey cache subscriptions/channels/tasks (`outbox/src/lib.rs:187-217`, user note [routing.md](../../../specs/routing.md):520) into one. **Implementation constraint:** use `Filter::new().kinds(KIND_RELAY_LIST).authors(tracked_live)` with `.use_relays(false)` — NOT unfiltered `kinds:[10002]` (backfills every kind-10002 in SQLite) and NOT `.skip_cache()` (loses `change.removed` for queried lists at `crates/fava-observations/src/lib.rs:348-368`).
- **Passive connected-relay preference (`fava-router-outbox`):** Deferred optional preference ([routing.md](../../../specs/routing.md):708-712). Note A24's *"no existing passive connected-relay view"* premise (`:904-908`) is outdated: `Fava::pool().relays()` + `Relay::connection()` (`Disconnected`/`Connecting`/`Connected`/`Retrying`) are already passive reads.

---

## Rejected NMP Patterns

| Rejected Mechanism | Source | Ruling / Evidence |
|---|---|---|
| Centralized read-only `nmp-router` compiler, 26-index coherence state, closed `Lane` enum, `RoutingFacts` / `AuthorRouteProvider` seam | `nmp-router`, `nmp-outbox` | Replaced by ordered read+write `Router` plugins calling `fava.subscribe(...)` ([routing.md](../../../specs/routing.md):451-590, `164/transcript^3752`). |
| `AppRouter` suppressing `FallbackRouter` & fallback top-up `< 2` & closing fallback REQs on later 10002 | `nmp-router`, `nmp-outbox` | Reversed 2026-09-09/10 ([routing.md](../../../specs/routing.md):384, 451, 516, 560); routes only grow, `AppRouter` returns `covers: []`. |
| Whole-engine global relay cap (`apply_global_relay_cap`) & read/write engine split | `nmp-router` | Rejected ([routing.md](../../../specs/routing.md):477-500, A7). |
| Replaceable winner ranking (`candidate_wins`) inside outbox/NIP-65 crate | `nmp-nip65` | Single owner in `fava-events` ([routing.md](../../../specs/routing.md):665-671). |
| `BootstrapRelayList` minting, `MAX_BOOTSTRAP_RELAYS = 8`, `MAX_RELAY_LIST_ENTRIES = 32`, `BootstrapRelayListError`, explicit `author` param | `nmp-nip65` | Local `fava.publish` enters `FavaEvents` immediately (`fava-publications/src/lib.rs:702`); anti-bounds/author rulings ([boundaries.md](../../../specs/boundaries.md):219, 377, 449-457). |
| Local/private relay address filtering (`nmp-network-policy`) | `nmp-nip65`, `nmp-outbox` | Deleted in NMP (`191d4a3e`) and declined in `fava2` ([routing.md](../../../specs/routing.md):642, A25). |
| Router-minted sub IDs, `since`/`until` containment, local per-REQ event re-filtering (`deliver.rs`) | `nmp-router` | `fava-relay` mints `fava-<n>`; exact `since`/`until` ([relays.md](../../../specs/relays.md) A8); events flow through `fava-events` only (`164/transcript^3555`). |
