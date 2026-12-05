# Tasks: Publications Terminality, Enumeration, Drop Teardown, and Crash-Safe JSON Durability

**Input**: Design documents from `/specs/008-publications-terminal-and-durability/`
**Prerequisites**: `plan.md` (required), `spec.md` (required), `research.md`, `data-model.md`, `quickstart.md`

**Tests**: Included as requested in `spec.md` acceptance scenarios and `quickstart.md`.

**Organization**: Tasks are grouped by user story to enable independent implementation and testing of each story.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (`US1`–`US6`)
- Exact file paths included in every task description

---

## Phase 1: Setup (Shared Verification)

**Purpose**: Confirm worktree state and affected crate layout before editing.

- [X] T001 Verify clean `008-publications-terminal-and-durability` branch state and target files across `crates/fava-publications/`, `crates/publications-store/json/`, `crates/fava/`, and `examples/fava-repl/` (confirming `crates/publications-store/memory/` remains untouched)

---

## Phase 2: Foundational (Core `FavaPublications` Ownership)

**Purpose**: Consolidate `FavaPublications` behind a single `Arc<Inner>` with a top-level shutdown `CancellationToken` cancelled in `Inner::drop`, blocking `US4` and `US6` and keeping subsequent `fava-publications` edits cohesive.

- [X] T002 Consolidate `FavaPublications` shared fields behind `Arc<Inner>` with a top-level `shutdown: CancellationToken` and synchronous `impl Drop for Inner` calling `self.shutdown.cancel()` in `crates/fava-publications/src/lib.rs` (per `data-model.md`: `FavaPublications.inner`, `Inner.store`, `Inner.records`, `Inner.emitted`, `Inner.stopped`, `Inner.intended`, `Inner.delivery`, `Inner.running`, `Inner.signers`, `Inner.bound_signers`, `Inner.shutdown`)

**Checkpoint**: `FavaPublications` owns a single `Arc<Inner>` with lock-free drop cancellation; user story work can proceed.

---

## Phase 3: User Story 1 — 20-Attempt Give-Up Completes Delivery and Deletes JSON State (Priority: P1) 🎯 MVP

**Goal**: Persist local 20-attempt give-up in `PublicationRecord::gave_up` without fabricating a `RelayAnswer`, update `unanswered_relays()`, `is_terminal()`, `RelayDelivery::status()`, and `emit_intended()`, trigger `<id>.json` deletion on give-up terminality, and preserve late factual answers.

**Independent Test**: Publish to one accepting relay and one unreachable relay, drive 20 failed connection attempts, verify `record.gave_up` contains the unreachable relay, `record.answers` does not, `RelayDelivery::status()` is `"gave up"`, `is_terminal()` is `true`, `emit_intended` omits the dead relay, `JsonPublicationStore` deletes `<id>.json`, and a late factual `OK` records in `answers` and removes the relay from `gave_up`.

### Implementation for User Story 1

- [X] T003 [US1] Add `gave_up` to `PublicationRecord` and `RelayDelivery` in `crates/fava-publications/src/lib.rs`, updating `unanswered_relays()`, `is_terminal()`, `deliveries()`, `RelayDelivery::status()`, `publish()`, `answer()` (clearing `gave_up` on first factual answer), `update()` (re-emitting intended relays on `gave_up` changes), and `deliver()` (`SendResult::GaveUp` recording `gave_up` while keeping `replies` open for late answers) per `data-model.md` (`PublicationRecord.id`, `PublicationRecord.event`, `PublicationRecord.session`, `PublicationRecord.targets`, `PublicationRecord.answers`, `PublicationRecord.gave_up`, `PublicationRecord.routing_finished`, `PublicationRecord.stopped`, `RelayDelivery.relay`, `RelayDelivery.answer`, `RelayDelivery.gave_up`)
- [X] T004 [P] [US1] Expose `#[uniffi::method(name = "gaveUpRelays")] fn uniffi_gave_up_relays(&self) -> Vec<RelayUrl>` on `PublicationRecord` in `crates/fava-publications/src/uniffi.rs` per `data-model.md` (`PublicationRecord.gave_up`)
- [X] T005 [P] [US1] Initialize `PublicationRecord.gave_up` in existing struct-literal test/card fixtures in `crates/publications-store/json/tests/bdd.rs`, `crates/fava/tests/bdd.rs`, and `examples/fava-repl/modules/fava_publications/publication_card.rs`
- [X] T006 [US1] Extend `gives_up_locally_after_twenty_attempts_and_keeps_late_relay_facts` in `crates/fava-publications/src/lib.rs` and add give-up terminal deletion test in `crates/publications-store/json/src/lib.rs` verifying `gave_up`, `"gave up"` status, `is_terminal()`, `emit_intended` removal, `<id>.json` deletion, and late factual answer clearing `gave_up`

**Checkpoint**: User Story 1 is independently functional and verifiable.

---

## Phase 4: User Story 2 — Enumerate Current Publications Through One Door (Priority: P1)

**Goal**: Provide a single-door `publications()` method on `FavaPublications`, `Fava`, and UniFFI returning live handles for every retained publication (both restored and in-session).

**Independent Test**: Persist publications in `JsonPublicationStore`, reopen `FavaPublications` and `Fava`, call `publications()`, and confirm every restored and newly published intent is returned in `PublicationId` order with reactive updates.

### Implementation for User Story 2

- [X] T007 [US2] Implement `FavaPublications::publications(&self) -> Vec<Live<PublicationState>>` in `crates/fava-publications/src/lib.rs`
- [X] T008 [US2] Forward `Fava::publications(&self) -> Vec<Live<PublicationState>>` in `crates/fava/src/lib.rs` and expose `#[uniffi::method(name = "publications")] fn uniffi_publications(&self) -> Vec<Arc<LivePublication>>` in `crates/fava/src/uniffi.rs`
- [X] T009 [P] [US2] Add `publications()` enumeration unit and integration tests (empty, populated, and restored across reopen) in `crates/fava-publications/src/lib.rs` and `crates/fava/tests/scoped_sdk.rs`

**Checkpoint**: User Story 2 is independently functional and verifiable.

---

## Phase 5: User Story 5 — Crash-Safe Atomic `JsonPublicationStore` Writes and Resilient Startup Load (Priority: P1)

**Goal**: Replace in-place JSON overwrites with sibling temp-file + `fs::rename`, ignore stray `.tmp` files and skip corrupt individual `.json` files in `load()`, and prove durability under real `SIGKILL`.

**Independent Test**: Verify `JsonPublicationStore::load()` ignores `*.tmp` files and skips corrupt `.json` files while loading valid siblings, and run a cross-process `SIGKILL` durability test confirming pre-kill committed records survive and reload cleanly.

### Implementation for User Story 5

- [X] T010 [US5] Update `JsonPublicationStore::save` to write `<id>.json.<pid>.<seq>.tmp` (`AtomicU64` sequence) + `fs::rename` (removing temp on failure) and update `JsonPublicationStore::load` to ignore non-`.json` files and skip individual corrupt/unreadable `.json` files in `crates/publications-store/json/src/lib.rs`
- [X] T011 [US5] Add unit tests for stray `.tmp` files, corrupt `.json` skipping, and a cross-process `SIGKILL` durability test in `crates/publications-store/json/src/lib.rs`

**Checkpoint**: User Story 5 is independently functional and verifiable.

---

## Phase 6: User Story 6 — Drop-Triggered Delivery Teardown Without Altering Durable State (Priority: P1)

**Goal**: Cancel all detached delivery tasks promptly when the last `FavaPublications` (or `Fava`) handle drops, releasing `Route`, `SendHandle`, `SendReply`, `SignerFuture`, `FavaRouting`, `FavaRelayPools`, `FavaEvents`, and `EventStore` without marking persisted records `stopped`, calling `save()`, deleting `<id>.json`, or firing callbacks.

**Independent Test**: Drop `FavaPublications` and `Fava` while publications are parked in retrying an unreachable relay, waiting on `PendingSigner`, awaiting an unfinished `Route`, and awaiting a late `SendReply`; verify all handles drop, `<id>.json` remains untouched with `stopped == false`, zero `on_stop` callbacks fire, and reopening resumes delivery.

### Implementation for User Story 6

- [X] T012 [US6] Update `FavaPublications::resume`, `deliver`, and `signed_event` in `crates/fava-publications/src/lib.rs` to allocate per-publication `self.inner.shutdown.child_token()`, hold only `Weak<Inner>` across `.await` points (reading `Delivery` transiently on upgrade), and use `biased;` `tokio::select!` with `_ = cancellation.cancelled()` first so drop-triggered shutdown aborts `sends`/`replies` and exits without mutating `stopped`, calling `save()`, or invoking callbacks
- [X] T013 [US6] Add drop-triggered teardown tests in `crates/fava-publications/src/lib.rs` covering all four parked states (unreachable relay, `PendingSigner`, unfinished `Route`, late `SendReply`), explicit `stop(A)` leaving `B` running, non-runtime `FavaPublications::open` drop, untouched `<id>.json` (`stopped == false`, zero `on_stop` callbacks), and resume on reopen
- [X] T014 [US6] Add a full `Fava` drop-teardown test in `crates/fava/src/lib.rs` confirming dropping `Fava` with parked publications releases `FavaRouting`, `FavaRelayPools`, `FavaEvents`, and `EventStore` while preserving unfinished `<id>.json` files on disk for restart

**Checkpoint**: User Story 6 is independently functional and verifiable.

---

## Phase 7: User Story 3 — Infallible Post-Admission Transitions (Priority: P2)

**Goal**: Remove dead `Result<(), StoreFailure>` return types from `FavaPublications::stop`, `FavaPublications::answer`, internal mutation helpers, `Fava::stop_publication`, and `uniffi_stop_publication`.

**Independent Test**: Call `publications.stop(id)`, `publications.answer(...)`, and `fava.stop_publication(id)` as unit-returning methods across Rust, REPL, doctests, and UniFFI while retaining `Result` on `open`, `new`, `publish`, and `PublishBuilder::start`.

### Implementation for User Story 3

- [X] T015 [US3] Remove dead `Result<(), StoreFailure>` from `FavaPublications::stop`, `FavaPublications::answer`, `change`, `record_relay_answer`, `add_targets`, and `apply_route` (returning `bool`) in `crates/fava-publications/src/lib.rs`, updating doctests and tests in `crates/fava-publications/src/lib.rs` and `crates/fava-publications/tests/bdd.rs`
- [X] T016 [P] [US3] Remove dead `Result<(), StoreFailure>` from `Fava::stop_publication` in `crates/fava/src/lib.rs` and `Fava::uniffi_stop_publication` in `crates/fava/src/uniffi.rs`, and update callers/tests in `crates/publications-store/json/src/lib.rs`, `crates/fava/tests/scoped_sdk.rs`, and `examples/fava-repl/modules/fava/mod.rs` (also exposing `publications()` on `Fava` in REPL if appropriate)

**Checkpoint**: User Story 3 is independently functional and verifiable.

---

## Phase 8: User Story 4 — Panic-Safe Delivery Cleanup Without Respawn Loops (Priority: P2)

**Goal**: Ensure a panic inside `deliver()` clears `id` from `running` and `signers` via a minimal `Weak<Inner>`-backed `DeliveryGuard` without auto-resuming during unwind, while preserving normal `SignerUnavailable` re-resume and drop no-op behavior.

**Independent Test**: Trigger a panic inside a delivery task, assert `id` is cleared from `running` and `signers` with zero respawn loop, and assert a subsequent explicit `bind_signer` / `resume` runs cleanly.

### Implementation for User Story 4

- [X] T017 [US4] Implement a clean, minimal `Weak<Inner>`-backed `DeliveryGuard` wrapping `deliver()` in `FavaPublications::resume` in `crates/fava-publications/src/lib.rs` that no-ops if `Inner` dropped, removes `id` from `running` and `signers` without calling `resume(id)` when `std::thread::panicking()`, and calls `finish_delivery(id)` on normal exit
- [X] T018 [US4] Add a panic-unwind unit test in `crates/fava-publications/src/lib.rs` proving `running` and `signers` clean up on panic without respawning and allow subsequent recovery via `bind_signer` / `resume`

**Checkpoint**: User Story 4 is independently functional and verifiable.

---

## Phase 9: Polish, Documentation & Verification

**Purpose**: Reconcile canonical specs, update crate/example READMEs, and run full targeted Cargo and Bazel verification.

- [X] T019 [P] Reconcile `docs/specs/publications.md` (A12, A13, A16, A17, A18, A19, A45, and Design sections) to reflect the implemented behavior and mark built assumptions
- [X] T020 [P] Update `crates/fava-publications/README.md`, `crates/publications-store/json/README.md`, `crates/fava/README.md`, and `examples/fava-repl/modules/fava_publications/README.md` for `gave_up`, `"gave up"` status, `publications()`, infallible `stop`/`answer`/`stop_publication`, drop teardown, and atomic/resilient JSON persistence
- [X] T021 Run verification commands (`cargo test -p fava-publications -p fava-publications-store-json -p fava`, `cargo test -p fava --features uniffi`, `cargo check -p fava-repl`, `tools/bazelw test //crates/fava-publications/... //crates/publications-store/json/... //crates/fava/... //crates/publications-store/memory:doc`), verify `crates/publications-store/memory` is unchanged, remove `/tmp/fava2-008-publications/target`, revert `MODULE.bazel.lock` if dirtied, and commit cleanly on `008-publications-terminal-and-durability`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: No dependencies.
- **Phase 2 (Foundational — `Arc<Inner>`)**: Blocks `US4` and `US6`; completing it first avoids rework across `crates/fava-publications/src/lib.rs`.
- **Phase 3 (US1)**, **Phase 4 (US2)**, **Phase 5 (US5)**, **Phase 6 (US6)**: P1 stories; `US5` operates exclusively in `crates/publications-store/json/` and can run in parallel with `US1`/`US2`/`US6`.
- **Phase 7 (US3)** and **Phase 8 (US4)**: P2 stories; `US4` builds directly on Phase 2 (`Weak<Inner>`) and Phase 6 (`deliver()`).
- **Phase 9 (Polish & Verification)**: Runs after all user story phases are complete.

### Parallel Opportunities

- Within **US1**: `T004` (`crates/fava-publications/src/uniffi.rs`) and `T005` (test/card fixtures in other crates) can run in parallel once `T003` defines `PublicationRecord::gave_up`.
- Across P1 stories: **US5** (`T010`–`T011` in `crates/publications-store/json/src/lib.rs`) is completely file-disjoint from `crates/fava-publications/src/lib.rs` and `crates/fava/`.
- Within **US3**: `T016` (`crates/fava/` and `examples/fava-repl/`) runs right after `T015` removes `Result` from `fava-publications`.
- Within **Polish**: `T019` (`docs/specs/publications.md`) and `T020` (crate/example READMEs) are independent documentation files and can be updated in parallel.

### Implementation Strategy

1. Complete Phase 1 + Phase 2 (`Arc<Inner>` + `Inner::drop`).
2. Land all `crates/fava-publications` core changes cleanly (`US1`, `US2`, `US6`, `US3`, `US4`) together with `crates/fava-publications/src/uniffi.rs` and comprehensive tests.
3. Land `crates/publications-store/json` atomic save, resilient load, give-up deletion test, and `SIGKILL` test (`US5` + `US1`).
4. Land `crates/fava`, `crates/fava/src/uniffi.rs`, `crates/fava/tests/`, and `examples/fava-repl/` updates (`US1`, `US2`, `US3`, `US6`).
5. Reconcile `docs/specs/publications.md` and READMEs, run all Cargo + Bazel tests, clean up `target/`, and commit on branch `008-publications-terminal-and-durability`.
