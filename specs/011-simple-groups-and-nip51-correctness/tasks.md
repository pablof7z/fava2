# Tasks: Simple Groups and NIP-51 Correctness

**Input**: Design documents from `/specs/011-simple-groups-and-nip51-correctness/`
**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, `quickstart.md`

**Tests**: Unit, mock-transport, BDD, and REPL script tests are explicitly requested in `spec.md` (`SC-001`–`SC-006`) and `plan.md`.

**Organization**: Tasks are grouped by user story so each story can be implemented and verified independently.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (`US1`, `US2`, `US3`, `US4`)
- Exact file paths are included in every task description.

---

## Phase 1: Setup

**Purpose**: Reconcile `011` design documents with recent `EventBuilderExt` rename (`3a560683`) before implementation.

- [X] T001 Reconcile stale `Draft` / `draft_ref()` mentions to `EventBuilderExt` / `event_builder()` in `specs/011-simple-groups-and-nip51-correctness/spec.md` and `specs/011-simple-groups-and-nip51-correctness/research.md`

**Checkpoint**: Design documents match current workspace API names.

---

## Phase 2: User Story 1 — Toggle `private`/`public` and `closed`/`open` Cleanly in `SimpleGroupMetadataEdit` (Priority: P1) 🎯 MVP

**Goal**: Make `SimpleGroupMetadataEdit::private` and `::closed` emit explicit opposing markers (`["public"]`, `["open"]`) on `false` and strip both positive and opposing tags on every toggle without disturbing `restricted`, `hidden`, `livekit`, or `create_group`.

**Independent Test**: Construct kind-39000 metadata carrying `["private"]`, `["public"]`, `["closed"]`, and `["open"]`; run all transitions on both `Some(&metadata)` and `None` and verify exact kind-9002 tags.

### Implementation & Tests for User Story 1

- [X] T002 [US1] Add private `toggle` helper and route `SimpleGroupMetadataEdit::private` (`"private"`/`"public"`) and `SimpleGroupMetadataEdit::closed` (`"closed"`/`"open"`) through it in `crates/fava-simple-groups/src/metadata.rs` per `data-model.md` (`SimpleGroupMetadataEdit` Flag Transitions), leaving `restricted`, `hidden`, `livekit`, and `create_group` unchanged
- [X] T003 [US1] Update `metadata_edit_keeps_unknown_malformed_and_ordered_children_rows` and add unit tests covering `.private(false)`, `.private(true)` over `["public"]`, `.closed(false)` over `["closed"]`, `.closed(true)` over `["open"]`, and `edit_metadata(None).private(false).closed(false)` in `crates/fava-simple-groups/src/tests.rs`

**Checkpoint**: User Story 1 passes `cargo test -p fava-simple-groups metadata`.

---

## Phase 3: User Story 2 — Correct NIP-51 Tag Matching and Canonical Relay URL Matching in Lists (Priority: P1)

**Goal**: Fix `fava-nip51::matches` for single-letter differing relay hints and malformed shorter multi-letter rows, expose predicate-matching helpers on `fava_nip51::List`, and apply canonical `RelayUrl` matching and emission in `fava-simple-groups::List`.

**Independent Test**: Run pure unit tests in `fava-nip51` and `fava-simple-groups` covering single-letter differing hints, malformed 2-cell `["group", "pizza"]`, bare 1-cell tags, trailing-slash and uppercase-host relay URLs, and both public and encrypted sections.

### Implementation & Tests for User Story 2

- [X] T004 [US2] Update `matches(item: &Tag, tag: &Tag)` (length `<= 1` exact, single-letter `[..2]`, multi-letter one-way `starts_with`) and add `add_item_matching`, `remove_items_matching`, `add_private_item_matching`, `remove_private_items_matching` (delegating `add_item`/`remove_item`/`add_private_item`/`remove_private_item` to them) in `crates/fava-nip51/src/lib.rs` per `data-model.md` (`fava-nip51::List` Matching Rule and Added Predicate Methods)
- [X] T005 [US2] Add unit tests for differing relay hints (`e`/`p`/`a`, public and private), malformed 2-cell `["group", "pizza"]` non-matching, bare 1-cell tags, predicate helpers, and `UNKNOWN_PRIVATE_ITEMS` refusal on predicate private helpers in `crates/fava-nip51/src/tests.rs`
- [X] T006 [US2] Add `canonical_relay`, `matches_group_row`, and `matches_relay_row`, update `group_tag` and `relay_tag` to emit `canonical_relay(relay)`, and route `add_group`, `remove_group`, `add_private_group`, `remove_private_group`, `add_relay`, `remove_relay`, `add_private_relay`, and `remove_private_relay` through `fava_nip51::List`'s `*_matching` helpers in `crates/fava-simple-groups/src/list.rs` per `data-model.md` (`fava-simple-groups::List` Canonical Row Matching & Emission)
- [X] T007 [US2] Add unit tests for trailing-slash, uppercase-host, non-root path preservation, and malformed 2-cell `["group", "pizza"]` handling across public and private `group` and `r` edits in `crates/fava-simple-groups/src/tests.rs`

**Checkpoint**: User Story 2 passes `cargo test -p fava-nip51` and `cargo test -p fava-simple-groups list`.

---

## Phase 4: User Story 3 — Distinguish Unknown Private Items from Empty Private Items in `fava-simple-groups::List` (Priority: P1)

**Goal**: Preserve `Option` for unknown private items in `fava-simple-groups::List` by reading public rows from `groups()`/`relays()` and encrypted rows from `private_groups()`/`private_relays()` returning `Option<Vec<...>>`, updating in-repo tests, BDD steps, and REPL bindings/showcases in the same change.

**Independent Test**: Verify `groups()`, `private_groups()`, `relays()`, and `private_relays()` across `List::new()`, undecrypted empty content, undecrypted ciphertext (`None`), decrypted valid JSON array (`Some(...)`), and decrypted non-array plaintext (`None`), plus REPL management showcase script.

### Implementation & Tests for User Story 3

- [X] T008 [US3] Remove `List::rows()`, update `groups(&self) -> Vec<SimpleGroup>` and `relays(&self) -> Vec<RelayUrl>` to read public `self.0.tags()` only, and add `private_groups(&self) -> Option<Vec<SimpleGroup>>` and `private_relays(&self) -> Option<Vec<RelayUrl>>` mapping `self.0.private_items()` in `crates/fava-simple-groups/src/list.rs` per `data-model.md` (`fava-simple-groups::List` Read Accessors)
- [X] T009 [P] [US3] Update `private_list_edits_use_the_shared_encryption_path_and_preserve_unknown_rows` and add unit tests covering all five private-visibility states in `crates/fava-simple-groups/src/tests.rs`, and update `decrypted_list_exposes` in `crates/fava-simple-groups/tests/bdd.rs` to check `private_groups()`/`private_relays()`
- [X] T010 [P] [US3] Expose `private_groups()` and `private_relays()` (returning `Value::Null` for `None`) and update `groups()`/`relays()` docstrings on the REPL `List` binding in `examples/fava-repl/modules/fava_simple_groups/lists.rs`
- [X] T011 [US3] Update `examples/fava-repl/showcase/simple-groups-management/simple-groups-management.fava` (asserting public vs private accessors including `$public_only.private_groups() == null` and `$public_only.private_relays() == null`) and `examples/fava-repl/modules/fava_simple_groups/README.md`

**Checkpoint**: User Story 3 passes `cargo test -p fava-simple-groups`, `cargo check -p fava-repl`, and `tools/bazelw test //examples/fava-repl:fava_simple_groups_scripts`.

---

## Phase 5: User Story 4 — Push `#p` Filters Down to Group Hosts and Ignore Empty Admin Roles (Priority: P2)

**Goal**: Push `#p` filtering to the wire in `simple_groups_admined_by` and `simple_groups_membered_by` while preserving outer discovery-context binding reuse and client-side semijoin filtering, and strip empty `""` role strings in `SimpleGroup::admins`.

**Independent Test**: Inspect `transport.reqs()` in mock-transport composition tests to confirm every host `REQ` carries `#p`, zero host `REQ`s fire while `people` is empty, `follows` stays on discovery relays, and unrelated `p` tags remain excluded; verify admin role decoding strips empty `""` cells.

### Implementation & Tests for User Story 4

- [X] T012 [P] [US4] Add `+ Clone` bound to `people: impl Values<PublicKey> + Clone` on `simple_groups_admined_by` and `simple_groups_membered_by`, push `Filter::new().kinds(kind).pubkeys(people)` into `state_groups_on`, and retain `.intersect_by(people, |(person, _)| *person)` in `crates/fava-simple-groups/src/composition.rs` per `data-model.md` (Composition Signatures), updating signature docstrings in `examples/fava-repl/modules/fava_simple_groups/queries.rs`
- [X] T013 [P] [US4] Filter empty `""` strings out of `SimpleGroupAdmin.roles` in `admins(event: &Event)` in `crates/fava-simple-groups/src/reads.rs` per `data-model.md` (`SimpleGroupAdmin.roles` Admin Role Filtering)
- [X] T014 [P] [US4] Add composition assertions in `crates/fava-simple-groups/src/tests/composition.rs` proving every host `REQ` carries `#p` matching live `people`, zero host `REQ`s fire while `people` is empty, `follows` remains bound to outer discovery relays, and unrelated `p` entries stay excluded
- [X] T015 [P] [US4] Add admin role decoding unit test in `crates/fava-simple-groups/src/tests/reads.rs` verifying `["p", hex, ""]` -> `[]` and `["p", hex, "", "moderator", ""]` -> `["moderator"]`

**Checkpoint**: User Story 4 passes `cargo test -p fava-simple-groups`.

---

## Phase 6: Polish & Cross-Cutting Concerns

**Purpose**: Reconcile product specs, crate READMEs, and notes with the implemented behavior and run full Cargo + Bazel verification.

- [X] T016 [P] Reconcile `docs/specs/nip51.md` (A2/A3 matching rule and predicate helpers), `docs/specs/protocols.md` (A17/A18/A19 and `fava-simple-groups` Design for flag toggles, canonical `List` public/private accessors, `#p` wire pushdown, and empty admin roles), `docs/notes/simple-group-composition.md` (note `#p` wire pushdown implemented), and `specs/crates/fava-simple-groups/spec.md` (update Known Gaps 1–5)
- [X] T017 [P] Update `crates/fava-nip51/README.md` (matching rule and predicate helpers) and `crates/fava-simple-groups/README.md` (flag toggles and `groups()`/`private_groups()`/`relays()`/`private_relays()` examples)
- [X] T018 Run full verification: `cargo test -p fava-nip51 -p fava-simple-groups -p fava-follows -p fava-blossom`, `cargo check -p fava-repl --all-targets`, and `tools/bazelw test //crates/fava-nip51/... //crates/fava-simple-groups/... //crates/fava-follows/... //crates/fava-blossom/... //examples/fava-repl:tests //examples/fava-repl:fava_simple_groups_scripts`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: No dependencies — already complete.
- **Phase 2 (US1 — Metadata flags)**: Independent; touches `metadata.rs` and `tests.rs`.
- **Phase 3 (US2 — NIP-51 & canonical relay matching)**: `fava-nip51` (`T004`–`T005`) precedes `fava-simple-groups/src/list.rs` (`T006`–`T007`).
- **Phase 4 (US3 — Public vs `Option` private list accessors)**: Touches `crates/fava-simple-groups/src/list.rs` sequentially after `T006`, then `tests.rs`, `tests/bdd.rs`, and `examples/fava-repl/...`.
- **Phase 5 (US4 — `#p` pushdown & empty admin roles)**: Completely independent of US1–US3 (`composition.rs`, `reads.rs`, `tests/composition.rs`, `tests/reads.rs`, `queries.rs`).
- **Phase 6 (Polish)**: Depends on Phases 2–5.

### Parallel Opportunities

- US1 (`metadata.rs`), US2 `fava-nip51` (`lib.rs`/`tests.rs`), and US4 (`composition.rs`/`reads.rs`) touch disjoint files and can be implemented in parallel.
- Within US4, `T012`, `T013`, `T014`, and `T015` touch disjoint files and can execute in parallel.
- Within Phase 6, `T016` and `T017` touch disjoint documentation files and can execute in parallel before `T018`.

## Implementation Strategy

- Execute Phases 2–5 in order, verifying each crate and story with Cargo tests, then complete Phase 6 docs reconciliation and full Cargo + Bazel test suite runs.
