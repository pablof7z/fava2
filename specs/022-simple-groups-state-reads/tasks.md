# Tasks: Per-Relay NIP-29 Group State Reads with Event Identity and Lifecycle Visibility

**Input**: Design documents from `/specs/022-simple-groups-state-reads/`
**Prerequisites**: [plan.md](plan.md) (required), [spec.md](spec.md) (required), [research.md](research.md), [data-model.md](data-model.md), [contracts/rust-api.md](contracts/rust-api.md), [contracts/swift-uniffi.md](contracts/swift-uniffi.md), [quickstart.md](quickstart.md)

**Organization**: Tasks are grouped by user story to enable independent implementation and testing of each story. Shared UniFFI/Swift foundations (`fava-uniffi`, `fava-relay`, `fava-subscriptions`, `fava`) live at the start of Phase 6 (US4) so Rust work for US1–US3 is never blocked on Swift/UniFFI.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: Which user story this task belongs to (e.g., `US1`, `US2`, `US3`, `US4`)
- Include exact file paths in descriptions

---

## Phase 1: Setup (Baseline Verification)

**Purpose**: Confirm a clean worktree baseline before applying clean-break changes.

- [X] T001 Run baseline Rust test suite for `crates/fava-simple-groups/BUILD.bazel` (`tools/bazelw test //crates/fava-simple-groups:all`) on branch `022-simple-groups-state-reads` (HEAD `ee6b56cc`) to verify a clean starting state

---

## Phase 2: Foundational (Core Rust Snapshot Types & Decoders)

**Purpose**: Core `fava-simple-groups` snapshot models and decoders that MUST be complete before any user story's state-read behavior or Swift projection can be implemented.

**⚠️ CRITICAL**: No user story work (US1–US4) can begin until this phase is complete.

- [X] T002 [P] Update `SimpleGroupMetadata` and `SimpleGroupMetadata::from_event` in `crates/fava-simple-groups/src/metadata.rs` to add `SimpleGroupMetadata.event_id` and `SimpleGroupMetadata.relay_pubkey` alongside `SimpleGroupMetadata.id`, `SimpleGroupMetadata.name`, `SimpleGroupMetadata.picture`, `SimpleGroupMetadata.banner`, `SimpleGroupMetadata.about`, `SimpleGroupMetadata.private`, `SimpleGroupMetadata.restricted`, `SimpleGroupMetadata.hidden`, `SimpleGroupMetadata.closed`, `SimpleGroupMetadata.livekit`, `SimpleGroupMetadata.supported_kinds`, `SimpleGroupMetadata.parent`, `SimpleGroupMetadata.children`, and `SimpleGroupMetadata.tags` (all per [data-model.md](data-model.md)), preserving derived `Ord`/`PartialOrd` and leaving `SimpleGroupMetadataEdit` tag preservation intact
- [X] T003 [P] Add `SimpleGroupAdmins` (`SimpleGroupAdmins.event_id`, `SimpleGroupAdmins.relay_pubkey`, `SimpleGroupAdmins.admins`) and `SimpleGroupMembers` (`SimpleGroupMembers.event_id`, `SimpleGroupMembers.relay_pubkey`, `SimpleGroupMembers.members`) with `from_event` decoders and `SimpleGroupAdmin` (`SimpleGroupAdmin.pubkey`, `SimpleGroupAdmin.roles`) decoding (all per [data-model.md](data-model.md)) in `crates/fava-simple-groups/src/reads.rs`
- [X] T004 Re-export `SimpleGroupAdmins` and `SimpleGroupMembers` alongside `SimpleGroupAdmin` and `SimpleGroupMetadata` in `crates/fava-simple-groups/src/lib.rs` (enforcing `SimpleGroup*` naming with zero `"Evidence"` types per [contracts/rust-api.md](contracts/rust-api.md))

**Checkpoint**: Snapshot types and pure decoders are ready — US1 implementation can now begin.

---

## Phase 3: User Story 1 — Fresh, Fail-Closed One-Shot State Reads with Event Identity (Priority: P1) 🎯 MVP

**Goal**: Expose lazy per-relay `LatestQuery<T>` reads for `metadata` (`39000`), `admins` (`39001`), and `members` (`39002`) carrying `event_id` and `relay_pubkey`, remove the superseded group-wide `metadata` and flattened `admins`/`members` reads, and verify pre-start laziness plus all four fail-closed one-shot outcomes (`skip_cache().close_on_eose()`): populated state, present empty state, confirmed absent state, and relay refusal (`CLOSED`) or connection failure.

**Independent Test**: Run `tools/bazelw test //crates/fava-simple-groups:tests` verifying decoder edge cases, pre-start laziness, and all four one-shot fail-closed outcomes across `metadata`, `admins`, and `members`.

### Implementation & Verification for User Story 1

- [X] T005 [US1] Replace `SimpleGroup::metadata`, `SimpleGroup::admins`, and `SimpleGroup::members` in `crates/fava-simple-groups/src/reads.rs` with per-relay `Vec<(RelayUrl, LatestQuery<T>)>` reads keyed by `SimpleGroup.id` in `SimpleGroup.relays` order (per [data-model.md](data-model.md) and [contracts/rust-api.md](contracts/rust-api.md)), removing the group-wide `metadata` and flattened `LiveQuery` `admins`/`members` paths while preserving `pub(crate) fn metadata_query` and `simple_groups_on`
- [X] T006 [US1] Add pure decoder unit tests in `crates/fava-simple-groups/src/tests/reads.rs` covering `SimpleGroupMetadata::from_event`, `SimpleGroupAdmins::from_event`, and `SimpleGroupMembers::from_event` (`event_id`/`relay_pubkey`, wrong-kind and missing/empty-`d`-tag rejection, malformed `p`-tag skipping, empty role stripping with preserved non-empty role order, and valid zero-`p`-tag events decoding as `Some` with empty lists)
- [X] T007 [US1] Add stepped-relay integration tests in `crates/fava-simple-groups/src/tests/reads.rs` verifying pre-start laziness (zero connections, `REQ`s, or local cache observations before `.start()`) and all four fail-closed one-shot (`skip_cache().close_on_eose()`) outcomes for `metadata`, `admins`, and `members`: populated + EOSE (`Backfill::Complete`), present empty + EOSE (`Backfill::Complete`), confirmed absent + EOSE even with stale local cache (`Backfill::Complete`), and relay `CLOSED <reason>` or connection failure (`Backfill::Pending` with `ReqState::Closed(reason)` or `connect_error().is_some()`)
- [X] T008 [P] [US1] Update existing tests in `crates/fava-simple-groups/src/tests.rs` and `crates/fava-simple-groups/src/tests/composition.rs` for `SimpleGroupMetadata.event_id`/`SimpleGroupMetadata.relay_pubkey` and per-relay `SimpleGroup::metadata`, verifying `edit_metadata`, `simple_groups_on`, `simple_groups_admined_by`, `simple_groups_membered_by`, and `with_metadata` remain intact

**Checkpoint**: User Story 1 (MVP) is complete and passes `tools/bazelw test //crates/fava-simple-groups:tests`.

---

## Phase 4: User Story 2 — Uniform Per-Relay State Reads Across Multi-Relay Groups (Priority: P2)

**Goal**: Verify strict per-relay isolation across multi-relay groups in supplied relay order (including duplicate relay URLs), single-newest event selection per `(relay, group)` per state kind across distinct signers (never unioning), deletion fallback to next-newest or `None`, lossless `edit_metadata` round-tripping, and complete clean break across `fava-simple-groups` BDD scenarios and `examples/fava-repl`.

**Independent Test**: Run `tools/bazelw test //crates/fava-simple-groups:all //examples/fava-repl:tests //examples/fava-repl:fava_simple_groups_scripts //examples/fava-repl:simple_groups_chat_terminal`.

### Implementation & Verification for User Story 2

- [X] T009 [US2] Add multi-relay isolation, single-newest cross-signer replacement (no unioning), deletion fallback to next-newest or `None`, duplicate relay URL order preservation, and `edit_metadata` raw-tag preservation tests in `crates/fava-simple-groups/src/tests/reads.rs`
- [X] T010 [P] [US2] Update NIP-29 state-read BDD scenarios in `crates/fava-simple-groups/tests/features/state_and_content.feature` and step definitions in `crates/fava-simple-groups/tests/bdd.rs` for per-relay `metadata`, `admins`, and `members` snapshots carrying `event_id` and `relay_pubkey` and single-newest cross-signer replacement
- [X] T011 [P] [US2] Update `SimpleGroupMetadata` JSON rendering (`event_id`, `relay_pubkey`), add `SimpleGroupAdmins::from_event` and `SimpleGroupMembers::from_event` bindings, and change `SimpleGroup::metadata` to per-relay `[{ relay, query: LatestQuery }]` in `examples/fava-repl/modules/fava_simple_groups/mod.rs` (per [contracts/rust-api.md](contracts/rust-api.md))
- [X] T012 [P] [US2] Replace `SimpleGroup::admins` and `SimpleGroup::members` `LiveQuery` bindings with per-relay `[{ relay, query: LatestQuery }]` bindings rendering `SimpleGroupAdmins` and `SimpleGroupMembers` snapshots in `examples/fava-repl/modules/fava_simple_groups/queries.rs`
- [X] T013 [US2] Update REPL replay script and assertions in `examples/fava-repl/modules/fava_simple_groups/replay.rs` for per-relay `metadata`, `admins`, and `members` `LatestQuery` snapshots
- [X] T014 [P] [US2] Update `examples/fava-repl/showcase/simple-groups-content/simple-groups-content.fava` to read metadata via `$group.metadata($reader).0.query.start().live()`
- [X] T015 [P] [US2] Update `examples/fava-repl/tests/simple-groups-chat.py` to read member state from the `SimpleGroupMembers` snapshot returned by `$group.members($fava).0.query.start()`
- [X] T016 [US2] Run Bazel verification for `crates/fava-simple-groups/BUILD.bazel` and `examples/fava-repl/BUILD.bazel` (`tools/bazelw test //crates/fava-simple-groups:all //examples/fava-repl:tests //examples/fava-repl:fava_simple_groups_scripts //examples/fava-repl:simple_groups_chat_terminal`) to verify US1 and US2 end to end

**Checkpoint**: User Stories 1 and 2 pass all Rust unit, doc, BDD, and `fava-repl` tests with zero legacy read paths in Rust.

---

## Phase 5: User Story 3 — Ongoing Live State Monitoring with Honest Availability and Last-Known Separation (Priority: P3)

**Goal**: Verify ongoing live per-relay subscriptions (without `close_on_eose`) expose pre-EOSE catch-up, live replacement updates (additions, removals, clearing to present empty state), deletions to `None`, `CLOSED` refusal with reason, and relay disconnect/reconnect (`eose` reset to `false`, connection `Connecting`/`Retrying` -> `Connected`) separately from any retained last-known snapshot.

**Independent Test**: Run `tools/bazelw test //crates/fava-simple-groups:all` exercising ongoing live subscription unit tests and BDD scenarios.

### Implementation & Verification for User Story 3

- [X] T017 [P] [US3] Add stepped-relay ongoing live tests in `crates/fava-simple-groups/src/tests/reads.rs` verifying pre-EOSE catch-up (`live() == None` with `progress.eose == false`), post-EOSE live additions/removals/clearing to present empty snapshot with updated `event_id`, deletion to `None`, `CLOSED <reason>` surfacing `ReqState::Closed(reason)` while retaining the prior snapshot, and disconnect/reconnect resetting `progress.eose` to `false` and updating `relay.connection()`/`relay.connect_error()` while retaining the prior snapshot as last known
- [X] T018 [P] [US3] Add ongoing live availability and last-known separation BDD scenario(s) in `crates/fava-simple-groups/tests/features/state_and_content.feature` and step definitions in `crates/fava-simple-groups/tests/bdd.rs`
- [X] T019 [US3] Run Bazel verification for `crates/fava-simple-groups/BUILD.bazel` (`tools/bazelw test //crates/fava-simple-groups:all`) to verify all Rust unit, doc, and BDD scenarios for US1–US3 pass

**Checkpoint**: All Rust user stories (US1, US2, US3) are independently complete and verified.

---

## Phase 6: User Story 4 — Cross-Platform Apple/Swift Per-Relay State Reads and Lifecycle Visibility (Priority: P4)

**Goal**: Project relay/subscription lifecycle in their true owners (`fava-uniffi`, `fava-relay`, `fava-subscriptions`, `fava`), project lazy per-relay `SimpleGroup*Query` / `SimpleGroup*Subscription` / `LiveSimpleGroup*` and full snapshot accessors in `fava-simple-groups` with push-based zero-polling `LiveSource`/`Observed` reactivity, update `examples/fava-groups`, and add end-to-end Swift XCTests in `fixtures/swift-fava`.

**Independent Test**: Run `--//:uniffi` Bazel tests including `//crates/fava-cli:swift_visibility`, package and run supervised `swift test` in `fixtures/swift-fava`, and repackage + `xcodegen` + build `examples/fava-groups/ios/`.

### Shared UniFFI Foundations (`fava-uniffi`, `fava-relay`, `fava-subscriptions`, `fava`)

- [X] T020 [P] [US4] Add the `clone` arm (`($(#[$meta:meta])* $vis:vis $name:ident, clone $value:ty)`) to `fava_uniffi::live!` and add a unit test for it in `crates/fava-uniffi/src/lib.rs` (per [contracts/swift-uniffi.md](contracts/swift-uniffi.md))
- [X] T021 [P] [US4] Create `crates/fava-relay/uniffi.toml` (`omit_argument_labels = true`) and `crates/fava-relay/swift/LiveRelay.swift` declaring `LiveSource` conformances for `LiveConnection`, `LiveConnectError`, and `LiveReqProgress`
- [X] T022 [US4] Derive UniFFI traits on `Relay`, `Connection`, `ReqState`, and `ReqProgress` (`Connection`, `ReqState`, `ReqProgress.state`, `ReqProgress.eose` per [data-model.md](data-model.md)) in `crates/fava-relay/src/relay.rs` and on `TransportError` (`TransportError` / `description()` per [data-model.md](data-model.md)) in `crates/fava-relay/src/transport.rs`, expose `pub mod uniffi` in `crates/fava-relay/src/lib.rs`, and export `Relay`, `TransportError`, `LiveConnection`, `LiveConnectError`, and `LiveReqProgress` with `--//:uniffi` unit tests in `crates/fava-relay/src/uniffi.rs`
- [X] T023 [P] [US4] Add the `uniffi` feature and optional `fava-uniffi`/`uniffi` dependencies in `crates/fava-subscriptions/Cargo.toml` (updating `Cargo.lock`), wire `uniffi_features()`/`without_uniffi()`/`uniffi_deps(["//crates/fava-uniffi:lib"])` in `crates/fava-subscriptions/BUILD.bazel`, and create `crates/fava-subscriptions/uniffi.toml` (`omit_argument_labels = true`) and `crates/fava-subscriptions/swift/LiveRelayRequests.swift` (`LiveSource` conformances for `LiveBackfill` and `LiveRelayRequests`)
- [X] T024 [US4] Derive UniFFI traits on `Backfill` (`Backfill` per [data-model.md](data-model.md)) and `RelayRequest` (`RelayRequest.relay`, `RelayRequest.progress`, and keeping `RelayRequest.filters` internal to Rust as a UniFFI narrowing per [data-model.md](data-model.md) and [contracts/swift-uniffi.md](contracts/swift-uniffi.md)) and wire `pub mod uniffi` + `::uniffi::setup_scaffolding!()` in `crates/fava-subscriptions/src/lib.rs`, and create `crates/fava-subscriptions/src/uniffi.rs` exporting `RelayRequest::{relay, progress}`, `LiveBackfill`, and `LiveRelayRequests` with `--//:uniffi` unit tests
- [X] T025 [US4] Enable `fava-relay/uniffi` and `fava-subscriptions/uniffi` under `fava`'s `uniffi` feature in `crates/fava/Cargo.toml` and re-export `LiveBackfill` and `LiveRelayRequests` in `crates/fava/src/uniffi.rs`

### `fava-simple-groups` UniFFI Projection & Swift Sources

- [X] T026 [US4] Add `#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]` to `SimpleGroupAdmin` and `#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]` to `SimpleGroupAdmins` and `SimpleGroupMembers` in `crates/fava-simple-groups/src/reads.rs`, and update `crates/fava-simple-groups/src/uniffi.rs` to export `SimpleGroup::relays`, per-relay lazy `SimpleGroup::{metadata, admins, members}` (`SimpleGroup{Metadata,Admins,Members}Query`), started handles (`SimpleGroup{Metadata,Admins,Members}Subscription` with `relay`, `live`, `requests`, `backfill`, `close`, `stop`), `LiveSimpleGroup{Metadata,Admins,Members}`, and full accessors + `fromEvent` on `SimpleGroupMetadata` (narrowing Swift boolean getter names to `isPrivate`/`isRestricted`/`isHidden`/`isClosed`/`isLivekit` per [contracts/swift-uniffi.md](contracts/swift-uniffi.md)), `SimpleGroupAdmins`, and `SimpleGroupMembers`, removing the eager group-wide `SimpleGroup::metadata` projection
- [X] T027 [P] [US4] Delete `crates/fava-simple-groups/swift/LiveSimpleGroupMetadata.swift` and create `crates/fava-simple-groups/swift/LiveSimpleGroupState.swift` declaring `LiveSource` conformances for `LiveSimpleGroupMetadata`, `LiveSimpleGroupAdmins`, and `LiveSimpleGroupMembers`
- [X] T028 [P] [US4] Add `--//:uniffi` Rust projection unit tests in `crates/fava-simple-groups/src/tests/reads.rs` verifying `SimpleGroup::{relays, metadata, admins, members}`, `SimpleGroup*Query` option chaining and pre-start laziness, `SimpleGroup*Subscription::{relay, live, requests, backfill, close, stop}`, `RelayRequest::{relay, progress}`, `Relay::{url, connection, connect_error}`, and `LiveListener` push wakes

### Apple Consumers & Swift End-to-End Verification

- [X] T029 [P] [US4] Update `examples/fava-groups/ios/Sources/GroupScreen.swift` to read group metadata via `group.metadata(fava)[0].start().live()` with zero references to the removed group-wide `SimpleGroup.metadata(_:)` signature
- [X] T030 [P] [US4] Add `fava-simple-groups` (`features = ["uniffi"]`) to `fixtures/swift-fava/Cargo.toml` (updating `Cargo.lock`), add `//crates/fava-simple-groups:lib` to `_DEPS` in `fixtures/swift-fava/BUILD.bazel`, and export `pub use fava_simple_groups;` in `fixtures/swift-fava/src/lib.rs`
- [X] T031 [US4] Create push-based zero-polling XCTests in `fixtures/swift-fava/Tests/SwiftFavaTests/SimpleGroupStateTests.swift` covering per-relay `metadata`, `admins`, and `members` (`eventId()`, `relayPubkey()`, decoded fields/entries), populated vs. present empty vs. confirmed absent vs. `CLOSED` refusal (with message) vs. disconnected/reconnecting transitions, and fresh one-shot (`skipCache().closeOnEose()`) completion via `Observed(sub.backfill())` and explicit `sub.stop()`
- [X] T032 [US4] Run UniFFI/Swift verification per `specs/022-simple-groups-state-reads/quickstart.md`: `tools/bazelw test --//:uniffi //crates/fava-uniffi:tests //crates/fava-relay:tests //crates/fava-subscriptions:tests //crates/fava:tests //crates/fava-simple-groups:tests //crates/fava-cli:swift_visibility`, package and run supervised `swift test` for `fixtures/swift-fava/Package.swift`, and repackage + `xcodegen generate` + iOS build verification for `examples/fava-groups/ios/project.yml`

**Checkpoint**: User Story 4 is complete — Apple/Swift bindings, `examples/fava-groups`, and `fixtures/swift-fava` achieve 100% behavioral parity with zero polling.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Reconcile product specifications, requirements ledger, crate specifications, and READMEs, then run final full-suite verification.

- [X] T033 [P] Reconcile `docs/specs/protocols.md` (`fava-simple-groups` A9, A10, A17, and Design sections) with per-relay `LatestQuery` state reads, `SimpleGroupAdmins`, `SimpleGroupMembers`, `event_id`/`relay_pubkey`, and the owner's single-newest-event YAGNI ruling
- [X] T034 [P] Reconcile `docs/specs/swift-bindings.md` with the new UniFFI/Swift projections in `fava-relay`, `fava-subscriptions`, `fava`, and `fava-simple-groups` (including `fava_uniffi::live!` `clone` arm, `LiveRelay.swift`, `LiveRelayRequests.swift`, and `LiveSimpleGroupState.swift`)
- [X] T035 [P] Record the locked human decisions and verbatim owner YAGNI quote for `022-simple-groups-state-reads` in `docs/EXPLICIT_REQUIREMENTS.md` and update `specs/crates/fava-simple-groups/spec.md` (`FR-005`/`FR-006`/`FR-007`, Key Entities, and Acceptance Scenarios) to match the per-relay snapshot surface
- [X] T036 [P] Update state-read usage examples and API documentation in `crates/fava-simple-groups/README.md` and `examples/fava-repl/modules/fava_simple_groups/README.md`
- [X] T037 Run full final verification per `specs/022-simple-groups-state-reads/quickstart.md` across `crates/fava-simple-groups/BUILD.bazel`, `crates/fava-relay/BUILD.bazel`, `crates/fava-subscriptions/BUILD.bazel`, `crates/fava/BUILD.bazel`, `crates/fava-uniffi/BUILD.bazel`, `crates/fava-cli/BUILD.bazel`, and `examples/fava-repl/BUILD.bazel` (`//crates/fava-simple-groups:all`, `//crates/fava-relay:all`, `//crates/fava-subscriptions:all`, `//crates/fava:all`, `//crates/fava-uniffi:all`, `--//:uniffi` targets including `//crates/fava-cli:swift_visibility`, and `//examples/fava-repl:tests`, `//examples/fava-repl:fava_simple_groups_scripts`, `//examples/fava-repl:simple_groups_chat_terminal`) and confirm zero legacy group-wide `SimpleGroup::metadata` or flattened `admins`/`members` references remain anywhere in the repository

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: No dependencies — starts immediately (`T001`).
- **Phase 2 (Foundational)**: Depends on Phase 1 (`T001`) — blocks all user stories (`T002`–`T004`).
- **Phase 3 (US1 — P1 MVP)**: Depends on Phase 2 (`T004`). Delivers core per-relay `LatestQuery` state reads and fail-closed one-shot semantics (`T005`–`T008`).
- **Phase 4 (US2 — P2)**: Depends on Phase 3 (`T005`). Adds multi-relay/cross-signer/deletion-fallback coverage, updates BDD scenarios, and completes the `examples/fava-repl` clean break (`T009`–`T016`).
- **Phase 5 (US3 — P3)**: Depends on Phase 3 (`T005`) (and Phase 4 `T009`/`T010` when sharing `tests/reads.rs` and `tests/bdd.rs`). Verifies ongoing live monitoring and last-known separation (`T017`–`T019`).
- **Phase 6 (US4 — P4)**: Shared UniFFI foundation tasks (`T020`–`T025`) depend only on Phase 1 and can proceed in parallel with Phases 3–5; `fava-simple-groups` UniFFI projection (`T026`–`T032`) depends on both `T025` and Phase 3 (`T005`).
- **Phase 7 (Polish)**: Docs/spec/README reconciliation (`T033`–`T036`) can run in parallel after Phase 6 (`T026`–`T032`); final verification (`T037`) runs last.

### Within-Phase Ordering Constraints

- **Phase 2**: `T002` and `T003` run in parallel → `T004` re-exports both.
- **Phase 3 (US1)**: `T005` → `T006` → `T007` (sequential on `src/tests/reads.rs`); `T008` runs in parallel with `T006`/`T007`.
- **Phase 4 (US2)**: `T009`, `T010`, `T011`, `T012`, `T014`, `T015` can run in parallel → `T013` depends on `T011` and `T012` → `T016` verifies all.
- **Phase 5 (US3)**: `T017` and `T018` run in parallel → `T019` verifies all.
- **Phase 6 (US4)**:
  - `T020`, `T021`, `T023` run in parallel
  - `T022` depends on `T020` and `T021`
  - `T024` depends on `T022` and `T023`
  - `T025` depends on `T022` and `T024`
  - `T026` depends on `T025` and `T005`
  - `T027`, `T028`, `T029`, `T030` run in parallel after `T026`
  - `T031` depends on `T026`, `T027`, and `T030`
  - `T032` depends on `T028`, `T029`, and `T031`
- **Phase 7 (Polish)**: `T033`, `T034`, `T035`, `T036` run in parallel → `T037` verifies all.

---

## Parallel Execution Examples

### Phase 2 (Foundational)

```text
Parallel batch:
- T002: SimpleGroupMetadata event_id/relay_pubkey in crates/fava-simple-groups/src/metadata.rs
- T003: SimpleGroupAdmins & SimpleGroupMembers in crates/fava-simple-groups/src/reads.rs
Then:
- T004: Re-exports in crates/fava-simple-groups/src/lib.rs
```

### Phase 4 (User Story 2)

```text
Parallel batch:
- T009: Multi-relay / cross-signer / deletion tests in crates/fava-simple-groups/src/tests/reads.rs
- T010: BDD feature & steps in crates/fava-simple-groups/tests/{features/state_and_content.feature,bdd.rs}
- T011: REPL metadata/decoder bindings in examples/fava-repl/modules/fava_simple_groups/mod.rs
- T012: REPL admins/members bindings in examples/fava-repl/modules/fava_simple_groups/queries.rs
- T014: Showcase script in examples/fava-repl/showcase/simple-groups-content/simple-groups-content.fava
- T015: Chat E2E script in examples/fava-repl/tests/simple-groups-chat.py
Then:
- T013: REPL replay tests in examples/fava-repl/modules/fava_simple_groups/replay.rs
- T016: Full Rust + REPL test run
```

### Phase 6 (User Story 4)

```text
Parallel batch 1 (Shared UniFFI prep — can even overlap with US1–US3):
- T020: `clone` arm in crates/fava-uniffi/src/lib.rs
- T021: crates/fava-relay/uniffi.toml + crates/fava-relay/swift/LiveRelay.swift
- T023: crates/fava-subscriptions/{Cargo.toml,BUILD.bazel,uniffi.toml,swift/LiveRelayRequests.swift}

Sequential chain: T022 (fava-relay Rust) -> T024 (fava-subscriptions Rust) -> T025 (fava wiring) -> T026 (fava-simple-groups UniFFI)

Parallel batch 2 (after T026):
- T027: crates/fava-simple-groups/swift/LiveSimpleGroupState.swift (replacing LiveSimpleGroupMetadata.swift)
- T028: UniFFI Rust unit tests in crates/fava-simple-groups/src/tests/reads.rs
- T029: examples/fava-groups/ios/Sources/GroupScreen.swift
- T030: fixtures/swift-fava/{Cargo.toml,BUILD.bazel,src/lib.rs}
Then:
- T031: fixtures/swift-fava/Tests/SwiftFavaTests/SimpleGroupStateTests.swift
- T032: Full UniFFI + Swift XCTest + iOS showcase verification
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1 (`T001`) and Phase 2 (`T002`–`T004`).
2. Complete Phase 3 (`T005`–`T008`) — delivers per-relay `LatestQuery` reads with `event_id`/`relay_pubkey` and verified fail-closed one-shot semantics for `metadata`, `admins`, and `members`.
3. **STOP and VALIDATE**: Run `tools/bazelw test //crates/fava-simple-groups:tests` to confirm the MVP unblocks TTS29-style fail-closed daemon reads.

### Incremental Delivery

1. **MVP (Phases 1–3)**: Core per-relay `LatestQuery` reads + fail-closed one-shot verification (`T001`–`T008`).
2. **Multi-Relay & REPL Clean Break (Phase 4)**: Multi-relay isolation, single-newest cross-signer replacement, BDD updates, and `fava-repl` migration (`T009`–`T016`).
3. **Live Monitoring (Phase 5)**: Ongoing live catch-up, `CLOSED`, and disconnect/reconnect last-known verification (`T017`–`T019`).
4. **Apple / Swift Parity (Phase 6)**: Owned UniFFI projections across `fava-uniffi`, `fava-relay`, `fava-subscriptions`, `fava`, and `fava-simple-groups`, plus `examples/fava-groups` and push-based `fixtures/swift-fava` XCTests (`T020`–`T032`).
5. **Specs, Ledger & Docs (Phase 7)**: Reconcile `docs/specs/`, `docs/EXPLICIT_REQUIREMENTS.md`, `specs/crates/fava-simple-groups/spec.md`, READMEs, and run full verification (`T033`–`T037`).

---

## Notes

- Commit `2568eeb7` (`SimpleGroupPublish::publish` drafts-only tightening) and commit `ee6b56cc` (`021-remove-signer-propdrilling`) introduce **no signature deltas** against [plan.md](plan.md), [contracts/rust-api.md](contracts/rust-api.md), or [contracts/swift-uniffi.md](contracts/swift-uniffi.md). (`LatestQuery::with_session` retains its exact `impl Into<Session>` signature while internally normalizing read sessions to read-only and dropping ephemeral signers immediately.)
- Every constrained field in [data-model.md](data-model.md) is explicitly cited by `Entity.field` in its implementing task (`T002`, `T003`, `T005`, `T022`, `T024`).
- Avoid introducing any compatibility shims, `"Evidence"` type names, NIP-11 relay-pubkey checks, or client-side polling loops.
