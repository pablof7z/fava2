[← Top](../README.md) | [← Routing & Outbox](../domains/routing-and-outbox.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip65`

**Counterparts:** `fava-router-outbox` (internal `RelayList` parser), `fava-routing`, `fava-profile` (docs); no public `fava-relay-list` crate yet.  
**Verdict:** `fava2` eliminates `BootstrapRelayList` ceremony, invented caps, duplicate winner ranking, and re-root storms. Five verified fixes land in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md); creating a public `fava-relay-list` crate and revisiting `goes_to_indexers` on reads wait in [Decisions](../decisions.md).

## Contents

- [1. Architecture Delta](#1-architecture-delta)
- [2. Verified Findings](#2-verified-findings)
- [3. Rejected / Superseded in `fava2`](#3-rejected--superseded-in-fava2)
- [4. Where `fava2` Wins](#4-where-fava2-wins)
- [5. Verification Corrections Applied](#5-verification-corrections-applied)

---

## 1. Architecture Delta

| Concern | `nmp-nip65` (481 LOC) + `nmp-outbox` | `fava-router-outbox` (+ `fava2` protocol crates) |
|---|---|---|
| **Layering** | Pure NIP-65 vocabulary crate feeding `nmp-outbox` (`AuthorRouteProvider`) | `OutboxRouter` implements `fava_routing::Router` via `fava.subscribe(...)`; no separate NIP-65 crate |
| **Kind-10002 parsing** | `pub fn parse_relay_list` (`BTreeSet` dedup, exact `"r"`, skips unknown/empty `""` marker) | Private `RelayList::parse` (`outbox/src/lib.rs:686-735`; skips unknown/`""` marker; `Vec` without dedup — fixed in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #7) |
| **URL normalization** | `nostr::RelayUrl::parse` (no local/private filtering) | `fava_primitives::RelayUrl::parse` (normalizes `Eq`/`Ord`/`Hash`, preserves trailing-slash spelling; no local/private filtering, [routing.md](../../../specs/routing.md) A25) |
| **Replaceable winners** | Duplicated `candidate_wins` inside `Nip65Coordinator` | Single owner in `fava-events` + `fava-event-model::EventRank::newer_than` |
| **First-list bootstrap** | `BootstrapRelayList` (`MAX_BOOTSTRAP_RELAYS = 8`, `MAX_RELAY_LIST_ENTRIES = 32`, `Identity::Explicit`, 7 error variants) | Local `fava.publish(...)` enters `FavaEvents` immediately (`fava-publications/src/lib.rs:702`); `OutboxRouter` routes it to its own write relays + indexers immediately (plus `.on_relays`/`.only_on_relays`) |
| **App read/edit API** | Public `RelayUsage`, `RelayListEntry`, `parse_relay_list`, `BootstrapRelayList` (no edit-preserving-unknown-tags) | **Missing** (`RelayList` is private; `examples/fava-repl/showcase/routing/routing.fava:33` shells out to `nak`) |

---

## 2. Verified Findings

| ID | Finding | Live `fava2` Location | Disposition |
|---|---|---|---|
| **L1** | **No app-facing kind-10002 read/edit API:** `RelayList`/`Marker`/`nip65_relay` are private; `routing.fava:33` calls `nak`. Requested in `10272/transcript^3`, `protocols.md:160` (A21), `1911/transcript^2343`. | `crates/routers/outbox/src/lib.rs:686-735` | [Decisions](../decisions.md) — new protocol crate (`fava-relay-list`, no `"nip65"` in app-facing names per [routing.md](../../../specs/routing.md):117-121) requires owner boundary approval (`docs/notes/roadmap.md:403`, `AGENTS.md`). |
| **L2** | **`RelayList::parse` missing dedup:** Duplicate `r` tags (incl. `wss://a.example` + `wss://a.example/`) consume `author_max_write_relays` slots before `BTreeMap` collapses them. | `crates/routers/outbox/src/lib.rs:589-594, 691-707` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #7 — first-seen order-preserving dedup. |
| **L3** | **Cold-start indexer `REQ` fires before local cache backfill:** Violates [routing.md](../../../specs/routing.md) A15 (`794/transcript^10829`). | `crates/routers/outbox/src/lib.rs:179-217` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #4 — backfill cache first, coordinated with #5 LRU pinning. |
| **L4** | **Kind-3 / `10000..=19999` / `>10` `p`-tag inbox fan-out:** Violates `11277/transcript^2` & `11725/transcript^27, ^28`. | `crates/fava-routing/src/lib.rs:62-75`; `outbox/src/lib.rs:550-558`; `fallback/src/lib.rs:133-140` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #2 — gate in `fava-routing::recipients` (covers **both** `OutboxRouter` and `FallbackRouter`). |
| **L5** | **`fava-profile` doc mismatch vs `goes_to_indexers` read routing:** `fava-profile` docs falsely claim `fava.profile(key)` queries indexers, whereas `outbox/src/lib.rs:508-537` sends `0`/`3`/`1xxxx` to indexers on **publications only** — matching [routing.md](../../../specs/routing.md):1127-1128 and the **2026-11-06 user ruling** ([EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md):5264: *"no, it's ok to read the 1xxxx for now from the normal relays"*). | `crates/fava-profile/src/lib.rs:23-24`, `README.md:92`; `outbox/src/lib.rs:559-563, 682-684` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #11 (fix `fava-profile` docs) + [Decisions](../decisions.md) (only change read routing if owner reverses the 2026-11-06 ruling). |
| **CLOSED** | **Indexer `CLOSED` poisons LRU as `State::NoList`:** Raw audit praised `CLOSED` settlement while missing permanent negative-cache poisoning. | `crates/routers/outbox/src/lib.rs:358-359, 478-489` | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #8 — finish active route (`finished: true`), persist `NoList` on `EOSE` only ([routing.md](../../../specs/routing.md) A15/A27). |

---

## 3. Rejected / Superseded in `fava2`

| `nmp-nip65` Mechanism | Why Rejected / Superseded |
|---|---|
| `BootstrapRelayList` minting (`WriteRouting::Explicit`) | Local `fava.publish` enters `FavaEvents` immediately (`fava-publications/src/lib.rs:702`), plus first-class `.on_relays`/`.only_on_relays` ([routing.md](../../../specs/routing.md):692). |
| `MAX_BOOTSTRAP_RELAYS = 8`, `MAX_RELAY_LIST_ENTRIES = 32`, `BootstrapRelayListError`, duplicate refusal | Anti-arbitrary-limits & anti-error-enum rulings ([boundaries.md](../../../specs/boundaries.md):449, 457; `docs/specs/protocols.md:475-477, 1038`). |
| Explicit `author: PublicKey` / `Identity::Explicit` inside protocol crate | Single account scope via `fava.with_account(...)` ([boundaries.md](../../../specs/boundaries.md):219, 377). |
| Protocol-owned replaceable winner selection (`candidate_wins`) | Single owner in `fava-events` ([routing.md](../../../specs/routing.md):667). |
| Parallel `AuthorRouteProvider` / `CoordinatorQuery` / `ProviderReroot` seam | Routers use ordinary `fava.subscribe(...)` ([routing.md](../../../specs/routing.md):251, 590). |
| Local/private URL filtering & `"nip65"` in app-facing names | Declined ([routing.md](../../../specs/routing.md):117-121, 642, A25). |

---

## 4. Where `fava2` Wins

- **One query path for routers and apps** (`fava.subscribe(...)`), zero `AuthorRouteProvider`/`ProviderReroot` glue.
- **No monolithic re-root storms**; 1,000-entry LRU remembers resolved lists and `EOSE`-confirmed `NoList`.
- **Immediate offline-first local bootstrap** via `FavaEvents` + single owner for replaceable winners.
- **Runtime-configurable indexers & `author_max_write_relays`**, bounded 2-relay recipient publish fan-out, `#p` read routing, and owned `fava_primitives::RelayUrl` with zero `nostr` crate dependency.

---

## 5. Verification Corrections Applied

See [verification.md](../verification.md):
- **L1 crate-creation gate:** Raw audit proposed `fava-relay-list` without noting the owner approval gate (`docs/notes/roadmap.md:403`, `AGENTS.md`) -> moved to [Decisions](../decisions.md).
- **L4 scope widened to `fava-routing::recipients`:** Raw audit gated `OutboxRouter` only, leaving `FallbackRouter` (`crates/routers/fallback/src/lib.rs:133-140`) fanning out uncovered `p` tags -> fixed in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #2.
- **L5 2026-11-06 ruling restored:** Raw audit missed [routing.md](../../../specs/routing.md):1127-1128 and [EXPLICIT_REQUIREMENTS.md](../../../EXPLICIT_REQUIREMENTS.md):5264 (*"no, it's ok to read the 1xxxx for now from the normal relays"*) -> [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #11 fixes `fava-profile` docs; read-routing change stays in [Decisions](../decisions.md).
- **`CLOSED` contradiction resolved:** Corrected raw audit's praise of `CLOSED` settlement (`nmp-nip65.md:109`) against permanent `State::NoList` poisoning -> [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) #8.
