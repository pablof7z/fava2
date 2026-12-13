# Contract: `fava-relay-server` Protocol-Agnostic Write-Effects Hook

**Feature**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [../spec.md](../spec.md)

Defines the minimal extension to `crates/fava-relay-server` enabling additive composable `RelayPolicy` stacking, `RelayServerBuilder::store()`, serialized write admission, post-storage side effects (`WriteEffects`, `StoredEffects`, `CommittedEffects`, `.on_commit(...)`), hardened `BatchOverlay` commit preparation, embeddable `RelayEndpoint` (`into_endpoint`), and policy-declared NIP-11 numbers while keeping `fava-relay-server` 100% NIP-29-unaware and preserving its zero-signer / zero-client-deps boundary.

---

## 1. Public API Additions (`crates/fava-relay-server/src/policy.rs`, `http.rs`, `lib.rs`)

```rust
use std::net::SocketAddr;
use std::sync::Arc;

use bytes::Bytes;
use fava_event_model::DeletionTarget;
use fava_event_store::EventCache;
use fava_primitives::{Event, EventId, FilterSnapshot, RelayUrl};
use http::{Request, Response};

/// Side effects returned by [`RelayPolicy::on_stored`] after a non-ephemeral client event
/// passes the lifecycle gate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteEffects {
    /// Additional signed events emitted by the relay policy (for example relay-authored state
    /// snapshots). Each event is verified, admitted through Nostr lifecycle rules (bypassing
    /// [`RelayPolicy::on_write`]), and broadcast on admission.
    pub emit: Vec<Event>,
    /// Exact stored event IDs to hard-delete immediately after the triggering event is stored.
    pub delete_ids: Vec<EventId>,
    /// Deletion tombstones resolved via `fava_event_store::resolve_deletions` and recorded in
    /// storage so deleted events cannot be re-submitted.
    pub mark_deleted: Vec<DeletionTarget>,
}

/// Summary of a committed stored event batch passed to [`StoredEffects::on_commit`] hooks.
#[derive(Debug)]
pub struct CommittedEffects<'a> {
    /// Client event that triggered this commit.
    pub trigger: &'a Arc<Event>,
    /// Whether `trigger` was actually stored (`false` when cancelled by `delete_ids`,
    /// `mark_deleted`, or an intra-batch deletion in `emit`).
    pub trigger_committed: bool,
    /// Actually admitted emitted events from [`WriteEffects::emit`] (and stored if non-ephemeral).
    pub emitted: &'a [Arc<Event>],
    /// Event IDs deleted by this commit.
    pub delete_ids: &'a [EventId],
    /// Deletion tombstones recorded by this commit.
    pub mark_deleted: &'a [DeletionTarget],
}

/// Storage effects and optional synchronous post-commit hook returned by [`RelayPolicy::on_stored`].
#[derive(Default)]
pub struct StoredEffects {
    /// Pure storage mutations and events to emit.
    pub effects: WriteEffects,
    // private on_commit: Option<Box<dyn FnOnce(&CommittedEffects<'_>) + Send>>
}

impl From<WriteEffects> for StoredEffects { /* Self::new(effects) */ }

impl StoredEffects {
    pub fn new(effects: WriteEffects) -> Self;
    #[must_use]
    pub fn on_commit(self, f: impl FnOnce(&CommittedEffects<'_>) + Send + 'static) -> Self;
}

#[async_trait::async_trait]
pub trait RelayPolicy: Send + Sync + 'static {
    /// Called after cryptographic verification and kind-22242 exclusion, before storage and broadcast.
    /// For stored (non-ephemeral) events, evaluated under `ServerState::admission` mutex.
    async fn on_write(&self, _ctx: &ConnectionContext, _event: &Event) -> WriteDecision {
        WriteDecision::Accept
    }

    /// Called under `ServerState::admission` mutex after a non-ephemeral client event passes the
    /// lifecycle gate, before committing the trigger event or broadcasting.
    /// Returning `Err(msg)` aborts commit and broadcast (dropping all `on_commit` hooks) and
    /// replies `OK false msg`.
    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        _event: &Event,
    ) -> Result<StoredEffects, String> {
        Ok(StoredEffects::default())
    }

    /// Called when a peer opens or replaces a `REQ` subscription, before backfill.
    async fn on_req(
        &self,
        _ctx: &ConnectionContext,
        _subscription_id: &str,
        _filters: &[FilterSnapshot],
    ) -> ReadDecision {
        ReadDecision::Allow
    }

    /// Called for each candidate event during historical backfill and live delivery.
    /// Returning `false` omits the event for this connection without leaking it.
    fn can_read_event(&self, _ctx: &ConnectionContext, _event: &Event) -> bool {
        true
    }

    /// Additional NIP numbers supported by this policy, merged (deduplicated and sorted) into
    /// `RelayInfo::supported_nips` when NIP-11 metadata is configured.
    fn supported_nips(&self) -> &[u16] {
        &[]
    }
}

impl RelayServerBuilder {
    /// Returns the shared [`EventCache`] backing this relay builder so stateful policy modules can
    /// share the same store without duplicating configuration.
    pub fn store(&self) -> Arc<dyn EventCache>;

    /// Appends a [`RelayPolicy`] to the relay's policy stack for write admission, `REQ` gating,
    /// `on_stored` hooks, and per-event read visibility. Empty stack allows all operations.
    #[must_use]
    pub fn policy(self, policy: impl RelayPolicy) -> Self;
}

impl RelayServer {
    /// Converts this configured relay server into an embeddable [`RelayEndpoint`] bound to
    /// `bound_url` (used as the default canonical relay URL for NIP-42 `AUTH` validation when
    /// `AuthConfig::relay_url` is `None`).
    #[must_use]
    pub fn into_endpoint(self, bound_url: RelayUrl) -> RelayEndpoint;
}

/// Embeddable Nostr WebSocket and NIP-11 HTTP endpoint backed by a configured [`RelayServer`].
/// Cheaply `Clone`, `Send + Sync + 'static`. Exposes only `http::Request<B>` /
/// `http::Response<Bytes>` (no `hyper::body::Incoming` or `http_body_util` in the public API).
#[derive(Clone)]
pub struct RelayEndpoint { /* ... */ }

impl RelayEndpoint {
    pub fn url(&self) -> &RelayUrl;
    pub fn handle_http<B>(
        &self,
        req: &mut Request<B>,
        peer_addr: SocketAddr,
    ) -> Option<Response<Bytes>>;
    pub async fn shutdown(&self);
}
```

Re-export `CommittedEffects`, `RelayEndpoint`, `StoredEffects`, and `WriteEffects` at crate root (`lib.rs`).

---

## 2. NIP-11 `supported_nips` Merging (`info.rs`, `lib.rs`)

- Update `pub(crate) fn finalize(mut self, auth_enabled: bool, extra_nips: &[u16]) -> Self` on `RelayInfo`:
  1. If `self.supported_nips.is_empty()`, initialize with `[1, 9, 11, 40]`.
  2. If `auth_enabled`, append `42`.
  3. Extend `self.supported_nips` with `extra_nips.iter().copied()`.
  4. `sort_unstable()` and `dedup()`.
- In `RelayServerBuilder::build()`:
  ```rust
  let auth_enabled = self.auth.is_some();
  let extra_nips: Vec<u16> = self
      .policies
      .iter()
      .flat_map(|policy| policy.supported_nips().iter().copied())
      .collect();
  let info = self
      .info
      .map(|info| info.finalize(auth_enabled, &extra_nips));
  ```
- When `RelayInfo` is `None`, `RelayEndpoint::handle_http` returns `None` for NIP-11 requests, and standalone `RelayServer::bind`/`serve` continues to answer `404 Not Found`.

---

## 3. Exact `EVENT` Admission, Policy Stack & `StoredEffects` Execution (`session.rs`)

Policy stack rules:
- `on_write`: evaluated in registration order; short-circuits on first `WriteDecision::Reject(reason)`.
- `on_req`: evaluated in registration order; short-circuits on first `ReadDecision::Close(reason)`.
- `can_read_event`: logical AND across all registered policies (`policies.iter().all(...)`).
- `on_stored`: evaluated in registration order; merges `WriteEffects` and collects `on_commit` hooks; short-circuits on first `Err(msg)`.

`EVENT` pipeline:
1. Reject `event.kind == KIND_AUTH` (`22242`) -> `OK false "invalid: ..."`.
2. Run `verify_event(&event, VerifyTrust::Untrusted)` -> on `Err`, `OK false "invalid: ..."`.
3. Snapshot `let ctx = self.context();`.
4. **Ephemeral branch (`is_ephemeral(event.kind)`)** — does NOT acquire `ServerState::admission`, does NOT call `on_stored`:
   - Evaluate `self.eval_on_write(&ctx, &event).await`; on `Reject(reason)`, send `OK false reason`.
   - Check `expired(&event, Timestamp::now())`; if expired, send `OK false "invalid: event expired"`.
   - Broadcast via `self.state.hub.write().await.broadcast(Arc::new(event), &self.state.policies)`.
   - Reply `OK true ""`.
5. **Stored (non-ephemeral) branch**:
   - Acquire `let _admission = self.state.admission.lock().await;`.
   - Evaluate `self.eval_on_write(&ctx, &event).await`; on `Reject(reason)`, drop `_admission` and reply `OK false reason`.
   - Evaluate lifecycle gate via `prepare_stored_event(Arc::clone(&self.state.store), Arc::clone(&event)).await` **without writing to `store` yet**:
     - If the prepared outcome is NOT `Stored` (e.g., `Duplicate`, `Superseded`, `Expired`, `Deleted`, `StorageError`): drop `_admission`, format `(accepted, message) = outcome.ok_reply()`, and reply `RelayMessage::Ok` (skipping `on_stored`).
     - If the prepared outcome IS `Stored` (producing `trigger_change: EventChange`):
       1. Iterate `self.state.policies.iter()`, calling `policy.on_stored(&ctx, &event).await`:
          - On `Ok(stored)`: extend `merged_effects.{emit, delete_ids, mark_deleted}` and push any `on_commit` hook into `commit_hooks`.
          - On `Err(reason)`: drop `commit_hooks`, skip committing `trigger_change` and skip broadcasting, drop `_admission`, and reply `OK false reason`.
       2. Call `commit_stored_with_effects(Arc::clone(&self.state.store), trigger_change, merged_effects).await` (in `spawn_blocking`):
          - Merge `delete_ids` and resolved `mark_deleted` onto `trigger_change`; if those targets delete the trigger event itself, clear `trigger_change.event` and `replaces` (suppressing trigger storage/broadcast) while keeping the deletion/tombstone.
          - Record `trigger_change` into an in-memory `BatchOverlay` (`coordinates`, `live_events`, `deleted_ids` for hard deletions only—never tentative `replaces`—and `deleted_markers`).
          - Pre-filter `emit` (skipping kind `22242`, failed `verify_event(..., VerifyTrust::Untrusted)`, expired events, and events deleted/tombstoned in the base overlay), deduplicate accepted ephemeral IDs across policies, and try coordinate candidates in descending `EventRank` order so lower-ranked candidates survive if a higher-ranked candidate is rejected as deleted.
          - For each surviving emitted event: ephemeral events are queued as `ReadyEmitted::Ephemeral`; stored events run `prepare_stored_event_with_overlay(store, &overlay, &emitted)` (which resolves deletions against both `store` and `overlay` via `resolve_deletions_with_overlay`), updating `overlay` and tracking any IDs hard-deleted by emitted events. Storage errors abort before any write (dropping `commit_hooks` and replying `OK false "error: ..."`).
          - If a later emitted event hard-deletes the trigger or an earlier stored emitted event in the batch, re-prepare the entire batch against `store` + a fresh `BatchOverlay` skipping any ID in `hard_deleted_in_emit`, iterating until reaching a fixed point before any write.
          - Write `trigger_change` and ready stored emitted changes to `store`.
       3. Invoke every hook in `commit_hooks` synchronously under `_admission` with `&CommittedEffects { trigger, trigger_committed, emitted, delete_ids, mark_deleted }` before live broadcast.
       4. Broadcast `event` (if `committed.trigger_committed`) and each `emitted` event in `committed.emitted` via `self.state.hub.write().await.broadcast(..., &self.state.policies)`.
       5. Release `_admission` (`drop(_admission)`), and reply `OK true ""`.

---

## 4. Dependency Boundary

`crates/fava-relay-server/Cargo.toml` adds **zero** new dependencies (`fava-event-model` and `fava-event-store` are already direct dependencies). No NIP-29 concepts, kinds, or `fava-signer` / client crate references appear anywhere in `fava-relay-server`.
