---
description: "Task list for Single-Socket Relay & Multi-Relay Pool Selection (015-relay-pool-connections)"
---

# Tasks: Single-Socket `Relay` & Multi-`Relay` Pool Selection

**Input**: Design documents from `/specs/015-relay-pool-connections/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/relay-pool-connections.md](contracts/relay-pool-connections.md), [quickstart.md](quickstart.md)

**Tests**: Included per `spec.md` acceptance scenarios and `quickstart.md` (unit, integration, and Cucumber BDD suites with `fail_on_skipped()`).

**Organization**: Tasks are grouped by user story (`US1`–`US4`) so each increment can be built and verified independently.

## Format: `[ID] [P?] [Story?] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`, `[US2]`, `[US3]`, `[US4]`) on user-story phase tasks only
- Exact file paths are included in every task description

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Establish an isolated worktree and verify baseline tests pass before edits (no new crates or Cargo/Bazel dependencies required).

- [X] T001 Create a dedicated git worktree on branch `015-relay-pool-connections` (leaving shared checkout on `master`) and verify baseline `cargo test -p fava-relay -p fava-relay-pools -p fava-subscriptions -p fava-publications -p fava-transport-mock` passes in `Cargo.toml`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Single-socket `fava-relay::Relay` auth-state/match surface and concurrent multi-session `fava-transport-mock` support that block all user stories.

**CRITICAL**: Complete this phase before starting User Stories 1–4.

- [X] T002 Define `RelayAuthState` and `RelayAccountMatch` enums per `data-model.md` (`RelayAuthState`, `RelayAccountMatch`) in `crates/fava-relay/src/relay.rs` and re-export them from `crates/fava-relay/src/lib.rs`
- [X] T003 Add `Inner.authentication` per `data-model.md` (`Inner.authentication`) in `crates/fava-relay/src/relay.rs`, resetting it to `RelayAuthState::Unauthenticated` on every transport disconnect in `run`, and implement `Relay::authentication()`, `Relay::account_match(account)`, and `Relay::is_idle()` (plus a test helper to drive `RelayAuthState` transitions for pool tests) in `crates/fava-relay/src/relay.rs`
- [X] T004 [P] Add unit tests covering `Relay::authentication()` default/disconnect reset, `Relay::account_match()`, and `Relay::is_idle()` in `crates/fava-relay/tests/relay.rs`
- [X] T005 [P] Replace single overwriting `RelayState.session` in `crates/fava-transport-mock/src/lib.rs` with concurrent per-connection session tracking so multiple pooled `Relay` handles targeting the same `RelayUrl` operate simultaneously in automatic and stepped modes, with unit tests in `crates/fava-transport-mock/src/lib.rs`

**Checkpoint**: `fava-relay` exposes single-socket `Relay::authentication()`, `account_match()`, and `is_idle()`, and `fava-transport-mock` supports concurrent sessions per URL.

---

## Phase 3: User Story 1 - Unauthenticated Multi-Account Sharing (Priority: P1) 🎯 MVP

**Goal**: Move `FavaRelayPools` from 1:1 `RelayMap` to per-URL `Vec<Relay>` storage where any number of unauthenticated accounts share one `Relay` (one socket) per URL and known relays stay retained across idle periods.

**Independent Test**: Five accounts plus `None` calling `pool.relay(url, account)` all receive the same `Relay` handle (`pool.relays().len() == 1`, `connects() == 1`), and that `Relay` stays retained across idle disconnect.

- [X] T006 [US1] Replace `RelayMap` with `FavaRelayPools.by_url` and `FavaRelayPools.relays` per `data-model.md` (`FavaRelayPools.by_url`, `FavaRelayPools.relays`), update `FavaRelayPools::relay(url, account)` to reuse an unattributed `Relay` across accounts, and update `FavaRelayPools::open_requests()` to sum across `Arc<[Relay]>` in `crates/fava-relay-pools/src/lib.rs`
- [X] T007 [P] [US1] Update unit tests in `crates/fava-relay-pools/src/lib.rs` for `relay(url, account)`, `relays() -> Live<Arc<[Relay]>>`, unauthenticated multi-account sharing (5 accounts → 1 socket), and known-relay idle retention
- [X] T008 [P] [US1] Update existing BDD steps and feature files in `crates/fava-relay-pools/tests/bdd.rs` and `specs/crates/fava-relay-pools/features/relay_identity_and_reuse.feature` for `Arc<[Relay]>` and unauthenticated multi-account sharing

**Checkpoint**: `cargo test -p fava-relay-pools` passes with unauthenticated multi-account sharing on a single `Relay` per URL.

---

## Phase 4: User Story 2 - In-Place Attribution Splits Only New Work for Other Accounts (Priority: P1)

**Goal**: Complete `FavaRelayPools::relay(url, account)` selection (`ExactAccount` → `Unattributed` → spawn new `Relay`) and redundant idle extra pruning (`Disconnected` + `is_idle()`, always keeping ≥ 1 `Relay` per known URL).

**Independent Test**: Marking `Relay` #1 as `Authenticated(bob)` while Alice holds an open `REQ` keeps Alice's `REQ` running, reuses `Relay` #1 for Bob, spawns `Relay` #2 (`Unauthenticated`) for Alice's new lookup, sums `open_requests()` across both, and prunes `Relay` #2 once disconnected and idle.

- [X] T009 [US2] Implement `ExactAccount` → `Unattributed` → spawn selection and redundant idle extra pruning (keeping ≥ 1 `Relay` per URL per `data-model.md` `FavaRelayPools.by_url`) in `crates/fava-relay-pools/src/lib.rs`
- [X] T010 [P] [US2] Add unit tests verifying in-place attribution split, concurrent two-socket operation on one URL via multi-session `MockRelay`, `open_requests()` summation across split sockets, and redundant idle extra pruning in `crates/fava-relay-pools/src/lib.rs`
- [X] T011 [P] [US2] Add Cucumber BDD scenarios covering account-split pooling, concurrent sockets on one URL, and idle extra pruning in `crates/fava-relay-pools/tests/bdd.rs` and `specs/crates/fava-relay-pools/features/idle_lifecycle.feature`

**Checkpoint**: Multi-`Relay` pooling, concurrent per-URL sockets, and idle extra pruning pass all unit and BDD tests independently.

---

## Phase 5: User Story 3 - Per-Socket Introspection & `fava-repl` Visibility (Priority: P1)

**Goal**: Migrate `examples/fava-repl` from `RelayMap` to `Arc<[Relay]>` and display per-socket `Relay::authentication()` alongside `Connection` without breaking existing `.fava` scripts.

**Independent Test**: `tools/bazelw test //examples/fava-repl:...` passes, `PoolCard` and `RelayCard` render multiple sockets per URL with their `RelayAuthState`, and JSON output includes `"authentication"`.

- [X] T012 [P] [US3] Bind `Relay::authentication()` in `examples/fava-repl/modules/fava_relay/mod.rs`
- [X] T013 [P] [US3] Replace `Native::RelayMap` with `Native::RelayList` per `data-model.md` (`Native.RelayList`), watch `Relay::authentication()` in `relay_changes`, and include `"authentication"` in `relay_list_json` in `examples/fava-repl/src/value.rs`
- [X] T014 [US3] Update `pool_view` to `Live<Arc<[Relay]>>`, watch `Relay::authentication()`, and accept optional 2nd account argument on REPL `pool.relay(url, [account])` (default `None`) in `examples/fava-repl/modules/fava_relay_pools.rs` (depends on T006, T013)
- [X] T015 [US3] Adapt `PoolCard` and `RelayCard` from `RelayMap` to `Arc<[Relay]>` and render `RelayAuthState` badge beside connectivity in `examples/fava-repl/modules/fava_relay/relay_cards.rs` (depends on T012, T013)

**Checkpoint**: `examples/fava-repl` builds and passes all card, value, and `.fava` script tests with per-socket `RelayAuthState` visibility.

---

## Phase 6: User Story 4 - Subscriptions & Publications Pass Acting Account to Pool (Priority: P1)

**Goal**: Forward each operation's resolved acting account (`Scope::session()` / `PublicationRecord.session`) into `FavaRelayPools::relay(url, account)` without introducing auth awareness into `fava-subscriptions` or `fava-publications`.

**Independent Test**: Scoped subscriptions call `relay_for(&url, Some(alice))`; publishing Bob's pre-signed event under Alice's session calls `relay_for(url, Some(alice))`, not `Some(bob)`.

- [X] T016 [P] [US4] Update `RelayFor` per `data-model.md` (`fava-subscriptions.RelayFor`) and pass `scope.session().map(Session::public_key)` inside `refresh()` in `crates/fava-subscriptions/src/lib.rs`, updating unit tests in `crates/fava-subscriptions/src/lib.rs` and BDD harness in `crates/fava-subscriptions/tests/bdd.rs`
- [X] T017 [P] [US4] Update `Delivery.relay_for` and `start_delivery` per `data-model.md` (`fava-publications.relay_for`) and pass `record.session` inside `start_sends()` in `crates/fava-publications/src/lib.rs`, updating unit tests in `crates/fava-publications/src/lib.rs` and BDD harness in `crates/fava-publications/tests/bdd.rs`
- [X] T018 [US4] Update the two `relay_for` closures in `Fava::new` to forward `account` into `relays.relay(url, account)` in `crates/fava/src/lib.rs` (depends on T006, T016, T017)
- [X] T019 [P] [US4] Add tests verifying `fava-subscriptions` forwards `Scope::session()` and `fava-publications` forwards `PublicationRecord.session` (even when differing from `event.pubkey`) in `crates/fava-subscriptions/src/lib.rs` and `crates/fava-publications/src/lib.rs`

**Checkpoint**: End-to-end `Fava` subscriptions and publications pass acting account cleanly to `FavaRelayPools::relay(url, account)`.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Reconcile product/crate specs with the built single-socket `Relay` + pool-owned multi-`Relay` contract and run full workspace verification.

- [X] T020 [P] Reconcile `docs/specs/relays.md` (A1, A19, A20, A38, A39) for single-socket `Relay`, public `Relay::authentication()`, and pool-owned multi-`Relay` selection
- [X] T021 [P] Reconcile `docs/specs/authentication.md` (A11, A12, A18) to remove the deferred multi-socket-in-`Relay` note and record pool-owned `Relay` selection + public `Relay::authentication()`
- [X] T022 [P] Update `specs/crates/fava-relay-pools/spec.md` (FR-001, FR-004, FR-005) and `crates/fava-relay-pools/README.md` for `relay(url, account)` and `relays() -> Live<Arc<[Relay]>>`
- [X] T023 Run full `quickstart.md` validation commands (`cargo test`, `tools/bazelw test`, and `tools/bazelw build //...`) across all affected crates and `examples/fava-repl`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Starts immediately (`T001`).
- **Foundational (Phase 2)**: Depends on `T001` — BLOCKS Phases 3–6 (`T002` → `T003`; `T004` and `T005` parallel after `T002`/`T003`).
- **User Story 1 (Phase 3)**: Depends on Phase 2 (`T006`, then `T007` & `T008` in parallel).
- **User Story 2 (Phase 4)**: Depends on `T006` (shares `crates/fava-relay-pools/src/lib.rs` with US1; `T009`, then `T010` & `T011` in parallel).
- **User Story 3 (Phase 5)**: Depends on Phase 2 (`T012`, `T013` can start right after Phase 2) and `T006` (`T014`, `T015`). Runs in parallel with Phase 4 & Phase 6.
- **User Story 4 (Phase 6)**: Depends on `T006` (`T016` and `T017` run in parallel, followed by `T018` and `T019`). Runs in parallel with Phase 4 & Phase 5.
- **Polish (Phase 7)**: Spec docs (`T020`, `T021`, `T022`) run in parallel; final validation (`T023`) runs after all code and spec tasks complete.

### Parallel Opportunities

```bash
# Phase 2 parallel verification & mock upgrade (once T003 is done):
Task: "T004 [P] Add fava-relay unit tests in crates/fava-relay/tests/relay.rs"
Task: "T005 [P] Concurrent multi-session MockRelay in crates/fava-transport-mock/src/lib.rs"

# Once T006 lands, US2 + US3 + US4 run in parallel across distinct crates:
Task: "T009 [US2] Pool ExactAccount/Unattributed selection & idle pruning in crates/fava-relay-pools/src/lib.rs"
Task: "T012 [P] [US3] Bind Relay::authentication() in examples/fava-repl/modules/fava_relay/mod.rs"
Task: "T013 [P] [US3] Native::RelayList + auth JSON in examples/fava-repl/src/value.rs"
Task: "T016 [P] [US4] Account-aware RelayFor in crates/fava-subscriptions/src/lib.rs"
Task: "T017 [P] [US4] Account-aware start_delivery in crates/fava-publications/src/lib.rs"

# Phase 7 parallel spec reconciliation:
Task: "T020 [P] Reconcile docs/specs/relays.md"
Task: "T021 [P] Reconcile docs/specs/authentication.md"
Task: "T022 [P] Update specs/crates/fava-relay-pools/spec.md and crates/fava-relay-pools/README.md"
```

## Implementation Strategy

### MVP First (Phase 1 + Phase 2 + User Story 1)
1. Complete `T001`–`T005` (single-socket `Relay` auth state/match + multi-session `MockRelay`).
2. Complete `T006`–`T008` (per-URL `Vec<Relay>` pool sharing 1 unauthenticated `Relay` across accounts).
3. Validate `cargo test -p fava-relay -p fava-relay-pools -p fava-transport-mock`.

### Incremental Completion
4. Complete `US2` (`T009`–`T011`): multi-account split + idle extra pruning.
5. Complete `US3` (`T012`–`T015`) and `US4` (`T016`–`T019`) in parallel: REPL visibility + `fava-subscriptions`/`fava-publications`/`fava` wiring.
6. Complete Phase 7 (`T020`–`T023`): reconcile specs and pass full `quickstart.md` Cargo + Bazel validation.
