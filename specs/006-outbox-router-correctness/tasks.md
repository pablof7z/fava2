---
description: "Task list for Outbox Router Cache & Relay-List State Machine Correctness (006-outbox-router-correctness)"
---

# Tasks: Outbox Router Cache & Relay-List State Machine Correctness

**Input**: Design documents from `/specs/006-outbox-router-correctness/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Tests**: Included per `spec.md` acceptance scenarios and `quickstart.md` (unit and async regression tests in `crates/routers/outbox/src/lib.rs`).

**Organization**: Tasks are grouped by user story (`US1`, `US2`, `US3`) in priority order. No separate Foundational phase is required because `016-router-context-dag`'s `RouterContext` is already on `master` and all five fixes live in `fava-router-outbox`.

## Format: `[ID] [P?] [Story?] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`, `[US2]`, `[US3]`) on user-story phase tasks only
- Exact file paths are included in every task description

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Verify clean worktree baseline before code edits (zero new crates or Cargo/Bazel dependencies required).

- [X] T001 Verify clean worktree baseline by running `cargo test -p fava-router-outbox` against `Cargo.toml`

---

## Phase 2: User Story 1 — Cache-Before-Indexer Backfill and Active-Route LRU Pinning (Priority: P1) 🎯 MVP

**Goal**: Serve already-cached kind-10002 relay lists synchronously without firing cold-start indexer `REQ`s or holding the `entries` mutex across `.start()` calls, and pin every pubkey referenced by an open `OutboxWork` so LRU eviction never strands an active route.

**Independent Test**: `cargo test -p fava-router-outbox` passes async regression tests covering preloaded local cache hits with zero indexer `REQ`s, same-route and concurrent-route LRU overflow with `OutboxRouter::with_capacity(ctx, 2, None)`, and eviction of unpinned entries after open routes drop.

### Implementation for User Story 1

- [X] T002 [US1] Add `Entry.active_routes` (`data-model.md` `Entry.active_routes`, `Entry.state`, `Entry.held`, `Entry.lookup`) and `RoutePins` drop guard (`data-model.md` `RoutePins.shared`, `RoutePins.keys`) held by `OutboxWork` (declared before lookups so pins decrement via `entries.peek_mut` before `Lookup::drop` runs), and guard `evict_unused` with `entry.active_routes == 0 && entry.lookup.strong_count() == 0` in `crates/routers/outbox/src/lib.rs`
- [X] T003 [US1] Refactor `OutboxRouter::open_for` to increment `Entry.active_routes` (`data-model.md` `Entry.active_routes`), start per-key `.use_relays(false)` subscriptions outside the `entries` lock, reconcile concurrent `open_for` insertions on lock re-entry, drain synchronous `changes.try_recv()` backfill before creating a `Lookup` only for keys remaining `State::Pending` (`data-model.md` `Entry.state`, `Entry.lookup`), snapshot `indexers` under `entries`, evict and abort outside `entries`, and deduplicate relay URLs in `Lookup::search` (`data-model.md` `Searches.subscriptions`) in `crates/routers/outbox/src/lib.rs` (depends on T002)
- [X] T004 [US1] Add regression tests for preloaded cold-start cache hits firing zero indexer `REQ`s, same-route and concurrent-route LRU pinning under capacity 2, and unpinned eviction after routes drop in `crates/routers/outbox/src/lib.rs` (depends on T003)

**Checkpoint**: User Story 1 passes all cache-backfill and LRU-pinning tests independently without touching unrelated stories.

---

## Phase 3: User Story 2 — Live Kind-10002 Replacement and `RelayList::parse` Deduplication (Priority: P1)

**Goal**: Add newly declared relays when an author publishes a replacement kind-10002 while a route is open (preserving grow-only behavior), and deduplicate repeated or trailing-slash-normalized `r` tags in first-seen order before `author_max_write_relays` truncation.

**Independent Test**: `cargo test -p fava-router-outbox` passes unit and async tests covering full replacement (`[r1, r2] -> [r3, r4]`), partial replacement (`[r1, r2] -> [r1, r3]`), and duplicate/trailing-slash `r` tags under `author_max_write_relays(Some(2))`.

### Implementation for User Story 2

- [X] T005 [US2] Update `pick_relays` to count only still-valid relays (`picked.iter().filter(|(relay, authors)| authors.contains(author) && relays.contains(relay)).count() >= RELAYS_PER_AUTHOR`) so live full and partial kind-10002 replacements add newly declared relays while keeping earlier picks in `crates/routers/outbox/src/lib.rs`
- [X] T006 [US2] Deduplicate `RelayList.read` and `RelayList.write` (`data-model.md` `RelayList.read`, `RelayList.write`) in first-seen order using `RelayUrl` equality inside `RelayList::parse` before `writes()` applies `.take(maximum)` in `crates/routers/outbox/src/lib.rs`
- [X] T007 [US2] Add regression tests for live full (`[r1, r2] -> [r3, r4]`) and partial (`[r1, r2] -> [r1, r3]`) kind-10002 replacement on open routes and duplicate/trailing-slash `r` tags under `author_max_write_relays(Some(2))` in `crates/routers/outbox/src/lib.rs` (depends on T005, T006)

**Checkpoint**: User Story 2 passes all live-replacement and `RelayList::parse` deduplication tests independently.

---

## Phase 4: User Story 3 — Indexer `CLOSED` Finishes Active Route Without Poisoning `State::NoList` (Priority: P1)

**Goal**: Distinguish indexer `EOSE` from `CLOSED` so an active route finishes once every current indexer answers, `State::NoList` is persisted only when every current indexer answered `EOSE`, and a `CLOSED`-settled lookup leaves still-pending pubkeys retryable by later routes or newly added indexers.

**Independent Test**: `cargo test -p fava-router-outbox` passes async regression tests covering `CLOSED` finishing without caching `State::NoList` followed by retry after refusal ends (both after route drop and while the first route stays open), `EOSE` still persisting `State::NoList`, and partial `CLOSED` + `EOSE` across two indexers followed by removing the `CLOSED` indexer.

### Implementation for User Story 3

- [X] T008 [US3] Introduce `IndexerAnswer` (`data-model.md` `IndexerAnswer`) and replace `Searches.done` with `Searches.answers` and `Searches.concluded` (`data-model.md` `Searches.answers`, `Searches.concluded`, `Searches.subscriptions`), updating `Lookup::search`, `Lookup::forget`, `answered`, `Lookup::conclude_if_answered`, and `Shared::no_list` so `State::NoList` is recorded only when every current indexer answered `IndexerAnswer::Eose` and `CLOSED` sets `concluded = true` and wakes routes without writing `State::NoList` in `crates/routers/outbox/src/lib.rs` (depends on T003)
- [X] T009 [US3] Update `OutboxWork::routes`, `OutboxRouter::open_for`, and `Lookup::drop` so `Pending` keys count as finished for routes holding a concluded `Lookup`, newly opened routes retry `Pending` keys whose attached `Lookup` is already concluded (`data-model.md` `Entry.state`, `Entry.lookup`, `Searches.concluded`), and `Lookup::drop` pops `Pending` only when `Entry.active_routes == 0` and no newer lookup owns the entry (`data-model.md` `Entry.active_routes`, `Entry.lookup`) in `crates/routers/outbox/src/lib.rs` (depends on T008)
- [X] T010 [US3] Add regression tests for indexer `CLOSED` finishing without caching `State::NoList` and retrying on a later route (both after route drop and while the earlier `CLOSED`-concluded route remains open), `EOSE` still caching `State::NoList`, and partial `CLOSED` + `EOSE` transitioning to `State::NoList` once the `CLOSED` indexer is removed in `crates/routers/outbox/src/lib.rs` (depends on T009)

**Checkpoint**: All three user stories pass every existing and new unit and BDD test in `fava-router-outbox`.

---

## Phase 5: Polish & Cross-Cutting Concerns

**Purpose**: Reconcile crate documentation and product specs and run full Cargo, UniFFI, and Bazel verification.

- [X] T011 [P] Update cache-before-indexer backfill, active-route LRU pinning, live replacement, deduplication, and `CLOSED` retry descriptions in `crates/routers/outbox/README.md`
- [X] T012 [P] Reconcile A13 (`RelayList` dedup, live replacement), A14 (active-route pinning), and A15/A27 (cache-before-indexer backfill, `CLOSED` retryability) in `docs/specs/routing.md`
- [X] T013 Run full verification (`cargo test -p fava-router-outbox -p fava -p fava-routing`, `cargo test -p fava-router-outbox --features uniffi`, and `tools/bazelw test //crates/routers/outbox/... //crates/fava/... //crates/fava-routing/...`) and confirm zero warnings or failures

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Starts immediately (`T001`).
- **User Story 1 (Phase 2)**: `T002` -> `T003` -> `T004` in `crates/routers/outbox/src/lib.rs`.
- **User Story 2 (Phase 3)**: `T005` -> `T006` -> `T007` in `crates/routers/outbox/src/lib.rs` (independent of US1/US3 logically; sequenced because all edits share `crates/routers/outbox/src/lib.rs`).
- **User Story 3 (Phase 4)**: `T008` -> `T009` -> `T010` in `crates/routers/outbox/src/lib.rs` (depends on `T003`'s refactored `open_for` and `Entry.active_routes`).
- **Polish (Phase 5)**: `T011` and `T012` run in parallel across separate doc files; `T013` runs after all code, test, and doc tasks complete.

### Parallel Opportunities

```bash
# Phase 5 parallel documentation & spec reconciliation:
Task: "T011 [P] Update crates/routers/outbox/README.md"
Task: "T012 [P] Reconcile A13, A14, A15, and A27 in docs/specs/routing.md"
```

## Implementation Strategy

### MVP First (Phase 1 + User Story 1)
1. Complete `T001` (clean baseline test pass).
2. Complete `T002`–`T004` (active-route LRU pinning and cache-before-indexer backfill without holding `entries` across `.start()`).

### Incremental Completion
3. Complete `T005`–`T007` (live kind-10002 replacement in `pick_relays` and `RelayList::parse` deduplication).
4. Complete `T008`–`T010` (indexer `CLOSED` vs `EOSE` settlement and retry semantics).
5. Complete `T011`–`T013` (crate README, `docs/specs/routing.md` reconciliation, and full Cargo + UniFFI + Bazel test verification).
