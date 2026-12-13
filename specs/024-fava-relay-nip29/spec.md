# Feature Specification: NIP-29 Relay Support (`fava-relay-nip29`)

**Feature Branch**: `024-fava-relay-nip29`

**Created**: 2026-12-13

**Status**: Draft

**Input**: Extend `fava-relay-server` with a minimal, protocol-agnostic post-storage hook and serialized write-policy gate, and introduce a new Rust-only `fava-relay-nip29` crate implementing Khatru/`relay29`-style NIP-29 relay-based groups interoperable with `fava-simple-groups` and `tts29`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Assemble and Run a NIP-29 Group Relay in Rust (Priority: P1)

A relay developer creates a NIP-29 relay over any `fava-event-store` cache and `fava-signer` identity using `Nip29Relay::builder(store, signer)`, builds a `RelayServerBuilder` via the single canonical `relay_server(&self)` entry point (preventing split-store misconfiguration), and starts serving WebSocket + NIP-11 connections without writing NIP-29 tag parsers, state-event signing, concurrency locks, or client-stack wiring. NIP-11 metadata automatically advertises NIP-29 support, and existing `fava-relay-server` callers remain unaffected.

**Why this priority**: Composing a working NIP-29 relay cleanly over `fava-relay-server` with zero client dependencies is the core crate boundary and entry-point requirement.

**Independent Test**: Build a `Nip29Relay` backed by `fava-event-store-memory` (unbounded) and `fava-signer-local`, wire it through `relay_server()`, inspect NIP-11 `supported_nips`, inspect read-only group snapshots (`group`, `groups`, `is_member`, `member_roles`, `relay_pubkey`), and confirm `fava-relay-server` has zero NIP-29 awareness or client dependencies.

**Acceptance Scenarios**:

1. **Given** a `fava-event-store` instance and a `fava-signer` identity, **When** a developer constructs `Nip29Relay::builder(store, signer).build()` and wires it with `nip29.relay_server().info(info)`, **Then** the server uses the same `store` instance, responds to NIP-11 HTTP requests with `29` included in `supported_nips` alongside default NIPs, and `fava-relay-server` compiles with zero NIP-29 types or signer/client dependencies.
2. **Given** a running `Nip29Relay`, **When** a caller clones it or calls `group`, `groups`, `is_member`, `member_roles`, or `relay_pubkey`, **Then** all clones share the same live relay state cheaply and reflect group mutations immediately without extra storage queries.

---

### User Story 2 - Enforce Full NIP-29 Group Lifecycle, Management Actions, and State Persistence (Priority: P1)

Group creators, admins, moderators, and members publish NIP-29 management requests (kinds `9000`, `9001`, `9002`, `9005`, `9007`, `9008`, `9009`, `9010`, `9021`, `9022`) and ordinary group events (`#h`). The relay enforces serialized check-then-commit admission so concurrent mutations never race, mints relay-signed addressable state events (`39000`–`39003`, `39005`) with strictly monotonic `created_at`, rejects client-authored `39000`–`39005` events, supports `9005` targeted event deletion and `9008` group deletion, and reconstructs full group + invite state from `store` on restart.

**Why this priority**: Correct group lifecycle transitions, monotonic state events, atomic write serialization, and restart recovery are the foundation of NIP-29 relay behavior.

**Independent Test**: Drive all ten management kinds (`9000`–`9022`) over loopback WebSocket using `fava-simple-groups` and `tts29`-style workflows (including concurrent `9007` create-group races, same-second `9007` + `9000` mutations, `9005` cross-group isolation, `9008` delete + recreate, and restart recovery from a persisted store).

**Acceptance Scenarios**:

1. **Given** a running `Nip29Relay`, **When** an author submits `9007` (`create-group`) for group `"pizza"`, **Then** the relay creates the group with the author assigned `creator_roles` (default `["admin"]`), mints and broadcasts relay-signed `39000`, `39001`, `39002`, and `39003` events, and rejects a concurrent or duplicate `9007` from another event for `"pizza"` with `OK false` without overwriting the first creator.
2. **Given** an existing group where multiple mutations occur within the same wall-clock second (`9007` followed immediately by `9000`, `9002`, `9001`, `9010`, `9021`, or `9022`), **When** the relay emits updated `39000`–`39005` state events, **Then** each emitted event has `created_at` strictly greater than the group's previous emitted timestamp (`max(now, group.last_emitted_at + 1)`), guaranteeing newer versions supersede older ones in both relay storage and connected clients.
3. **Given** a client attempting to publish a `39000`–`39005` event directly (even with matching `d` tag), **When** submitted via `EVENT`, **Then** the relay rejects it with `OK false` (`restricted:`), does not store or broadcast it, and keeps its relay-signed state intact.
4. **Given** an admin submitting `9005` (`delete-event`) for a message inside group `"pizza"`, **When** accepted, **Then** the targeted event is hard-deleted from storage and marked deleted against re-submission (and removed from `39005` pins if pinned); when `9005` targets an event belonging to a different group or a `39000`–`39005` state event, the relay rejects `9005` with `OK false`.
5. **Given** an admin submitting `9008` (`delete-group`), **When** accepted, **Then** the group is removed from active state, its `39000`–`39005` state events are hard-deleted via `delete_ids` only, all its `9009` invites are always deleted and marked deleted, and if `private || hidden || delete_group_events_on_delete`, all `#h = group_id` events except the `9008` trigger itself (`event.id`) are deleted and marked deleted (preserving idempotent `9008` retries and preventing replay resurrection or deleted `private`/`hidden` history leaks); subsequently recreating the same group ID via `9007` succeeds with new state events strictly superseding any prior coordinates.
6. **Given** a persisted store containing relay-signed `39000`–`39005` state events and `9009` invite events, **When** a new `Nip29Relay` is built against that store after restart, **Then** all active groups, metadata, roles, members, admin roles, pins, monotonic timestamp watermarks, and non-expired invites are restored cleanly.

---

### User Story 3 - Enforce Distinct Access Flags (`private`, `restricted`, `hidden`, `closed`), `supported_kinds`, and `previous` Tags (Priority: P1)

Relay operators configure groups with distinct NIP-29 metadata flags (`private`, `restricted`, `hidden`, `closed`), optional `supported_kinds`, and configurable `previous`-tag checking (`Ignore`, `VerifyKnown`, `Require`), ensuring read privacy, write restriction, metadata secrecy, invite-only admission, kind filtering, and anti-forking work independently without leaking into each other.

**Why this priority**: Distinct enforcement of each NIP-29 flag and anti-fork option is essential for both public-read/restricted-write rooms (`fava-groups`) and private/invite-only rooms (`tts29`).

**Independent Test**: Toggle each flag individually in `9002` edits and verify over authenticated and unauthenticated WebSocket sessions that each flag enforces only its own rule, then verify `supported_kinds` and all three `PreviousTagPolicy` modes.

**Acceptance Scenarios**:

1. **Given** a `private` group (`private: true, hidden: false`), **When** an unauthenticated or non-member peer queries `#h` events or listens live, **Then** unambiguous `#h` `REQ`s fast-fail with `CLOSED` (`auth-required:` when unauthenticated on an auth-enabled relay, `restricted:` otherwise) and `can_read_event` hides `#h` events in mixed queries and live broadcasts while `39000` metadata remains readable; once authenticated via NIP-42 as a group member, both historical and live `#h` events are delivered.
2. **Given** a `hidden` group (`hidden: true, private: false`), **When** a non-member or unauthenticated peer queries `39000`–`39005` or management `#h` events, **Then** `on_req` never fast-fails for `hidden` groups (even if also `private`), `can_read_event` omits `39000`–`39005` and management `#h` events from both backfill and live delivery without returning an error that leaks the group's existence, and `on_write` returns uniform `"restricted: ..."` errors indistinguishable from non-existent groups, while authenticated members receive them.
3. **Given** a `restricted` group, **When** a non-member publishes an ordinary `#h` event (such as kind `9`), **Then** the relay rejects it with `OK false` (`restricted:`), while in an unrestricted group (`restricted: false`), non-members may write ordinary events and join requests (`9021`) remain unaffected by `restricted`.
4. **Given** a `closed` group, **When** an outsider sends `9021` (`join-request`) without a code or with an invalid/expired code, **Then** the relay rejects it with `OK false` (`restricted:`); when an admin creates an invite via `9009` and the outsider sends `9021` carrying that `code` tag, the relay admits the user to `39002`.
5. **Given** a group with `supported_kinds` set (e.g., `[9, 11]` or empty `[]`), **When** a member submits an ordinary event whose kind is absent from `supported_kinds`, **Then** the relay rejects it with `OK false` (`restricted:`), while NIP-29 management kinds (`9000`–`9022`) continue to work normally.
6. **Given** a relay configured with `PreviousTagPolicy::Ignore`, `VerifyKnown`, or `Require`, **When** clients omit `previous` tags or include valid/unknown 8-hex-character prefixes, **Then** `Ignore` accepts all, `VerifyKnown` accepts missing tags and rejects malformed or unknown prefixes, and `Require` requires valid known prefixes once a group has prior events (exempting `9007` group creation).

---

### User Story 4 - Customize Roles and Action Authorization & Interoperate with `fava-simple-groups` and `tts29` (Priority: P2)

A relay developer supplies custom `.default_roles(...)`, `.creator_roles(...)`, and `.authorizer(...)` or `.allow_action(...)` rules over the typed `Nip29Action` and `ActionContext`, while `fava-simple-groups` and `tts29`-style clients execute end-to-end bootstrap, role promotion, metadata editing, membership authorization, and chat flows against the relay over real WebSocket connections.

**Why this priority**: Khatru/`relay29`-style customizability plus proven client interop with `fava2`'s own crates (`fava-simple-groups`, `fava`) confirms the wire shapes and developer ergonomics end to end.

**Independent Test**: Run custom-authorizer scenarios (`DefaultAuthorizer`, custom `ActionAuthorizer`, and closure `.allow_action(...)`) alongside `fava` + `fava-simple-groups` client integration tests performing the full `tts29` bootstrap + publish sequence (`9007`, `9000`, `39000`–`39002`, kind `9` with `#h`).

**Acceptance Scenarios**:

1. **Given** custom `.default_roles(...)`, `.creator_roles(...)`, and `.allow_action(...)` (or `.authorizer(...)`) callbacks inspecting `Nip29Action`, actor roles, and `ConnectionContext`, **When** users submit `9000`–`9022` actions, **Then** the authorizer determines admission cleanly using typed `ActionContext` values and custom rejection reasons.
2. **Given** a running `Nip29Relay` over `fava-relay-server` and a `fava` + `fava-simple-groups` client over `WebSocketTransport`, **When** the client executes the `tts29` bootstrap/publish sequence (`9007` create group, same-second `9000` owner promotion to `["admin"]`, `9000` member authorization with `[]` roles, live `group.metadata`/`admins`/`members` reads, and kind `9` publication via `group.publish`), **Then** every step succeeds, state events carry the relay's `pubkey` and strictly increasing timestamps, and content subscriptions receive the published kind `9` event.

---

### Edge Cases

- **Concurrent conflicting writes & fallible `on_stored`**: Simultaneous `9007` create-group events for the same group ID, or a `9001` admin removal racing with that admin's `9000`/`9002` write, are serialized under `ServerState::admission` so `on_write`, lifecycle gate preparation (`prepare_stored_event`), fallible `on_stored`, commit, and `broadcast` execute atomically in one deterministic order; if `on_stored` returns `Err(msg)`, the trigger event is neither committed nor broadcast and the client receives `OK false msg`.
- **Exact duplicate retries after state transitions**: Re-submitting the exact same `event.id` of an already-stored `9007`, `9008`, `9021`, `9022`, or management event after state changed returns `OK true "duplicate: ..."` without re-running `on_stored` or rejecting the retry as stale.
- **NIP-09 kind `5` rejection**: Client-submitted kind `5` deletion requests are rejected in `Nip29Relay::on_write` with `"restricted: use kind 9005 to delete group events"`.
- **Events without `h` tag**: Client-submitted events carrying no `h` tag (or empty `h` tag) are rejected by `Nip29Relay` (`invalid:`) rather than silently stored outside group scope; management events (`9000`–`9022`) targeting multiple distinct `h` tags are also rejected as invalid. `Nip29Relay::on_stored` is a clean no-op (`Ok(WriteEffects::default())`) on non-`#h` events.
- **Delete and recreate the same group ID**: On `9008`, `39000`–`39005` are deleted via `delete_ids` only, all `9009` invites are deleted and marked deleted, and if `private || hidden || delete_group_events_on_delete`, all `#h` events except `event.id` (the `9008` trigger) are deleted and marked deleted. `can_read_event` fails closed (`false`) for any `#h` event whose group is absent from `Nip29State` (preventing `9008` live broadcast leaks). Recreating the group via `9007` raises `last_emitted_at` above `max(retired_watermark, store.latest.created_at, store.latest.deleted_before).saturating_add(1)` across `39000`–`39005` so newly minted state events supersede prior coordinates even after a relay restart.
- **Revoked or expired `9009` invites**: `9009` invite codes are hidden in `can_read_event` from everyone except current authenticated group admins (not ex-admin authors), reject malformed `expiration` tags and multiple distinct `code` tags (`invalid:`), filter expired invites out of `GroupSnapshot::active_invites`, and are invalidated in memory immediately if revoked via `9005`.
- **Deleted pinned events**: When `9005` deletes an event currently listed in `39005`, that pin is pruned and an updated `39005` event is emitted.
- **Multi-`h` ordinary events**: If an ordinary event carries multiple `h` tags, all named groups must exist and accept the write (`restricted` / `supported_kinds`), `can_read_event` requires membership for every tagged `private` group (and fails closed if any tagged group is absent), and `previous` checking verifies each prefix against at least one tagged group (and for `Require`, each non-empty tagged group needs >=1 matching prefix).
- **No `hidden` / `private` existence oracles**: `on_req` never fast-fails for `hidden` groups (only unambiguous `#h` queries on `private && !hidden` groups); `on_write` runs authorization (`authorizer`, `restricted`, `closed`) before `previous`, `roles`, `supported_kinds`, and `9005` target lookups, returning uniform `"restricted: ..."` errors for `hidden` and non-existent groups.
- **Large groups (>500 events/groups)**: Startup reconstruction of `39000`–`39005`/`9009` and `9008` deletion of `#h` events bypass `EventStore`'s `500`-row default query limit by specifying an explicit unlimited filter limit (`usize::MAX`).
- **Lock safety & blocking I/O**: `Nip29Relay`'s internal `std::sync::RwLock` is never held across `.await` points (including `Signer::signature`), `can_read_event` only reads that `RwLock` synchronously inside `SubscriptionHub::broadcast`, and all `EventCache` calls in `async fn on_write`/`on_stored` are wrapped in `tokio::task::spawn_blocking`.

## Requirements *(mandatory)*

### Functional Requirements

#### `fava-relay-server` Protocol-Agnostic Extension

- **FR-001**: `fava-relay-server` MUST serialize `policy.on_write` for stored (non-ephemeral) events under `ServerState::admission.lock().await` immediately before evaluating the lifecycle gate (`prepare_stored_event`), while keeping ephemeral events outside `admission.lock()`.
- **FR-002**: `fava-relay-server` MUST export `WriteEffects { pub emit: Vec<Event>, pub delete_ids: Vec<EventId>, pub mark_deleted: Vec<DeletionTarget> }` (`#[derive(Debug, Clone, Default, PartialEq, Eq)]`) and add a default-no-op `async fn on_stored(&self, _ctx: &ConnectionContext, _event: &Event) -> Result<WriteEffects, String>` (default `Ok(WriteEffects::default())`) and `fn supported_nips(&self) -> &[u16] { &[] }` to `RelayPolicy`.
- **FR-003**: Under `admission.lock()`, `fava-relay-server` MUST evaluate the lifecycle gate via `prepare_stored_event` without writing yet. Only when `prepare_stored_event` yields `Stored` MUST it: (1) call `policy.on_stored(&ctx, &event).await`; (2) if `Err(msg)`, skip committing the trigger event and skip broadcasting, replying `OK false msg`; (3) if `Ok(effects)`, commit the trigger `EventChange`, apply `effects.delete_ids` + `effects.mark_deleted` (resolving `mark_deleted` via `fava_event_store::resolve_deletions`), broadcast the trigger event via `hub.write().await.broadcast(...)`, and then for each event in `effects.emit`, verify it via `verify_event(..., VerifyTrust::Untrusted)` (rejecting kind `22242`), admit non-ephemeral events, and broadcast accepted events via `hub.write().await.broadcast(...)`.
- **FR-004**: `RelayServerBuilder::build()` MUST pass `self.policy.supported_nips()` into `RelayInfo::finalize` so policy-declared NIPs (such as `29`) are deduplicated and sorted into NIP-11 metadata whenever `RelayInfo` is configured. `fava-relay-server` MUST remain 100% NIP-29-unaware and retain zero signer or client dependencies.

#### `fava-relay-nip29` Crate

- **FR-005**: `crates/fava-relay-nip29` MUST be a Rust-only workspace crate depending only on `fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-event-builder`, `fava-signer`, `async-trait`, and `tokio` (manual `Display`/`Error`/`From<CacheError>`, no `thiserror`, zero `Cargo.lock` changes), with zero client dependencies (`fava`, `fava-simple-groups`, `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-signer-local`, `fava-event-store-memory`, etc.) in `[dependencies]`.
- **FR-006**: `Nip29Relay::builder(store: Arc<dyn EventCache>, signer: Arc<dyn Signer>)` MUST support `.default_roles(...)`, `.creator_roles(...)`, `.authorizer(...)`, `.allow_action(...)`, `.previous_tag_policy(PreviousTagPolicy)`, `.delete_group_events_on_delete(bool)`, and synchronous `.build() -> Result<Nip29Relay, Nip29Error>` reconstructing in-memory group and invite state from persisted relay-signed `39000`–`39005` events and `9009` invite events in `store`.
- **FR-007**: `Nip29Relay` MUST be cheaply `Clone` (`Arc`-backed), implement `RelayPolicy`, provide read-only inspection (`group`, `groups`, `is_member`, `member_roles`, `relay_pubkey`), and provide a single canonical `pub fn relay_server(&self) -> RelayServerBuilder` entry point wired to `self`'s `store` and `.policy(self.clone())` (no `configure` method that could cause split-store misconfiguration), ensuring NIP-11 `supported_nips` includes `29`.
- **FR-008**: `fava-relay-nip29` MUST provide the typed NIP-29 domain model: `RoleDefinition`, `GroupMetadata` (matching `fava-simple-groups`: `name`, `picture`, `banner`, `about`, `private`, `restricted`, `hidden`, `closed`, `livekit`, `supported_kinds`, `parent`, `children`, `extra_tags`), `PinTarget`, `GroupSnapshot` (filtering expired invites on `active_invites`), exhaustive `Nip29Action` (`PutUser`, `RemoveUser`, `EditMetadata`, `DeleteEvent`, `CreateGroup`, `DeleteGroup`, `CreateInvite`, `UpdatePinList`, `JoinRequest`, `LeaveRequest`), `ActionContext` (including `pub event: &'a Event`), `ActionAuthorizer` (with blanket impl for `F: Fn(&ActionContext<'_>) -> WriteDecision + Send + Sync + 'static`), `DefaultAuthorizer`, and `PreviousTagPolicy` (`Ignore` default, `VerifyKnown`, `Require`).
- **FR-009**: On every group state mutation (`9007`, `9000`, `9001`, `9002`, `9005` affecting pins, `9010`, `9021`, `9022`), `Nip29Relay` MUST mint and sign the updated `39000`–`39003`/`39005` event(s) using `signer` with strictly monotonic `created_at` (`max(now, group.last_emitted_at + 1)` — and on `9007` recreate, raising `last_emitted_at` above `max(retired_watermark, store.latest.created_at, store.latest.deleted_before).saturating_add(1)` across `39000`–`39005`).
- **FR-010**: `Nip29Relay` MUST reject all client-authored `39000`–`39005` events, reject NIP-09 kind `5` with `"restricted: use kind 9005 to delete group events"`, enforce all four metadata flags distinctly without existence oracles (`private` gating `#h` reads in `can_read_event` and fast-failing unambiguous `#h` `on_req` only for `private && !hidden` groups with `auth-required:`/`restricted:`; `hidden` gating `39000`–`39005` and management `#h` reads in `can_read_event` and never fast-failing `on_req`; `restricted` gating non-member writes; `closed` requiring valid `9009` invite `code` on `9021`; `can_read_event` failing closed on absent `#h` groups and restricting `9009` to current authenticated admins only; `on_write` checking authorization before `previous`/`roles`/`supported_kinds`/`9005` target lookups with uniform `"restricted: ..."` errors), enforce `supported_kinds` on ordinary `#h` events, execute `9005` group-scoped event deletion, and execute `9008` group removal (deleting `39000`–`39005` via `delete_ids` only, always deleting + marking deleted all `9009` invites, and deleting + marking deleted all `#h` events except `event.id` when `private || hidden || delete_group_events_on_delete`).

### Key Entities *(include if feature involves data)*

- **`WriteEffects` (`fava-relay-server`)**: Returned by `RelayPolicy::on_stored`; carries relay-generated events to verify/admit/broadcast (`emit`), exact event IDs to hard-delete (`delete_ids`), and deletion tombstones (`mark_deleted`).
- **`Nip29Relay` & `Nip29RelayBuilder` (`fava-relay-nip29`)**: Cheaply cloneable `RelayPolicy` owner holding `store`, `signer`, `authorizer`, configuration, and synchronized `RwLock` group registry.
- **`GroupState` / `GroupSnapshot` (`fava-relay-nip29`)**: Per-group state containing `id`, `GroupMetadata`, `Vec<RoleDefinition>`, `members: BTreeMap<PublicKey, Vec<String>>`, ordered `pins: Vec<PinTarget>`, active `9009` invites, `last_emitted_at: Timestamp`, and known event-ID prefixes.
- **`Nip29Action` & `ActionContext` (`fava-relay-nip29`)**: Exhaustive enum of the ten NIP-29 management kinds (`9000`–`9022`) and zero-copy context passed to `ActionAuthorizer`.
- **`PreviousTagPolicy` (`fava-relay-nip29`)**: Controls `previous` tag enforcement (`Ignore`, `VerifyKnown`, `Require`).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `fava-relay-server` unit and Cucumber BDD tests pass with the serialized `on_write` + `on_stored` `WriteEffects` pipeline while maintaining zero NIP-29 dependencies and zero regressions on all existing NIP-01, NIP-11, NIP-42, policy, and slow-peer/bounded-memory scenarios.
- **SC-002**: 100% of NIP-29 unit and BDD conformance scenarios in `fava-relay-nip29` pass, covering all ten management kinds (`9000`–`9022`), all emitted state kinds (`39000`–`39003`, `39005`), client `39000`–`39005` rejection, distinct enforcement of `private`/`restricted`/`hidden`/`closed`, `supported_kinds`, `PreviousTagPolicy` modes, `9005` group isolation, `9008` delete + recreate, monotonic same-second timestamps, concurrent `9007`/`9000`/`9001` serialization, and startup state reconstruction.
- **SC-003**: End-to-end Rust integration tests using `fava` + `fava-simple-groups` over real loopback WebSockets succeed against `Nip29Relay`, including full `tts29` bootstrap/publish flows (`9007`, same-second `9000`, `39000`–`39002`, kind `9` `#h` publication and live delivery).
- **SC-004**: `crates/fava-relay-nip29/Cargo.toml` `[dependencies]` contains zero client crates (`fava`, `fava-simple-groups`, `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-signer-local`, `fava-event-store-memory`), and workspace Cargo + Bazel builds/tests pass with zero regressions.
