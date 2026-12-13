# Tasks: NIP-29 Relay Support (`fava-relay-nip29`)

**Input**: Design documents from `/specs/024-fava-relay-nip29/`
**Prerequisites**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/relay-server-hook.md](contracts/relay-server-hook.md), [contracts/fava-relay-nip29.md](contracts/fava-relay-nip29.md), [quickstart.md](quickstart.md)

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (`US1`, `US2`, `US3`, `US4`)
- Include exact file paths in descriptions.

---

## Phase 1: Setup & Workspace Scaffolding

**Purpose**: Wire the new `crates/fava-relay-nip29` crate into the Cargo and Bazel workspace with zero `Cargo.lock` changes and zero client dependencies in `[dependencies]`.

- [X] T001 Add `crates/fava-relay-nip29` to workspace `members` and `fava-relay-nip29` to `[workspace.dependencies]` in `Cargo.toml` (no new third-party crates, zero `Cargo.lock` changes).
- [X] T002 Create `crates/fava-relay-nip29/Cargo.toml` with `[dependencies]` (`fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-event-builder`, `fava-signer`, `async-trait`, `tokio`; no `thiserror`, zero client crates) and `[dev-dependencies]` (`fava-signer-local`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-simple-groups`, `fava`, `fava-publications-store-memory`, `fava-relay`, `fava-relay-pools`, `fava-transport-websocket`, `fava-test-support`, `cucumber`, `futures-util`, `tokio-tungstenite`, `serde_json`, `reqwest`, `tempfile`).
- [X] T003 [P] Create `crates/fava-relay-nip29/BUILD.bazel` defining `rust_library`, `rust_doc_test`, unit `rust_test`, and Cucumber `bdd` test target matching `crates/fava-relay-server/BUILD.bazel` conventions.

---

## Phase 2: Foundational — `fava-relay-server` Protocol-Agnostic Hook (`FR-001`–`FR-004`)

**Purpose**: Extend `fava-relay-server` with serialized stored `on_write`, deferred-commit `prepare_stored_event`, fallible `RelayPolicy::on_stored -> Result<WriteEffects, String>`, `WriteEffects`, and `RelayPolicy::supported_nips`.

**Checkpoint**: `cargo test -p fava-relay-server` and `cargo test -p fava-relay-server --test bdd` pass with zero NIP-29 symbols or new dependencies.

- [X] T004 Add `WriteEffects { pub emit: Vec<Event>, pub delete_ids: Vec<EventId>, pub mark_deleted: Vec<DeletionTarget> }` (`Default`), default-no-op `async fn on_stored(&self, _ctx: &ConnectionContext, _event: &Event) -> Result<WriteEffects, String>` (default `Ok(WriteEffects::default())`), and `fn supported_nips(&self) -> &[u16] { &[] }` to `crates/fava-relay-server/src/policy.rs`, and re-export `WriteEffects` from `crates/fava-relay-server/src/lib.rs`.
- [X] T005 Update `pub(crate) fn finalize(mut self, auth_enabled: bool, extra_nips: &[u16]) -> Self` in `crates/fava-relay-server/src/info.rs` and wire `self.policy.supported_nips()` in `RelayServerBuilder::build()` in `crates/fava-relay-server/src/lib.rs`.
- [X] T006 Refactor stored `EVENT` admission in `crates/fava-relay-server/src/session.rs` per `contracts/relay-server-hook.md`:
  - Keep ephemeral `on_write` outside `admission.lock()`.
  - Under `ServerState::admission.lock().await`: run `on_write` -> evaluate lifecycle gate via `prepare_stored_event` (without writing yet) -> if `Stored`, run `on_stored(&ctx, &event).await` -> on `Err(msg)`, skip commit & broadcast and reply `OK false msg` -> on `Ok(effects)`, commit trigger `EventChange`, resolve `effects.mark_deleted` + merge `effects.delete_ids` inside `spawn_blocking` and write to `store`, broadcast trigger event, then verify (`VerifyTrust::Untrusted`, rejecting kind `22242`), admit (bypassing `on_write`), and broadcast each `effects.emit` event.
- [X] T007 Add unit and Cucumber BDD scenarios in `crates/fava-relay-server/tests/features/policies.feature` and `crates/fava-relay-server/tests/bdd.rs` proving: serialized concurrent `on_write`, fallible `on_stored` aborting commit & broadcast on `Err(msg)`, `WriteEffects` (`emit`, `delete_ids`, `mark_deleted`), and `supported_nips` merging into NIP-11. Verify with `cargo test -p fava-relay-server`.

---

## Phase 3: User Story 1 (P1) — `fava-relay-nip29` Core Types, Builder & Single Canonical `relay_server()` (`FR-005`–`FR-008`)

**Goal**: Provide the typed NIP-29 domain model, manual `Nip29Error` (no `thiserror`), `Nip29Relay::builder(store, signer)`, read-only inspection (`group`, `groups`, `is_member`, `member_roles`, `relay_pubkey`), and single canonical `relay_server(&self) -> RelayServerBuilder` advertising NIP-29 in NIP-11.

**Independent Test**: Build `Nip29Relay`, wire via `nip29.relay_server().info(info)`, query NIP-11 over HTTP (`reqwest`) confirming `29` in `supported_nips`, verify clone state sharing, and validate builder config errors.

- [X] T008 [P] [US1] Implement `crates/fava-relay-nip29/src/types.rs`: `RoleDefinition`, `GroupMetadata`, `PinTarget`, `GroupSnapshot` (with `is_member`, `member_roles`, and expiry-filtered `active_invites`), `PreviousTagPolicy` (`Ignore`, `VerifyKnown`, `Require`), and `Nip29Error` with manual `Display`, `std::error::Error`, and `From<CacheError>`.
- [X] T009 [P] [US1] Implement `crates/fava-relay-nip29/src/actions.rs`: `PutUserTarget`, exhaustive `Nip29Action`, `ActionContext<'a>` (including `pub event: &'a Event`), `ActionAuthorizer` trait with blanket impl for `F: Fn(&ActionContext<'_>) -> WriteDecision + Send + Sync + 'static`, `DefaultAuthorizer`, and strict tag parsing for all 10 management kinds (`9000`–`9022`):
  - `9002`: strip `d`, `h`, `previous`, `public`, `open`, `expiration` from `extra_tags`; 1-element `["supported_kinds"]` -> `Some(vec![])`; reject non-`u16` `supported_kinds` items and contradictory `private`/`public` or `closed`/`open` pairs (`invalid:`); ignore valueless scalar tags (`["picture"]`, etc.).
  - `9009`: reject malformed `expiration` tags and multiple distinct `code` tags (`invalid:`).
  - `9010`: read `tag.content()` (index 1) so relay hints in index 2 work.
- [X] T010 [US1] Implement `crates/fava-relay-nip29/src/lib.rs`: kind constants (`9000`–`9022`, `39000`–`39005`), `Nip29Relay`, `Nip29RelayBuilder` (`.default_roles`, `.creator_roles`, `.authorizer`, `.allow_action`, `.previous_tag_policy`, `.delete_group_events_on_delete`, `.build`), config validation, read-only inspection (`relay_pubkey`, `group`, `groups`, `is_member`, `member_roles`), and single canonical `pub fn relay_server(&self) -> RelayServerBuilder` (no `configure` method).

---

## Phase 4: User Story 2 (P1) — Group Lifecycle, Monotonic State Emission, `9005`/`9008` Deletions & Restart Recovery (`FR-006`, `FR-009`, `FR-010`)

**Goal**: Implement `Nip29State`, monotonic `39000`–`39005` event builders/decoders, startup state reconstruction from `store` (with `.limit(usize::MAX)`), `9005` group-scoped deletion + pin pruning + invite revocation, `9008` safe/private group deletion, and `9007` recreate watermark handling.

**Independent Test**: Drive all 10 management kinds (`9000`–`9022`), same-second mutations, concurrent `9007`/`9000`/`9001` writes, `9005` cross-group isolation, `9008` delete + recreate, and SQLite restart recovery (`fava-event-store-sqlite` + `tempfile`).

- [X] T011 [US2] Implement `crates/fava-relay-nip29/src/state.rs`: `Nip29State`, `GroupState`, `InviteEntry`, `retired_watermarks`, `known_prefixes`, monotonic `next_timestamp` (`max(now, last_emitted_at + 1)`), `39000`–`39005` canonical tag builders and decoders, `GroupSnapshot` projection filtering expired invites on `active_invites`, and startup reconstruction from `store` querying `39000..=39005` and `9009` with `.limit(usize::MAX)` (plus `#h` prefix seeding when `previous_tag_policy != Ignore`).
- [X] T012 [US2] Implement `Nip29Relay::on_stored` in `crates/fava-relay-nip29/src/policy.rs`:
  - Clean no-op (`Ok(WriteEffects::default())`) on non-`#h` events.
  - Never hold `std::sync::RwLock` across `.await` (`signer.signature(...).await`) and wrap all `EventCache` calls in `tokio::task::spawn_blocking`.
  - `9007` (`CreateGroup`): raise `last_emitted_at` above `max(retired_watermark, store.latest.created_at, store.latest.deleted_before).saturating_add(1)` across `39000..=39005`, sign & emit `39000`, `39001`, `39002`, `39003`.
  - `9008` (`DeleteGroup`): remove `GroupState`, save `retired_watermarks`, delete `39000..=39005` via `delete_ids` only, always delete + `mark_deleted` all `9009` invites for `group_id`, and if `private || hidden || delete_group_events_on_delete`, delete + `mark_deleted` all `#h = group_id` events except `event.id` (querying with `.limit(usize::MAX)`).
  - `9000`/`9001`/`9002`/`9005`/`9009`/`9010`/`9021`/`9022`: mutate in-memory state only after signing succeeds; on `9005`, delete + `mark_deleted` targets, revoke matching `9009` invites, and prune deleted pins + emit `39005`; return `Err("error: ...")` if signing or storage lookup fails so `fava-relay-server` aborts commit.
- [X] T013 [US2] Add unit tests and `crates/fava-relay-nip29/tests/features/lifecycle.feature` (+ step definitions in `crates/fava-relay-nip29/tests/bdd.rs`) covering all 10 management kinds, client `39000`–`39005` rejection, NIP-09 kind `5` rejection, same-second monotonic timestamps, `9005` cross-group isolation + pin pruning + invite revocation, `9008` delete (including `9009` + `private`/`hidden` `#h` cleanup keeping `event.id` for idempotent retry) + `9007` recreate, `9010` relay hints, and SQLite restart recovery.

---

## Phase 5: User Story 3 (P1) — Distinct Access Flags, Zero Existence Oracles, `supported_kinds` & `previous` Tags (`FR-010`)

**Goal**: Implement `on_write`, `on_req`, and `can_read_event` with zero `hidden`/`private` existence oracles, kind `5` rejection, distinct flag enforcement, `supported_kinds`, and `PreviousTagPolicy` (`Ignore`, `VerifyKnown`, `Require`).

**Independent Test**: Toggle `private`, `restricted`, `hidden`, and `closed` independently over authenticated and unauthenticated sessions, verify zero existence leaks on `on_req`, `can_read_event`, and `on_write`, and test `supported_kinds` and all `PreviousTagPolicy` modes (including multi-`h` events).

- [X] T014 [US3] Implement `on_write`, `on_req`, `can_read_event`, and `supported_nips` (`&[29]`) in `crates/fava-relay-nip29/src/policy.rs`:
  - `on_write`: reject client `39000..=39005` (`restricted:`), reject NIP-09 kind `5` (`"restricted: use kind 9005 to delete group events"`), validate `h` tag(s), check exact-ID duplicate in `store` via `spawn_blocking` (returning `Accept` so `prepare_stored_event` replies `OK true "duplicate: ..."`), run authorization (`authorizer`, `restricted`, `closed`) BEFORE `previous`, `roles`, `supported_kinds`, and `9005` target lookups, return uniform `"restricted: ..."` errors for `hidden` and non-existent groups, enforce `supported_kinds` on ordinary `#h` events, and enforce `PreviousTagPolicy` (reject empty `["previous"]` tags; multi-`h` checks each prefix against >=1 tagged group and for `Require`, each non-empty tagged group needs >=1 matching prefix).
  - `on_req`: NEVER fast-fail for `hidden` groups; fast-fail unambiguous `#h` queries only when every target is `private && !hidden` and unreadable (`auth-required:` if challenge issued & unauth, else `restricted:`).
  - `can_read_event`: fail closed (`false`) for any `#h` event whose group is absent from `Nip29State`; gate `39000..=39005` by `hidden` (members only); gate `9009` to current authenticated admins only (not ex-admin authors); gate `#h` events to members if `private` or if `hidden && is_management_kind`.
- [X] T015 [US3] Add `crates/fava-relay-nip29/tests/features/access_flags.feature` and step definitions in `crates/fava-relay-nip29/tests/bdd.rs` covering distinct `private`/`restricted`/`hidden`/`closed`, zero existence oracles (`on_req`, `can_read_event`, `on_write`, `9008` live broadcast fail-closed, ex-admin `9009` denial), `9002` validation edge cases, `9009` expiration/duplicate-code validation, `supported_kinds` (`None`, `Some([])`, `Some([9])`), and `PreviousTagPolicy` (`Ignore`, `VerifyKnown`, `Require`, empty `["previous"]`, multi-`h`).

---

## Phase 6: User Story 4 (P2) — Custom Authorizers, Concurrency Serialization & `fava-simple-groups` / `tts29` Interop (`SC-002`, `SC-003`)

**Goal**: Prove custom roles/authorizers (trait, closure impl, `.allow_action`), serialized concurrent mutations, and real loopback WebSocket interoperability with `fava` + `fava-simple-groups` + `tts29` bootstrap/publish flows.

**Independent Test**: Run custom authorizer, concurrency race, and `fava` + `fava-simple-groups` loopback WebSocket BDD scenarios.

- [X] T016 [US4] Add `crates/fava-relay-nip29/tests/features/authorization.feature` and step definitions in `crates/fava-relay-nip29/tests/bdd.rs` covering custom `.default_roles`, `.creator_roles`, custom `ActionAuthorizer`, closure `Fn(&ActionContext<'_>) -> WriteDecision` inspecting `ctx.event`, `.allow_action`, concurrent `9007` races, and concurrent `9001` vs `9000`/`9002` races.
- [X] T017 [US4] Add `crates/fava-relay-nip29/tests/features/client_interop.feature` and step definitions in `crates/fava-relay-nip29/tests/bdd.rs` using `fava` + `fava-simple-groups` + `WebSocketTransport` over loopback TCP for the full `tts29` bootstrap/publish flow (`9007`, same-second `9000` owner promotion + member auth, `group.metadata`/`admins`/`members` reads, kind `9` `group.publish` & `group.content_subscribe`, NIP-11 `supported_nips` check via `reqwest`).

---

## Phase 7: Documentation & Full Workspace Verification (`SC-001`–`SC-004`)

**Purpose**: Document the new crate and updated specs, verify dependency hygiene, and run Cargo + Bazel test suites.

- [X] T018 [P] Write `crates/fava-relay-nip29/README.md` (with Quickstart doc test using `nip29.relay_server()` and proactive NIP-42 note for `hidden` groups) and update `crates/fava-relay-server/README.md` for `WriteEffects`, fallible `on_stored`, and `supported_nips`.
- [X] T019 [P] Create `specs/crates/fava-relay-nip29/spec.md`, update `specs/crates/fava-relay-server/spec.md`, create `docs/specs/relay-nip29.md`, and index it in `docs/specs/README.md`.
- [X] T020 Run full verification per `specs/024-fava-relay-nip29/quickstart.md`:
  - `cargo test -p fava-relay-server` and `cargo test -p fava-relay-server --test bdd`
  - `cargo test -p fava-relay-nip29` and `cargo test -p fava-relay-nip29 --test bdd`
  - `tools/bazelw test //crates/fava-relay-server/... //crates/fava-relay-nip29/... //crates/fava-simple-groups/...`
  - `tools/bazelw test //crates/...`
  - `tools/bazelw build --//:uniffi //crates/...`
  - Confirm `git diff Cargo.lock` is empty and `crates/fava-relay-nip29/Cargo.toml` `[dependencies]` contains zero client crates.

---

## Dependencies & Execution Order

- **Phase 1 (Setup)**: T001–T003 first; T003 can run in parallel with T002.
- **Phase 2 (`fava-relay-server`)**: T004 -> T005/T006 -> T007. Must finish before `fava-relay-nip29` compiles against the new `RelayPolicy` signature.
- **Phase 3 (US1 Core Types & Builder)**: T008 and T009 in parallel -> T010.
- **Phase 4 (US2 Lifecycle & State)**: T011 -> T012 -> T013.
- **Phase 5 (US3 Access Flags & Oracles)**: T014 (depends on T011–T012) -> T015.
- **Phase 6 (US4 Authorization & Interop)**: T016 and T017 (depend on T012 and T014).
- **Phase 7 (Docs & Verification)**: T018 and T019 in parallel -> T020 final verification.
