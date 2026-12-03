# Implementation Plan: Outbox Router Cache & Relay-List State Machine Correctness

- **Branch**: `006-outbox-router-correctness`
- **Date**: 2026-12-01 (narrowed 2026-12-03)
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land five focused, verified state-machine fixes in `fava-router-outbox` (Slice 3 of the original audit plan; Slice 1 landed in [`016-router-context-dag`](../016-router-context-dag/plan.md), Slice 2 extracted to [`018-recipient-inbox-routing`](../018-recipient-inbox-routing/plan.md), Slice 4 extracted to [`019-read-narrowing-and-fallback`](../019-read-narrowing-and-fallback/plan.md)): backfill local cache before indexer queries without holding the `entries` mutex, pin active routes against LRU eviction via `RoutePins`, fix live kind-10002 replacement in `pick_relays`, deduplicate `RelayList::parse`, and distinguish indexer `CLOSED` from `EOSE` so `CLOSED` finishes the active route without poisoning `State::NoList`.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava-router-outbox` |
| Dependencies added | None |
| Public API changes | None (internal cache, relay-list parsing, picker, and lookup state-machine fixes inside `fava-router-outbox`) |
| Dependency on other plans | Builds on [`016-router-context-dag`](../016-router-context-dag/plan.md)'s `RouterContext` (`ctx.subscribe(...)` in `fava-router-outbox`) |
| Validation | `cargo test -p fava-router-outbox` and `tools/bazelw test //crates/routers/outbox/...` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly enforces `docs/specs/routing.md` A14 (active-route eviction safety), A15 (cache-before-indexer backfill and `CLOSED` retryability), and A27 (finished on failed subscribe). Leaves empty-indexer `routing_finished` (A27/A29/A31) untouched for an owner decision. |
| II. One Owner per Concern | `fava-router-outbox` owns its LRU cache, eviction pinning, cache backfill, relay-list decoding, and indexer lookup settlement inside `crates/routers/outbox/src/lib.rs`. |
| III. One Way to Do a Thing | Reuses `RouterContext::subscribe` (`.use_relays(false)` and `.only_on_relays([indexer])`) with no new lookup trait or alternate store path. |
| IV. Build the Smallest Sound Design | Zero new crates, zero new dependencies, zero `fava-routing` trait changes, and no speculative refactors (shared kind-10002 watch and `fava-relay-list` remain out of scope). |
| V. Prefer Clean Breaks to Technical Debt | Removes retired-relay overcounting and removes permanent `NoList` caching on `CLOSED` directly with zero compatibility shims. |

All five constitution principles pass.

## Planned Code Changes

### 1. `crates/routers/outbox/src/lib.rs` — Outbox State-Machine Fixes

- **Active-route LRU pinning**:
  - Add `active_routes: usize` to `Entry` and `RoutePins` drop guard to `OutboxWork`.
  - Increment `active_routes` for every key in `wanted` on route open; decrement via `entries.peek_mut` in `RoutePins::drop`.
  - Guard `evict_unused` with `entry.active_routes == 0 && entry.lookup.strong_count() == 0`.
- **Cache-before-indexer backfill & lock hygiene**:
  - Start per-key `.use_relays(false)` subscriptions outside the `entries` lock via `self.shared.ctx.subscribe(...)`.
  - Re-acquire `entries` lock, reconcile any concurrent insertion for the same key, drain synchronous `changes.try_recv()` backfill, and collect `still_unknown` (keys still `State::Pending`).
  - Create `Lookup` only for `still_unknown`, snapshot `indexers` under the `entries` lock, run `evict_unused`, drop the `entries` lock, abort evicted tasks, and start `lookup.search(...)` outside the `entries` lock (deduplicating relay URLs inside `Lookup::search`).
- **Live kind-10002 replacement**:
  - In `pick_relays`, count `picked.iter().filter(|(relay, authors)| authors.contains(author) && relays.contains(relay)).count() >= RELAYS_PER_AUTHOR`.
- **`RelayList::parse` deduplication**:
  - Deduplicate `list.read` and `list.write` in first-seen order before pushing.
- **Indexer `CLOSED` vs `EOSE`**:
  - Replace `Searches.done: BTreeSet<RelayUrl>` with `answers: BTreeMap<RelayUrl, IndexerAnswer>` and `concluded: bool`.
  - Record `State::NoList` only when every current indexer answered `IndexerAnswer::Eose`.
  - On `CLOSED`, set `concluded = true` once every current indexer has answered, wake `self.shared.changed()`, and treat a `Pending` key as finished in `OutboxWork::routes` when the route's own `Lookup` covering that key has `concluded == true`.
  - When a new route opens for a `Pending` key whose attached `Lookup` is already `concluded`, start a fresh `Lookup` for retry.
  - Guard `Lookup::drop` so it pops a `Pending` entry only when `active_routes == 0` and no newer lookup owns it.
- **Tests (`crates/routers/outbox/src/lib.rs`)**:
  - Add regression tests for: cold-start cache hit with zero indexer `REQ`s, same-route and concurrent-route LRU pinning, live full and partial kind-10002 replacement on open routes, duplicate/normalized `r` tags with `author_max_write_relays`, indexer `CLOSED` finishing without caching `NoList` vs `EOSE` caching `NoList`, partial `CLOSED` + `EOSE`, and retry while an earlier `CLOSED`-concluded route remains open.

### 2. Documentation & Spec Reconciliation

- **`crates/routers/outbox/README.md`**: Update cache-before-indexer backfill, active-route pinning, and `CLOSED` retry descriptions.
- **`docs/specs/routing.md`**: Reconcile A13 (`RelayList` dedup, live replacement), A14 (active-route pinning), and A15/A27 (cache-before-indexer backfill, `CLOSED` retryability).
