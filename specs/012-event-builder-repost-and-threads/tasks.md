# Tasks: EventBuilder Repost, NIP-22 Root Integrity, and Thread Helpers

**Input**: Design documents from `/specs/012-event-builder-repost-and-threads/`
**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, `quickstart.md`

**Tests**: Included — `spec.md` explicitly requires BDD scenarios (`repost.feature`, `reply_comment.feature`), unit tests (`fava-event-builder/src/tests.rs`), and `FilterSnapshot` round-trip/integration tests (`fava/src/filter_tests.rs`).

**Organization**: Tasks are grouped by user story so each story can be implemented and verified independently.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: Which user story this task belongs to (`US1`, `US2`, `US3`, `US4`)
- Exact file paths are relative to repository root.

---

## Phase 1: Setup (Product Authority & Ruling Reconciliation)

**Purpose**: Record the user's 2026-12-05 ruling before implementation per the product-change reconciliation gate (`docs/specs/meta/requirements.md` and `docs/specs/meta/documentation.md`).

- [X] T001 [P] Record the user's 2026-12-05 ruling on non-redundant thread-parsing types and defensive malformed-event parsing under `## fava-event-builder` in `docs/EXPLICIT_REQUIREMENTS.md`
- [X] T002 [P] Quote the user's 2026-12-05 ruling verbatim under `## Requested` in `docs/specs/event-builder.md`

---

## Phase 2: Foundational (Shared Kind Constants)

**Purpose**: Add NIP-18 kind constants to `fava-primitives` before `fava-event-builder` consumes them.

- [X] T003 Define `KIND_REPOST` (`6`) and `KIND_GENERIC_REPOST` (`16`) per `data-model.md` (`KIND_REPOST`, `KIND_GENERIC_REPOST`) in `crates/fava-primitives/src/kind.rs`
- [X] T004 Re-export `KIND_REPOST` and `KIND_GENERIC_REPOST` at the crate root in `crates/fava-primitives/src/lib.rs` (depends on T003)

**Checkpoint**: `fava-primitives` exports `KIND_REPOST` and `KIND_GENERIC_REPOST`; all user stories can proceed.

---

## Phase 3: User Story 1 — Build a NIP-18 Repost Draft from Any Event (Priority: P1) 🎯 MVP

**Goal**: Provide infallible `EventBuilder::repost(&Event) -> Self` (and its UniFFI constructor projection) producing kind `6` or kind `16` drafts with proper `a`/`e`/`p`/`k` tags, JSON content (suppressed for NIP-70 `["-"]` or unsigned events), and anti-threading guarantees.

**Independent Test**: `crates/fava-event-builder/tests/features/repost.feature` passes via `cargo test -p fava-event-builder --test bdd` and `tools/bazelw test //crates/fava-event-builder:bdd`, and UniFFI builds cleanly via `cargo test -p fava --features uniffi`.

### Tests for User Story 1

- [X] T005 [US1] Add `repost` step bindings (reposting an event, asserting draft/finalized content matches an event's JSON, creating signed events without tags) in `crates/fava-event-builder/tests/bdd.rs`
- [X] T006 [US1] Add BDD scenarios covering kind `1`, kind `30023` addressable, kind `10002` replaceable, kind `1063` regular, kind `20001` ephemeral, kind `6`/`16` repost-of-repost, anti-threading on NIP-10 reply and NIP-22 comment, NIP-70 `["-"]` protected target, unsigned target, and chained setters in `crates/fava-event-builder/tests/features/repost.feature` (depends on T005)

### Implementation for User Story 1

- [X] T007 [US1] Implement `EventBuilder::repost(target: &Event) -> Self` per `data-model.md` (`EventBuilder::repost` and Repost Field Matrix: `kind`, `tags`, `content`) composing `tag_event` and appending `k` for non-kind-1 targets in `crates/fava-event-builder/src/lib.rs` (depends on T004)
- [X] T008 [P] [US1] Add UniFFI constructor `#[uniffi::constructor(name = "repost")] fn uniffi_repost(target: &Arc<Event>) -> Arc<Self>` per `data-model.md` (`EventBuilder::uniffi_repost`) in `crates/fava-event-builder/src/uniffi.rs` (depends on T007)

**Checkpoint**: User Story 1 passes `repost.feature` BDD scenarios and UniFFI compilation independently.

---

## Phase 4: User Story 2 — Prevent Contradictory Root Tag Propagation on Malformed NIP-22 Parents (Priority: P1)

**Goal**: Tighten NIP-22 root-scope extraction in `EventBuilder::reply` so malformed kind `1111` parents propagate at most one root identity family (`I` alone, or `A` with optional single `E`, or `E` with optional single `A`) and at most one readable `K` tag while keeping every existing valid scenario identical.

**Independent Test**: `crates/fava-event-builder/tests/features/reply_comment.feature` passes via `cargo test -p fava-event-builder --test bdd` and `tools/bazelw test //crates/fava-event-builder:bdd`.

### Tests for User Story 2

- [X] T009 [US2] Add malformed-parent scenarios (duplicate `E`, duplicate `A`, duplicate `I`, duplicate `K`, `E`+`I` conflict, `A`+`I` conflict, and valid `A`+`E` with redundant extra `E`) in `crates/fava-event-builder/tests/features/reply_comment.feature`

### Implementation for User Story 2

- [X] T010 [US2] Extract shared `nip22_scope_rows(event: &Event, uppercase: bool) -> Vec<Tag>` helper enforcing single identity family (`External` vs `Nostr` with at most one `A`/`a` and one `E`/`e`) and at most one `K`/`k`, and wire `EventBuilder::comment_on` to use it in `crates/fava-event-builder/src/lib.rs` (depends on T007)

**Checkpoint**: User Story 2 passes all existing and new malformed-parent scenarios in `reply_comment.feature`.

---

## Phase 5: User Story 3 — Read Thread Root/Parent and Build Reply-Thread Filters (Priority: P2)

**Goal**: Expose one non-redundant `ThreadTarget` enum, `thread_root(&Event)`, `thread_parent(&Event)`, and `reply_filter(&Event) -> FilterSnapshot` in `fava-event-builder` sharing the exact parser used by `EventBuilder::reply`, plus `From<FilterSnapshot> for fava::Filter` in `fava`.

**Independent Test**: Unit tests in `crates/fava-event-builder/src/tests.rs` and `crates/fava/src/filter_tests.rs` pass, confirming `thread_root`, `thread_parent`, `reply_filter`, `Filter::from(FilterSnapshot)`, and `fava.subscribe(Filter::from(reply_filter(&event)))` / `fava.query(Filter::from(reply_filter(&event)))`.

### Tests for User Story 3

- [X] T011 [P] [US3] Add unit tests for `thread_root`, `thread_parent` (NIP-10 marked/positional/malformed, NIP-22 `A`/`A`+`E`/`E`+`A`/`E`/`I`/malformed, non-reply kinds), `ThreadTarget` accessors, and `reply_filter` matched against `EventBuilder::reply` outputs via `fava_primitives::matches_filter` in `crates/fava-event-builder/src/tests.rs`
- [X] T012 [P] [US3] Add round-trip tests for `Filter::from(FilterSnapshot)` (all fields, empty `matches_nothing()` sets) and `fava.subscribe(Filter::from(reply_filter(&target)))` / `fava.query(Filter::from(reply_filter(&target)))` usage in `crates/fava/src/filter_tests.rs`

### Implementation for User Story 3

- [X] T013 [US3] Replace private `ThreadRoot` with public `ThreadTarget` (`ThreadTarget::Event.{id, kind, author, hint}`, `ThreadTarget::Coordinate.{coordinate, id, hint}`, `ThreadTarget::External.{id, kind, hint}` per `data-model.md`), its accessors (`author`, `hint`, `event_id`, `coordinate`), `pub fn thread_root(&Event) -> Option<ThreadTarget>`, `pub fn thread_parent(&Event) -> Option<ThreadTarget>`, and `pub fn reply_filter(&Event) -> FilterSnapshot` per `data-model.md` (`reply_filter`), reusing `thread_root` in `reply_to_note` and `nip22_scope_rows` in `thread_root`/`thread_parent`, in `crates/fava-event-builder/src/lib.rs` (depends on T010)
- [X] T014 [P] [US3] Implement `From<FilterSnapshot> for Filter` preserving empty `Some(BTreeSet::new())` sets per `data-model.md` (`FilterSnapshot` -> `fava::Filter` Conversion) in `crates/fava/src/filter.rs`

**Checkpoint**: User Story 3 passes all `fava-event-builder` and `fava` filter/subscription tests cleanly.

---

## Phase 6: User Story 4 — Reconcile Stale Capability and Spec Docs (Priority: P3)

**Goal**: Bring repository specs, capability notes, and crate README into agreement on `fava-event-builder` owning `reply`, `repost`, `ThreadTarget`, `thread_root`, `thread_parent`, and `reply_filter`, and `fava-simple-groups` owning saved-group lists (`10009`).

**Independent Test**: Review diffs across all five documentation files confirming zero stale claims about `fava-publications` building replies/reposts or missing saved-group lists, and `tools/bazelw test //crates/fava-event-builder:doc` passes.

- [X] T015 [P] [US4] Update A8, A14, add A27 (`repost`), A28 (`ThreadTarget`, `thread_root`, `thread_parent`), and A29 (`reply_filter` + `From<FilterSnapshot> for Filter`), and update `## Design` in `docs/specs/event-builder.md`
- [X] T016 [P] [US4] Update A8, kind ownership (`KIND_REPOST` / `KIND_GENERIC_REPOST`), and Master vs rulings #2 to close `repost` placement in `docs/specs/boundaries.md`
- [X] T017 [P] [US4] Update A22 to record `repost` superseded into `fava-event-builder` alongside `reply` in `docs/specs/publications.md`
- [X] T018 [P] [US4] Reconcile stale saved-group (`10009`) and `fava-publications` reply/repost entries in `docs/notes/wanted-capabilities.md`
- [X] T019 [P] [US4] Document `EventBuilder::repost`, `ThreadTarget`, `thread_root`, `thread_parent`, `reply_filter`, and Swift `repost` in `crates/fava-event-builder/README.md`

**Checkpoint**: All docs and crate READMEs are consistent and doctests pass.

---

## Phase 7: Polish & Verification

**Purpose**: Confirm untouched boundaries, run full Cargo + UniFFI + Bazel test suites, and leave the worktree clean for commit.

- [X] T020 Confirm `Content::__mention` in `crates/fava-event-builder/src/lib.rs` and `crates/fava-event-builder/tests/features/content_mentions.feature` remain untouched (no A11/A15 changes)
- [X] T021 Run `cargo test -p fava-primitives -p fava-event-builder -p fava`, `cargo test -p fava --features uniffi`, and `tools/bazelw test //crates/fava-primitives/... //crates/fava-event-builder/... //crates/fava/...`
- [X] T022 Remove `/tmp/fava2-012-repost-threads/target` and revert `MODULE.bazel.lock` if Bazel dirtied it

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: No dependencies — runs first.
- **Phase 2 (Foundational)**: No dependencies — blocks US1 (`KIND_REPOST`, `KIND_GENERIC_REPOST`).
- **Phase 3 (US1 — Repost)**: Depends on Phase 2.
- **Phase 4 (US2 — NIP-22 Root Integrity)**: Modifies `crates/fava-event-builder/src/lib.rs`, so runs sequentially after T007.
- **Phase 5 (US3 — Thread Helpers & Reply Filter)**: `fava-event-builder` tasks depend on T010 (`nip22_scope_rows`); `crates/fava/src/filter.rs` (T014) can run in parallel.
- **Phase 6 (US4 — Docs)**: All five doc files are independent and can be edited in parallel after implementation stabilizes.
- **Phase 7 (Polish & Verification)**: Depends on Phases 1–6.

### Parallel Opportunities

- Phase 1: T001 and T002 edit separate doc files in parallel.
- Phase 5: T011, T012, and T014 edit separate files in parallel.
- Phase 6: T015, T016, T017, T018, and T019 edit five separate documentation files in parallel.

---

## Implementation Strategy

### MVP First (User Story 1)

1. Complete Phase 1 (record ruling) and Phase 2 (`KIND_REPOST`, `KIND_GENERIC_REPOST`).
2. Complete Phase 3 (US1: `EventBuilder::repost` + UniFFI + `repost.feature`).
3. Validate `repost.feature` and UniFFI build.

### Incremental Delivery

1. Add Phase 4 (US2: defensive NIP-22 single-root propagation + `reply_comment.feature` scenarios).
2. Add Phase 5 (US3: `ThreadTarget`, `thread_root`, `thread_parent`, `reply_filter`, and `From<FilterSnapshot> for fava::Filter`).
3. Add Phase 6 (US4: documentation reconciliation across specs, capability notes, and README).
4. Run Phase 7 full Cargo, UniFFI, and Bazel verification and cleanup.
