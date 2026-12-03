---
description: "Task list for #p-Only Read Handoff and Limited-Filter Narrowing (019-read-narrowing-and-fallback)"
---

# Tasks: `#p`-Only Read Handoff and Limited-Filter Narrowing

**Input**: Design documents from `/specs/019-read-narrowing-and-fallback/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Tests**: Included per `spec.md` acceptance scenarios and `quickstart.md` (unit tests in `fava-router-outbox` and `fava-router-fallback` covering `#p` coverage handoff, `AppRouter`-style empty-`covers` composition, malformed/empty `#p` fallthrough, `authors` + `#p` precedence, and limited-filter narrowing).

**Organization**: Tasks are grouped by user story (`US1` and `US2`) so `#p`-only read `Destination.covers` handoff and limited-filter narrowing can be implemented and verified cleanly. No separate Foundational phase is required because `Destination.covers` and `SingleLetterTag::LOWERCASE_P` already exist in `fava-routing` and `fava-primitives` with zero new dependencies or types.

## Format: `[ID] [P?] [Story?] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`, `[US2]`) on user-story phase tasks only
- Exact file paths are included in every task description

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Verify clean worktree baseline before code edits (zero new crates or Cargo/Bazel dependencies required).

- [X] T001 Verify clean worktree baseline by running `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` against `Cargo.toml`

---

## Phase 2: User Story 1 — Symmetric `#p`-Only Read Coverage Handoff Across `OutboxRouter`, `AppRouter`, and `FallbackRouter` (Priority: P1) 🎯 MVP

**Goal**: Populate `Destination.covers` for `#p`-only (`Basis::Tagged`) reads in `fava-router-outbox` and subtract covered `#p` pubkeys (narrowing `#p` to uncovered pubkeys with `covers: remaining`) in `fava-router-fallback` while preserving exact-filter containment only for filters with neither `authors` nor valid `#p` pubkeys.

**Independent Test**: `cargo test -p fava-router-outbox -p fava-router-fallback` passes tests verifying `#p` `Destination.covers` population on disjoint relays in `fava-router-outbox`, silent `fava-router-fallback` when all `#p` pubkeys are covered, partial `#p` fallback narrowing despite an `AppRouter`-style empty-`covers` whole-filter earlier destination, mixed valid/invalid `#p` values, `authors` + `#p` precedence, and invalid/empty `#p` falling through to exact-filter containment.

- [X] T002 [P] [US1] Populate `Destination.covers` with `served.clone()` for both `Basis::Authors` and `Basis::Tagged` (`#p`-only) reads per `data-model.md` (`OutboxWork::routes` `Destination.covers`) in `crates/routers/outbox/src/lib.rs`
- [X] T003 [P] [US1] Classify authorless reads with valid hex `SingleLetterTag::LOWERCASE_P` pubkeys symmetrically to `authors` reads (subtracting `covered`, narrowing `#p` to `remaining`, emitting `covers: remaining`) while preserving exact-filter containment when neither `authors` nor valid `#p` pubkeys exist per `data-model.md` (`FallbackWork::routes` `filter.authors`, `SingleLetterTag::LOWERCASE_P`, `Destination.covers`) in `crates/routers/fallback/src/lib.rs`
- [X] T004 [P] [US1] Add unit tests for `#p`-only read `Destination.covers` population across disjoint relays and `authors` + `#p` precedence in `crates/routers/outbox/src/lib.rs` (depends on T002)
- [X] T005 [P] [US1] Add unit tests for `#p` full coverage across disjoint relays, partial `#p` coverage with an `AppRouter`-style empty-`covers` whole-filter earlier destination, mixed valid/invalid `#p` values, `authors` + `#p` precedence, and invalid/empty `#p` exact-filter fallthrough in `crates/routers/fallback/src/tests.rs` (depends on T003)

**Checkpoint**: `#p`-only reads hand off coverage symmetrically over `Destination.covers` across `OutboxRouter`, `AppRouter`, and `FallbackRouter`, and non-`authors`/non-`#p` authorless reads preserve exact-filter containment.

---

## Phase 3: User Story 2 — Narrow `authors` and `#p` Read Filters Even When `filter.limit` Is Set (Priority: P1)

**Goal**: Narrow `authors` and `#p` pubkey sets on every read filter regardless of `filter.limit` in both `fava-router-outbox` and `fava-router-fallback`, preserving `filter.limit`.

**Independent Test**: `cargo test -p fava-router-outbox -p fava-router-fallback` passes tests routing `.limit(20)` / `.limit(5)` filters with `authors:[alice, bob]` and `#p:[alice, bob]` and asserting each relay receives only the pubkeys it serves with `.limit(N)` preserved.

- [X] T006 [US2] Remove the `if filter.limit.is_none()` guard in `narrow` so both `Basis::Authors` and `Basis::Tagged` narrow to `served` while preserving `filter.limit` per `data-model.md` (`narrow(filter, basis, served)`, `filter.limit`) in `crates/routers/outbox/src/lib.rs` (depends on T002)
- [X] T007 [US2] Remove the `if filter.limit.is_none()` guard on `authors` narrowing in `FallbackWork::routes` so both `authors` and `#p` narrow to `remaining` while preserving `filter.limit` per `data-model.md` (`FallbackWork::routes`, `filter.limit`) in `crates/routers/fallback/src/lib.rs` (depends on T003)
- [X] T008 [P] [US2] Add unit tests verifying `.limit(20)` filters narrow both `authors` and `#p` per relay while preserving `.limit(20)` in `crates/routers/outbox/src/lib.rs` (depends on T006)
- [X] T009 [P] [US2] Update `limited_reads_stay_whole_when_only_some_authors_are_covered` to assert limited `authors` narrowing with `.limit(5)` preserved and add a test for limited `#p` narrowing with `.limit(20)` preserved in `crates/routers/fallback/src/tests.rs` (depends on T007)

**Checkpoint**: Both User Story 1 and User Story 2 pass all unit and router tests cleanly.

---

## Phase 4: Polish & Cross-Cutting Concerns

**Purpose**: Reconcile crate documentation and product specs and run full Cargo (including `--features uniffi`) and Bazel validation.

- [X] T010 [P] Update `Destination.covers` doc comment in `crates/fava-routing/src/lib.rs` and `Destination.covers` prose in `crates/fava-routing/README.md`
- [X] T011 [P] Update `crates/routers/outbox/README.md` and `crates/routers/fallback/README.md` to document `#p` `Destination.covers` handoff and limited-filter narrowing
- [X] T012 [P] Reconcile `docs/specs/routing.md` (A5, A13, A18, and built-in routers table) to reflect `#p` `Destination.covers` handoff and limited-filter narrowing
- [X] T013 Run full verification (`cargo test -p fava-router-outbox -p fava-router-fallback -p fava-router-app -p fava-routing -p fava`, `cargo test -p fava-router-outbox --features uniffi`, `cargo test -p fava-router-fallback --features uniffi`, and `tools/bazelw test //crates/routers/outbox/... //crates/routers/fallback/... //crates/routers/app/... //crates/fava-routing/...`) and verify zero failures

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Starts immediately (`T001`).
- **User Story 1 (Phase 2)**: `T002` and `T003` run in parallel in separate crates after `T001`; `T004` follows `T002` and `T005` follows `T003`.
- **User Story 2 (Phase 3)**: `T006` follows `T002` (same file `crates/routers/outbox/src/lib.rs`); `T007` follows `T003` (same file `crates/routers/fallback/src/lib.rs`); `T008` follows `T006` and `T009` follows `T007`.
- **Polish (Phase 4)**: `T010`, `T011`, and `T012` run in parallel across distinct files; `T013` runs after all implementation, test, and documentation tasks complete.

### Parallel Opportunities

```bash
# Phase 2 implementation across independent router crates:
Task: "T002 [P] [US1] Populate Destination.covers for Basis::Tagged in crates/routers/outbox/src/lib.rs"
Task: "T003 [P] [US1] Subtract covered #p pubkeys and narrow #p in crates/routers/fallback/src/lib.rs"

# Phase 2 tests across independent router crates:
Task: "T004 [P] [US1] Outbox #p covers unit tests in crates/routers/outbox/src/lib.rs"
Task: "T005 [P] [US1] Fallback #p handoff unit tests in crates/routers/fallback/src/tests.rs"

# Phase 3 tests across independent router crates:
Task: "T008 [P] [US2] Outbox limited-filter narrowing unit tests in crates/routers/outbox/src/lib.rs"
Task: "T009 [P] [US2] Fallback limited-filter narrowing unit tests in crates/routers/fallback/src/tests.rs"

# Phase 4 parallel docs & spec reconciliation:
Task: "T010 [P] Update crates/fava-routing/src/lib.rs and crates/fava-routing/README.md"
Task: "T011 [P] Update crates/routers/outbox/README.md and crates/routers/fallback/README.md"
Task: "T012 [P] Reconcile docs/specs/routing.md"
```

## Implementation Strategy

### MVP First (Phase 1 + User Story 1)
1. Complete `T001` (baseline check).
2. Complete `T002`–`T005` (`#p`-only `Destination.covers` handoff in `fava-router-outbox` and `fava-router-fallback` + unit tests).

### Incremental Completion
3. Complete `T006`–`T009` (remove `if filter.limit.is_none()` guards in `fava-router-outbox` and `fava-router-fallback` + limited-filter narrowing unit tests).
4. Complete `T010`–`T013` (crate docs, `docs/specs/routing.md` reconciliation, and full Cargo + UniFFI + Bazel test verification).
