---
description: "Task list for Strict Bottom-Up Runtime DAG (016-router-context-dag)"
---

# Tasks: Strict Bottom-Up Runtime DAG (`RouterContext` & `AuthContext`)

**Input**: Design documents from `/specs/016-router-context-dag/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Tests**: Included per `spec.md` acceptance scenarios and `quickstart.md` (unit, doctest, integration, and Cucumber BDD suites across `fava-subscriptions`, `fava-relay-pools`, `fava`, and `fava-router-outbox`).

**Organization**: Tasks are grouped by user story (`US1`–`US3`) in strict bottom-up DAG order so each layer can be built and verified cleanly. No separate Foundational phase is required because `US1` (`fava-subscriptions`) and the `fava-relay-pools` portion of `US2` are independent leaf crates with no shared prerequisites.

## Format: `[ID] [P?] [Story?] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`, `[US2]`, `[US3]`) on user-story phase tasks only
- Exact file paths are included in every task description

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Verify baseline tests pass on branch `016-router-context-dag` before code edits (zero new crates or Cargo/Bazel dependencies required).

- [ ] T001 Verify clean worktree baseline by running `cargo test -p fava-subscriptions -p fava-relay-pools -p fava -p fava-router-outbox` in `Cargo.toml`

---

## Phase 2: User Story 1 — `FavaSubscriptions` Below `FavaRouting` & No Fixed-Relay Routing Capture (Priority: P1) 🎯 MVP

**Goal**: Remove stored `FavaRouting` from `FavaSubscriptions`, provide routed `subscribe(input, routing: &FavaRouting)` and unrouted `subscribe_unrouted(input)` over one shared `subscribe_with` implementation, and ensure fixed-relay and unrouted refilter tasks retain zero `FavaRouting` clones.

**Independent Test**: `cargo test -p fava-subscriptions` and `tools/bazelw test //crates/fava-subscriptions:tests //crates/fava-subscriptions:doc //crates/fava-subscriptions:bdd` pass, including tests proving `subscribe_unrouted` never consults routing and fixed-relay `subscribe` drops external `FavaRouting` immediately while its refilter task is alive.

- [ ] T002 [US1] Remove stored `FavaRouting` from `FavaSubscriptions` and `FavaSubscriptionsBuilder` (per `data-model.md` `FavaSubscriptions`, `FavaSubscriptionsBuilder.recent_check_capacity`), change `FavaSubscriptions::builder(relay_for, settled)` to two arguments, add `subscribe(input, routing: &FavaRouting)` and `subscribe_unrouted(input)` delegating to shared `subscribe_with(input, routing: Option<FavaRouting>)`, and capture `Option<FavaRouting>` (per `data-model.md` `subscribe_with` refilter task `routing`) in the spawned refilter task in `crates/fava-subscriptions/src/lib.rs`
- [ ] T003 [US1] Update doctests and existing unit tests for the new `builder`/`subscribe` signatures and add unit tests verifying `subscribe_unrouted` never consults routing and fixed-relay `subscribe` (`!scope.uses_routers()`) retains zero `FavaRouting` references in its refilter task in `crates/fava-subscriptions/src/lib.rs`
- [ ] T004 [P] [US1] Update BDD harness `FavaSubscriptions::builder` and `subscribe(input, &routing)` call sites in `crates/fava-subscriptions/tests/bdd.rs`
- [ ] T005 [P] [US1] Update API signatures, examples, and `subscribe_unrouted` documentation in `crates/fava-subscriptions/README.md`

**Checkpoint**: `fava-subscriptions` compiles and passes all unit, doctest, and BDD suites independently with `FavaSubscriptions` decoupled from `FavaRouting`.

---

## Phase 3: User Story 2 — Build-Time `FavaRelayPools` Auth Policies & Cycle-Free `AuthContext` / `AcceptUserRelays` (Priority: P1)

**Goal**: Move NIP-42 auth policy installation to build-time `FavaRelayPoolsBuilder::auth_policies(...)` (removing `FavaRelayPools::install_auth_policies` and its `Mutex`), introduce `AuthContext` in `fava`, change `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P`, and remove `Weak<Inner>` from `AcceptUserRelays`.

**Independent Test**: `cargo test -p fava-relay-pools` and `tools/bazelw test //crates/fava-relay-pools:tests //crates/fava-relay-pools:doc` pass independently right after `T007`; `crates/fava/src/auth.rs` unit tests and `crates/fava/tests/features/authentication.feature` BDD pass once `T011` completes `FavaBuilder::build` wiring.

- [ ] T006 [P] [US2] Add `FavaRelayPoolsBuilder::auth_policies(...)` (per `data-model.md` `FavaRelayPoolsBuilder.auth_policies`), replace `Mutex<Arc<[Arc<dyn AuthenticationPolicy>]>>` on `Inner.auth_policies` with immutable `Arc<[Arc<dyn AuthenticationPolicy>]>` (per `data-model.md` `Inner.auth_policies`), and delete `FavaRelayPools::install_auth_policies` in `crates/fava-relay-pools/src/lib.rs`
- [ ] T007 [US2] Update `installed_auth_policy_authenticates_over_nip42_and_splits_pool_for_other_accounts` and pool tests in `crates/fava-relay-pools/src/lib.rs` to configure policies via `FavaRelayPools::builder(...).auth_policies(...)`, and document build-time `auth_policies(...)` in `crates/fava-relay-pools/README.md` (depends on T006)
- [ ] T008 [P] [US2] Define `AuthContext` with read-only `session()` (per `data-model.md` `AuthContext.session`), change `BuildPolicy` and `PreparedAuthPolicy::new` to take `&AuthContext`, and store `observations` and `session` directly on `AcceptUserRelays` (per `data-model.md` `AcceptUserRelays.observations`, `AcceptUserRelays.session`) removing `Weak<Inner>` in `crates/fava/src/auth.rs`
- [ ] T009 [US2] Update unit tests in `crates/fava/src/auth.rs` to construct `AuthContext` directly, verify `AcceptUserRelays` resolves live session signers without `Weak<Inner>`, and verify `Fava::inner` drops immediately when `Fava` drops with `AcceptUserRelays::prepare()` installed (depends on T008)
- [ ] T010 [P] [US2] Update `assemble_logged_out_signin_policy` in `crates/fava/tests/bdd.rs` so the logged-out sign-in scenario signals an app-side task/channel to call `fava.log_in(signer)` instead of capturing `&Fava` inside `PreparedAuthPolicy::new`

**Checkpoint**: `fava-relay-pools` passes all tests with immutable build-time auth policies, and `fava`'s `AuthContext` + cycle-free `AcceptUserRelays` implementation and tests are ready for `FavaBuilder::build` assembly.

---

## Phase 4: User Story 3 — `RouterContext`, Strict Bottom-Up `FavaBuilder::build`, and Acyclic `OutboxRouter` Teardown (Priority: P1)

**Goal**: Introduce `RouterContext`, split `SubscribeOps`/`PublishOps`, assemble `FavaBuilder::build` strictly bottom-up (Layers 0–8), switch `fava-router-outbox` from `Fava` to `RouterContext`, and verify immediate cycle-free teardown of `fava::Inner`, `OutboxRouter::Shared`, held cache-watch tasks, and `EventCache` / worker threads.

**Independent Test**: `cargo test -p fava -p fava-router-outbox` and `tools/bazelw test //crates/fava:... //crates/routers/outbox:...` pass, including regression tests proving synchronous drop of `fava::Inner` and `OutboxRouter::Shared` on `drop(fava)`, clean `EventCache` release after aborted held tasks finish, unrouted `ctx.subscribe(...)` sharing `recent_check_capacity`, and non-panicking orphaned `OutboxRouter` handles.

- [ ] T011 [US3] Re-export `AuthContext`, define `RouterContext` with read-only `session()` (per `data-model.md` `RouterContext.session`) and unrouted `subscribe(...)`, change `PreparedRouter::new` to `Fn(&RouterContext) -> R`, split `Ops` into `SubscribeOps` (per `data-model.md` `SubscribeOps.routing`, `SubscribeOps.session`) and `PublishOps` (per `data-model.md` `PublishOps.session`), wire `SubscribeBuilder::start_inner` to `FavaSubscriptions::subscribe` vs `subscribe_unrouted`, and reorder `FavaBuilder::build` strictly bottom-up (Layers 0–8, keeping `Fava` as `Arc<Inner>` with zero `WeakFava` per `data-model.md` `Fava`) in `crates/fava/src/lib.rs` (depends on T002, T006, T008)
- [ ] T012 [US3] Reconcile `router_is_none_inside_a_prepared_construction`, `routers_run_in_the_order_listed_and_a_subscription_made_while_building_is_routed`, and `builder_shares_encryption_store_and_recent_check_capacity_with_router_clones` for `&RouterContext` and add unit tests verifying unrouted `ctx.subscribe(...)` without explicit relays, shared `recent_check_capacity`, and immediate `fava::Inner` drop when a router retains `RouterContext` in `crates/fava/src/lib.rs` (depends on T011)
- [ ] T013 [P] [US3] Update `ordered_prepared_routers` and remove the obsolete in-build router lookup assertion for `&RouterContext` in `crates/fava/tests/bdd.rs` and `crates/fava/tests/features/assembly_and_session.feature` (depends on T011)
- [ ] T014 [US3] Replace `Shared.fava: Fava` with `Shared.ctx: RouterContext` (per `data-model.md` `Shared.ctx`) and update `OutboxRouterBuilder::build`, `OutboxRouter::with_capacity(ctx: &RouterContext, ...)`, and all `self.shared.ctx.subscribe(...)` call sites in `crates/routers/outbox/src/lib.rs` (depends on T011)
- [ ] T015 [US3] Update `a_route_naming_more_keys_than_the_capacity_keeps_every_key_for_the_next_route` to build via `PreparedRouter::new(|ctx| OutboxRouter::with_capacity(ctx, 2, None))` and add teardown regression tests (synchronous `OutboxRouter::Shared` drop + `EventCache` release after aborted held tasks finish; orphaned `OutboxRouter` handle not pinning `Fava::inner` and not panicking on `open`/`add`) in `crates/routers/outbox/src/lib.rs` (depends on T014)
- [ ] T016 [P] [US3] Update `PreparedRouter::new(&RouterContext)`, `PreparedAuthPolicy::new(&AuthContext)`, and bottom-up `FavaBuilder::build` documentation in `crates/fava/README.md`
- [ ] T017 [P] [US3] Update `OutboxRouter` retained-handle and teardown documentation from `Fava` to `RouterContext` in `crates/routers/outbox/README.md`

**Checkpoint**: Full bottom-up DAG compiles and passes all `fava` and `fava-router-outbox` unit, doctest, scoped-sdk, and BDD tests with verified cycle-free teardown.

---

## Phase 5: Polish & Cross-Cutting Concerns

**Purpose**: Mark Option B assumptions built across the product specs and run full `quickstart.md` Cargo + Bazel validation across the workspace.

- [ ] T018 [P] Mark A58 built in `docs/specs/fava.md`
- [ ] T019 [P] Mark A39 built in `docs/specs/routing.md`
- [ ] T020 [P] Mark A51 built in `docs/specs/subscriptions.md`
- [ ] T021 [P] Mark A66 built and remove the stale `FavaRelayPools::install_auth_policies` mention in `docs/specs/relays.md`
- [ ] T022 [P] Confirm A1 and A19 build-time `AuthContext` status in `docs/specs/authentication.md`
- [ ] T023 Run all `quickstart.md` validation commands (`tools/bazelw test` on `fava-subscriptions`, `fava-relay-pools`, `fava`, `fava-router-outbox`; `tools/bazelw build //...`; and `cargo test -p fava-subscriptions -p fava-relay-pools -p fava -p fava-router-outbox`) and verify zero warnings or failures

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Starts immediately (`T001`).
- **User Story 1 (Phase 2)** and **User Story 2 (Phase 3)** leaf tasks: Can run in parallel immediately after `T001` (`fava-subscriptions` in `T002`–`T005`, `fava-relay-pools` in `T006`–`T007`, `crates/fava/src/auth.rs` in `T008`–`T009`, and `crates/fava/tests/bdd.rs` auth step in `T010`).
- **User Story 3 (Phase 4)**: `T011` depends on `T002`, `T006`, and `T008`. Once `T011` lands, `T012`, `T013`, `T014` → `T015`, `T016`, and `T017` proceed in parallel across separate files.
- **Polish (Phase 5)**: Spec updates (`T018`–`T022`) run in parallel; final validation (`T023`) runs after all implementation and spec tasks complete.

### Parallel Opportunities

```bash
# After T001, work on US1 (fava-subscriptions) and US2 (fava-relay-pools + fava/auth) in parallel:
Task: "T002 [US1] Remove stored FavaRouting and add subscribe_unrouted in crates/fava-subscriptions/src/lib.rs"
Task: "T006 [P] [US2] Add FavaRelayPoolsBuilder::auth_policies and delete install_auth_policies in crates/fava-relay-pools/src/lib.rs"
Task: "T008 [P] [US2] Define AuthContext and remove Weak<Inner> from AcceptUserRelays in crates/fava/src/auth.rs"
Task: "T010 [P] [US2] Update assemble_logged_out_signin_policy in crates/fava/tests/bdd.rs"

# After T011 (FavaBuilder::build + RouterContext in crates/fava/src/lib.rs), fan out across files:
Task: "T012 [US3] Reconcile & add RouterContext unit tests in crates/fava/src/lib.rs"
Task: "T013 [P] [US3] Update ordered_prepared_routers BDD in crates/fava/tests/bdd.rs and assembly_and_session.feature"
Task: "T014 [US3] Switch OutboxRouter Shared.ctx to RouterContext in crates/routers/outbox/src/lib.rs"
Task: "T016 [P] [US3] Update crates/fava/README.md"
Task: "T017 [P] [US3] Update crates/routers/outbox/README.md"

# Phase 5 parallel spec reconciliation:
Task: "T018 [P] Mark A58 built in docs/specs/fava.md"
Task: "T019 [P] Mark A39 built in docs/specs/routing.md"
Task: "T020 [P] Mark A51 built in docs/specs/subscriptions.md"
Task: "T021 [P] Mark A66 built and remove stale install_auth_policies mention in docs/specs/relays.md"
Task: "T022 [P] Confirm A1/A19 status in docs/specs/authentication.md"
```

## Implementation Strategy

### MVP First (Phase 1 + User Story 1)
1. Complete `T001` (baseline check).
2. Complete `T002`–`T005` (`fava-subscriptions` decoupled from `FavaRouting` with `subscribe_unrouted` and zero fixed-relay refilter capture).
3. Validate `cargo test -p fava-subscriptions`.

### Incremental Completion
4. Complete `US2` (`T006`–`T010`): build-time `FavaRelayPoolsBuilder::auth_policies`, `AuthContext`, cycle-free `AcceptUserRelays`, and `authentication.feature` harness update; validate `cargo test -p fava-relay-pools`.
5. Complete `US3` (`T011`–`T017`): `RouterContext`, `SubscribeOps`/`PublishOps`, strict bottom-up `FavaBuilder::build`, `OutboxRouter` migration to `RouterContext`, teardown tests, and crate READMEs; validate `cargo test -p fava -p fava-router-outbox`.
6. Complete Phase 5 (`T018`–`T023`): mark Option B assumptions built across `docs/specs/` and pass full `quickstart.md` Cargo + Bazel validation.
