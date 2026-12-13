# Phase 0 Research: NIP-29 Relay Support (`fava-relay-nip29`)

**Feature**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [spec.md](spec.md)

Every design decision below reconciles Khatru/`relay29` ergonomics with `fava2`'s ownership boundaries (`docs/specs/boundaries.md`), `fava-relay-server` (`crates/fava-relay-server/`), `fava-simple-groups` (`crates/fava-simple-groups/`), and `tts29` bootstrap/publish expectations.

---

## 1. Extending `fava-relay-server` Without Protocol Leakage

- **Decision**:
  - Keep `fava-relay-server` 100% NIP-29-unaware and signer/client-free.
  - Serialize `policy.on_write` for stored (non-ephemeral) events under `ServerState::admission.lock().await` right before evaluating the lifecycle gate (`prepare_stored_event`, without writing yet); ephemeral events continue running `on_write` without holding `admission`.
  - Add `WriteEffects { pub emit: Vec<Event>, pub delete_ids: Vec<EventId>, pub mark_deleted: Vec<DeletionTarget> }` (`Default`) and default-no-op `async fn on_stored(&self, _ctx: &ConnectionContext, _event: &Event) -> Result<WriteEffects, String>` (default `Ok(WriteEffects::default())`) + `fn supported_nips(&self) -> &[u16] { &[] }` on `RelayPolicy`.
  - Under `admission.lock()`:
    1. Run `policy.on_write(&ctx, &event).await` -> on `Reject(r)`, drop admission and reply `OK false r`.
    2. Evaluate lifecycle gate (`prepare_stored_event`, without writing to `store` yet). If not `Stored`, drop admission and reply `OK outcome.ok_reply()`.
    3. If `Stored`: run `policy.on_stored(&ctx, &event).await`.
    4. If `Err(msg)`: skip commit & broadcast, drop admission, and reply `OK false msg`.
    5. If `Ok(effects)`: commit the prepared trigger `EventChange`, apply `effects.delete_ids` + `effects.mark_deleted` (resolving `mark_deleted` via `fava_event_store::resolve_deletions`), broadcast the admitted trigger event via `hub.write().await.broadcast(...)`, and then for each event in `effects.emit`, check `kind != KIND_AUTH`, verify via `verify_event(..., VerifyTrust::Untrusted)`, admit non-ephemeral events (skipping `policy.on_write`), and if `Stored` (or valid non-expired ephemeral) broadcast via `hub.write().await.broadcast(...)`.
- **Rationale**:
  - **Eliminates check-then-commit races**: Previously in `session.rs`, `on_write` ran before acquiring `admission.lock()`. Two concurrent `9007` events for the same group ID could both see the group absent in `on_write` and both pass into storage; likewise a `9001` admin removal could interleave between another admin's `on_write` check and state mutation. Moving `on_write` under `admission.lock()` makes check + gate + `on_stored` + commit + broadcast one atomic sequence per stored event.
  - **Fallible `on_stored` with deferred commit prevents half-committed state**: If `Nip29Relay::on_stored` fails (e.g., signer error or storage read error while computing effects), deferring the trigger `EventChange` commit until `on_stored` returns `Ok(effects)` guarantees the trigger event is neither persisted nor broadcast and the client receives an honest `OK false msg`.
  - **Enables relay-derived events and targeted deletions generically**: `WriteEffects` lets any stateful policy (`Nip29Relay` or future relays) emit signed derivative events and hard-delete/tombstone targets without bypassing `EventCache` or `SubscriptionHub`.
  - **Zero protocol leakage**: `RelayPolicy::supported_nips()` lets any policy advertise its NIP number in NIP-11 regardless of whether `.info(...)` is configured before or after `.policy(...)`, without `fava-relay-server` knowing NIP-29 exists.
- **Alternatives considered**:
  - *Having `Nip29Relay` mutate `store` and `SubscriptionHub` directly inside `on_write`*: Rejected because `SubscriptionHub` is internal to `fava-relay-server`, and writing to `store` inside `on_write` before the lifecycle gate would break when the trigger event is `Duplicate`, `Expired`, `Deleted`, or `StorageError`.
  - *Infallible `on_stored` after committing the trigger event*: Rejected because a signing or storage error inside `on_stored` would leave the trigger event committed and acknowledged `OK true` while group state and `39000`–`39005` updates were never applied.

---

## 2. Khatru/`relay29` Comparison & Rust Architecture Improvements

- **Decision**: Build `fava-relay-nip29` around persisted relay-signed `39000`–`39005` events emitted via `WriteEffects`, rather than Khatru/`relay29`'s on-the-fly query synthesis.
- **Rationale**:
  - **Why Khatru/`relay29` synthesized on-the-fly**: In Go `relay29`, `39000`–`39003` events were constructed dynamically during `REQ` handling, and startup replayed `9000`–`9022` events from the DB to rebuild group memory. That bypassed standard storage queries, complicated `since`/`until`/`limit` and live subscription pushes when state changed, and forced custom `REQ` interception.
  - **Why persisting `39000`–`39005` in `EventCache` is strictly cleaner in `fava2`**:
    - Standard `EventCache::query` + `SubscriptionHub` serve historical and live `39000`–`39005` subscriptions automatically (including `fava-simple-groups`'s `group.metadata`, `group.admins`, and `group.members` `LatestQuery` streams).
    - Addressable replacement inside `fava-event-model::rules` + `fava-event-store` automatically hard-deletes superseded `39000`–`39005` versions when newer versions arrive.
    - Startup reconstruction queries only the relay's own persisted `39000`–`39005` state events and active `9009` invites (`EventCache::query` with `.limit(usize::MAX)` to bypass the 500-row default), instead of replaying every historical `9000`–`9022` event. This also means `9005` or TTL expiry of old `9000` events never corrupts reconstructed group state.
- **Khatru/`relay29` ergonomic concepts preserved and adapted to Rust**:
  - `DefaultRoles` + `GroupCreatorDefaultRole` -> `.default_roles(...)` (default `admin`, `moderator`) + `.creator_roles(...)` (default `["admin"]`).
  - `state.AllowAction(ctx, group, role, action)` -> `ActionAuthorizer` trait (with blanket impl for `Fn(&ActionContext<'_>) -> WriteDecision`) + `.authorizer(...)` / closure shorthand `.allow_action(...)` receiving `ActionContext` with zero-copy `&GroupSnapshot`, `actor`, `actor_roles`, `actor_is_member`, `&Nip29Action`, `event: &Event`, and `&ConnectionContext`.
  - Single canonical `Nip29Relay::relay_server(&self) -> RelayServerBuilder` (no `configure` method) so a caller can never accidentally attach `Nip29Relay` to a `RelayServerBuilder` backed by a different `EventCache`.
  - Read-only state inspection (`group`, `groups`, `is_member`, `member_roles`, `relay_pubkey`).
- **Alternatives considered**:
  - *Intercepting `REQ`s for `39000`–`39005` and synthesizing responses in memory*: Rejected because `fava-relay-server`'s `RelayPolicy` has no synthetic-response hook, and storing real signed `39000`–`39005` events lets `fava-relay-server`'s existing `FilterIndex`, backfill, `EOSE`, and live fan-out work identically for state and content events.

---

## 3. Monotonic Timestamps, Recreated Groups, and `Arc<dyn Signer>` Signing

- **Decision**:
  - Mint `39000`–`39005` events with `created_at = max(now, group.last_emitted_at + 1)`.
  - On `9007` (`create-group`), raise `last_emitted_at` above `max(retired_watermark, store.latest.created_at, store.latest.deleted_before).saturating_add(1)` across `39000..=39005` for `(relay_pubkey, group_id)` so a deleted-then-recreated group starts strictly above any lingering `coordinates.latest` row or deletion watermark in `fava-event-store` (even across restarts!).
  - On `9008` (`delete-group`), delete `39000..=39005` via `delete_ids` only (never `mark_deleted`), always delete + `mark_deleted` all `9009` invites for `group_id`, and if `private || hidden || delete_group_events_on_delete`, delete + `mark_deleted` all `#h = group_id` events except `event.id` (the `9008` trigger itself, preserving idempotent `9008` retries and preventing replay resurrection of `9007`/`9000`/`9002`/`9009` and deleted `private`/`hidden` history leaks).
  - Sign minted `EventBuilder`s using `draft.finalize(signer.public_key())` followed by `signer.signature(&event).await` because `Signer::sign` has a `where Self: Sized` bound and cannot be called on `Arc<dyn Signer>`.
- **Rationale**:
  - Real `tts29` bootstrap (`daemon/src/group_bootstrap.rs`) submits `9007` (`create_group`) and `9000` (`put_user`) back-to-back within the same second (even with identical client `created_at`). Without monotonic `last_emitted_at + 1`, two `39001` or `39002` events in the same second would tie on `created_at` and use lowest event ID (`EventRank::newer_than`), causing a 50% chance of the relay and client caches rejecting the newer state as `Superseded`!
  - In `SqliteStoreBackend::write` and `MemoryStoreBackend::write`, `change.deletes` removes the `events` row on `9008`, leaving `coordinates.latest` intact. Reading `store.latest` on `9007` prevents `admit_stored_event` from falsely rejecting recreated groups as `Superseded`, and also ensures connected clients accept the recreated group's `39000`–`39005` events.
- **Alternatives considered**:
  - *Changing `fava-event-store` `change.deletes` to clear `coordinates.latest`*: Insufficient on its own because already-connected clients also cache the old `39000`–`39005` rank by `created_at`; monotonic high-water guarantees both relay and client convergence without touching `fava-event-store`.

---

## 4. Lock Ordering and Concurrency Safety

- **Decision**: `Nip29Relay` stores its mutable registry in `Arc<std::sync::RwLock<Nip29State>>`, never holding the lock across any `.await` (including `signer.signature(&event).await`) or calling back into `fava-relay-server`. All `EventCache` calls inside `async fn on_write` and `async fn on_stored` are wrapped in `tokio::task::spawn_blocking`.
- **Rationale**:
  - Inside `fava-relay-server`, `SubscriptionHub::broadcast` holds `hub: tokio::sync::RwLock` write lock and invokes `RelayPolicy::can_read_event` synchronously.
  - Using `std::sync::RwLock` lets `can_read_event` read group visibility flags/membership synchronously without touching async runtimes, and computing unsigned `EventBuilder` snapshots before dropping the lock guard before `signer.signature(...).await` ensures no lock is held across suspension points.
  - Wrapping `EventCache` queries in `tokio::task::spawn_blocking` prevents synchronous SQLite I/O from blocking Tokio worker threads.
  - Because `ServerState::admission` (`tokio::sync::Mutex`) serializes `on_write -> prepare_stored_event -> on_stored -> commit -> broadcast`, no concurrent writer can interleave while `on_stored` awaits `signer.signature`. Group state is committed in memory only after signing succeeds; if signing or storage lookup fails, `on_stored` returns `Err(msg)` and `fava-relay-server` skips committing and broadcasting the trigger event.

---

## 5. Distinct Flag Semantics, Interoperability with `fava-simple-groups`, and Duplicate Retries

- **Decision**:
  - **`private`**: Enforced on `#h` events in `can_read_event` and fast-failed in `on_req` only when every filter in the `REQ` unambiguously targets non-empty `#h` group(s) where every target is an existing `private && !hidden` group the connection cannot read (`"auth-required: ..."` when `ctx.challenge.is_some()` and `ctx.authenticated_pubkeys.is_empty()`; `"restricted: ..."` when already authenticated non-member or when NIP-42 is disabled on the relay). Never fast-fails for `hidden` groups. Does not block reading `39000`–`39005` metadata (`hidden` owns that).
  - **`hidden`**: Enforced in `can_read_event` on `39000`–`39005` (`#d` = `group_id`) AND on management `#h` events (`9000`–`9022`), NOT fast-failed in `on_req`, so unauthorized `REQ`s receive empty history + `EOSE` without revealing that a hidden group exists. Additionally, `can_read_event` fails closed (`false`) for any `#h` event whose group is absent from `Nip29State` (preventing `9008` live broadcast leaks). In `on_write`, authorization (`authorizer`, `restricted`, `closed`) runs BEFORE `previous`, `roles`, `supported_kinds`, and `9005` target lookups, returning uniform `"restricted: ..."` errors for `hidden` and non-existent groups.
  - **`restricted`**: Enforced in `on_write` only on ordinary `#h` events (requiring `group.is_member(&event.pubkey)`), never blocking `9021` join requests or authorized management kinds.
  - **`closed`**: Enforced in `on_write` only on `9021` (`join-request`), requiring a `code` tag matching an active non-expired `9009` invite in `group.invites`; admins can still add members via `9000`.
  - **`supported_kinds`**: Enforced in `on_write` only on ordinary `#h` events (`None` permits all; `Some(vec![])` permits none), never blocking `9000`–`9022` management kinds.
  - **NIP-09 kind `5` rejection**: `Nip29Relay::on_write` rejects kind `5` with `"restricted: use kind 9005 to delete group events"`.
  - **`9002` full-metadata replacement**: Matches `fava-simple-groups::SimpleGroupMetadataEdit` (`edit_metadata` sends the complete tag set, clearing omitted fields/flags and toggling `private`/`public` and `closed`/`open`), preserving `extra_tags` while stripping `d`, `h`, `previous`, `public`, `open`, and `expiration` from `extra_tags`; 1-element `["supported_kinds"]` parses as `Some(vec![])`; rejects non-`u16` `supported_kinds` items and contradictory `private`/`public` or `closed`/`open` pairs (`invalid:`); ignores valueless scalar tags (`["picture"]`, etc.); and emits canonical `39000` tags.
  - **`9009` invite secrecy & revocation**: `can_read_event` restricts `9009` events to current authenticated group admins only (not ex-admin authors); `on_write` rejects malformed `expiration` tags and multiple distinct `code` tags (`invalid:`); `GroupSnapshot::active_invites` filters expired invites; `9005` targeting a `9009` event ID revokes the invite in memory immediately as well as hard-deleting it from `store`.
  - **`9010` pin list**: Reads `tag.content()` (index 1) for `e` and `a` tags so optional relay hints in index 2 work cleanly.
  - **`previous` tags**: Rejects empty `["previous"]` tags (`invalid:`). For multi-`h` ordinary events, each prefix must match at least one tagged group (and for `Require`, each non-empty tagged group needs >=1 matching prefix).
  - **Idempotent duplicate retries & `put_user`**: After rejecting client-authored `39000`–`39005`, kind `5`, and missing/multi-group `h` tags, `on_write` checks whether `event.id` already exists in `store` (via `spawn_blocking` calling `store.query(&[FilterSnapshot::new().id(event.id)], None)`); if stored, returns `WriteDecision::Accept` so `prepare_stored_event` replies `OK true "duplicate: ..."` cleanly (essential when clients retry `9007`/`9008`/`9022` after the state transition already occurred). `9000` (`put-user`) updates roles idempotently, supporting empty roles (`[]` for non-admin members as used by `tts29`). `on_stored` is a clean no-op (`Ok(WriteEffects::default())`) on non-`#h` events.
- **Rationale**: Directly matches `fava-simple-groups` (`crates/fava-simple-groups/src/{lib,metadata,reads}.rs`), `tts29`'s `group_bootstrap.rs` + `fava_publisher.rs`, and `fava-relay`'s NIP-42 `auth-required:` retry loop (`crates/fava-relay/src/auth.rs`).

---

## 6. Dependencies & Crate Placement

- **Decision**:
  - New workspace crate at `crates/fava-relay-nip29/` (`fava_relay_nip29`).
  - `[dependencies]`: `fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-event-builder`, `fava-signer`, `async-trait`, and `tokio` (manual `Display`/`Error`/`From<CacheError>` for `Nip29Error`; no `thiserror`, zero `Cargo.lock` changes).
  - `[dev-dependencies]`: `fava-signer-local`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-simple-groups`, `fava`, `fava-test-support`, `fava-publications-store-memory`, `fava-relay`, `fava-relay-pools`, `fava-transport-websocket`, `cucumber`, `tokio-tungstenite`, `futures-util`, `serde_json`, `reqwest`, `tempfile`.
- **Rationale**: Zero client dependencies leak into `fava-relay-nip29` runtime dependencies, zero `rusqlite` or `uniffi` coupling, and zero `Cargo.lock` changes. Adding `reqwest`, `fava-event-store-sqlite`, and `tempfile` to `[dev-dependencies]` enables real NIP-11 HTTP assertions and SQLite restart-recovery tests.
