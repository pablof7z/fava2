---
description: "Task list for Publication Recipient Inbox Routing (018-recipient-inbox-routing)"
---

# Tasks: Publication Recipient Inbox Routing

**Input**: Design documents from `/specs/018-recipient-inbox-routing/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Tests**: Included per `spec.md` acceptance scenarios and `quickstart.md` (unit tests in `fava-routing` and integration tests in `fava-router-outbox` and `fava-router-fallback`).

**Organization**: Tasks are grouped by user story (`US1` and `US2`) so list/fan-out gating and NIP-22 uppercase `"P"` support can be verified cleanly. No separate Foundational phase is required because `KIND_CONTACT_LIST` and `KIND_COMMENT` already exist in `fava-primitives` and both routers already call `fava_routing::recipients`.

## Format: `[ID] [P?] [Story?] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`, `[US2]`) on user-story phase tasks only
- Exact file paths are included in every task description

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Verify clean worktree baseline before code edits (zero new crates or Cargo/Bazel dependencies required).

- [X] T001 Verify clean worktree baseline by running `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` against `Cargo.toml`

---

## Phase 2: User Story 1 — Exclude List Kinds and High-Fan-Out Events from Recipient Inbox Routing (Priority: P1) 🎯 MVP

**Goal**: Exclude `kind:3` and `10_000..=19_999` events and any event with 5 or more (`>= 5`) distinct valid recipient pubkeys from `fava_routing::recipients`, stopping list and high-fan-out inbox storms across both `fava-router-outbox` and `fava-router-fallback`.

**Independent Test**: `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` passes unit tests for `kind:3`, `10_000..=19_999`, boundary kinds `9_999`/`20_000`, 4 vs 5 distinct `p` tags, and duplicate/malformed `p` tags, plus router integration tests confirming zero recipient indexer lookups in `fava-router-outbox` and silent `fava-router-fallback` once the author is covered.

- [X] T002 [US1] Implement list-kind exclusion (`data-model.md` `Event.kind`), distinct valid `"p"` tag parsing (`data-model.md` `Event.tags`), and `< 5` distinct recipient gating (`data-model.md` `MAX_INBOX_RECIPIENTS`) in `recipients` in `crates/fava-routing/src/lib.rs`
- [X] T003 [US1] Add unit tests for `kind:3`, `kind:10000`/`10002`/`19999`, boundary kinds `9999`/`20000`, 4 vs 5 distinct `p` tags, and 5 duplicate + malformed `p` tags in `crates/fava-routing/src/tests.rs` (depends on T002)
- [X] T004 [P] [US1] Add async integration tests confirming `fava-router-outbox` spawns zero recipient indexer lookups for `kind:3`, `kind:10000`, and 5-`p`-tag `kind:1` publications in `crates/routers/outbox/src/lib.rs` (depends on T002)
- [X] T005 [P] [US1] Add integration tests confirming `fava-router-fallback` emits no fallback destination once the author is covered for `kind:3`, `kind:10002`, and 5-`p`-tag `kind:1` publications in `crates/routers/fallback/src/tests.rs` (depends on T002)

**Checkpoint**: List kinds and `>= 5` `p`-tag publications produce zero recipient lookups in `fava-router-outbox` and stay silent in `fava-router-fallback`.

---

## Phase 3: User Story 2 — Route Nested NIP-22 Comments to Root Authors via Uppercase `"P"` Tags (Priority: P1)

**Goal**: Include valid hex pubkeys from uppercase `"P"` tags alongside lowercase `"p"` tags on `kind:1111` (`KIND_COMMENT`) events only, counted together toward the `< 5` distinct recipient limit, while ignoring `"P"` on all other kinds.

**Independent Test**: `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` passes unit tests for `kind:1111` `"P"` + `"p"` (including combined distinct count 4 vs 5 and duplicate `"P"`/`"p"` for one pubkey) and non-comment kinds (`kind:1`, `kind:9735`) ignoring `"P"`, plus `fava-router-outbox` and `fava-router-fallback` routing tests for nested `kind:1111` comments.

- [X] T006 [US2] Extend `recipients` to include uppercase `"P"` tags alongside lowercase `"p"` when and only when `Event.kind == KIND_COMMENT` (`data-model.md` `Event.kind`, `Event.tags`) counted together against `MAX_INBOX_RECIPIENTS` (`data-model.md` `MAX_INBOX_RECIPIENTS`) in `crates/fava-routing/src/lib.rs` (depends on T002)
- [X] T007 [US2] Add unit tests for `KIND_COMMENT` (`1111`) `"P"` + `"p"` inclusion, combined distinct count 4 vs 5, deduplicated `"P"` + `"p"` for the same pubkey, and non-comment kinds (`kind:1`, `kind:9735`) ignoring `"P"` in `crates/fava-routing/src/tests.rs` (depends on T006)
- [X] T008 [P] [US2] Add async integration test confirming `fava-router-outbox` routes a nested `kind:1111` comment to both `"P"` root author and `"p"` parent author read relays in `crates/routers/outbox/src/lib.rs` (depends on T006)
- [X] T009 [P] [US2] Add integration test confirming `fava-router-fallback` covers an uncovered `kind:1111` `"P"` root author and stays silent once both author and `"P"` root author are covered in `crates/routers/fallback/src/tests.rs` (depends on T006)

**Checkpoint**: Both User Story 1 and User Story 2 pass all unit and router integration tests cleanly.

---

## Phase 4: Polish & Cross-Cutting Concerns

**Purpose**: Reconcile crate documentation and product specs and run full Cargo + Bazel validation.

- [X] T010 [P] Update `recipients` doc comment in `crates/fava-routing/src/lib.rs` and recipient description in `crates/fava-routing/README.md`
- [X] T011 [P] Mark A36–A38 `built` and remove the `Requested, not met by master` recipient-gating bullet in `docs/specs/routing.md`
- [X] T012 Run full `quickstart.md` validation (`cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` and `tools/bazelw test //crates/fava-routing/... //crates/routers/outbox/... //crates/routers/fallback/...`) and verify zero warnings or failures

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Starts immediately (`T001`).
- **User Story 1 (Phase 2)**: `T002` starts after `T001`; `T003`, `T004`, and `T005` run in parallel across separate files once `T002` lands.
- **User Story 2 (Phase 3)**: `T006` extends `T002` in `crates/fava-routing/src/lib.rs`; `T007`, `T008`, and `T009` run in parallel across separate files once `T006` lands.
- **Polish (Phase 4)**: `T010` and `T011` run in parallel; `T012` runs after all implementation, test, and doc tasks complete.

### Parallel Opportunities

```bash
# After T002 (US1 core in crates/fava-routing/src/lib.rs):
Task: "T003 [US1] Unit tests in crates/fava-routing/src/tests.rs"
Task: "T004 [P] [US1] Outbox integration tests in crates/routers/outbox/src/lib.rs"
Task: "T005 [P] [US1] Fallback integration tests in crates/routers/fallback/src/tests.rs"

# After T006 (US2 NIP-22 'P' in crates/fava-routing/src/lib.rs):
Task: "T007 [US2] NIP-22 unit tests in crates/fava-routing/src/tests.rs"
Task: "T008 [P] [US2] Outbox NIP-22 integration test in crates/routers/outbox/src/lib.rs"
Task: "T009 [P] [US2] Fallback NIP-22 integration test in crates/routers/fallback/src/tests.rs"

# Phase 4 parallel docs & spec reconciliation:
Task: "T010 [P] Update crates/fava-routing/src/lib.rs doc comment and crates/fava-routing/README.md"
Task: "T011 [P] Mark A36-A38 built and remove unmet bullet in docs/specs/routing.md"
```

## Implementation Strategy

### MVP First (Phase 1 + User Story 1)
1. Complete `T001` (baseline check).
2. Complete `T002`–`T005` (list-kind exclusion and `< 5` distinct recipient gating + unit and router integration tests).

### Incremental Completion
3. Complete `T006`–`T009` (NIP-22 `kind:1111` uppercase `"P"` support + unit and router integration tests).
4. Complete `T010`–`T012` (crate docs, `docs/specs/routing.md` reconciliation, and full Cargo + Bazel test verification).
