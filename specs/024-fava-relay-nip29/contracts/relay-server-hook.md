# Contract: `fava-relay-server` Protocol-Agnostic Write-Effects Hook

**Feature**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [../spec.md](../spec.md)

Defines the minimal extension to `crates/fava-relay-server` enabling serialized write admission, post-storage side effects (`WriteEffects`), and policy-declared NIP-11 numbers while keeping `fava-relay-server` 100% NIP-29-unaware and preserving its zero-signer / zero-client-deps boundary.

---

## 1. Public API Additions (`crates/fava-relay-server/src/policy.rs`, `lib.rs`)

```rust
use fava_event_model::DeletionTarget;
use fava_primitives::{Event, EventId};

/// Side effects returned by [`RelayPolicy::on_stored`] after a non-ephemeral client event
/// has been admitted to storage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteEffects {
    /// Additional signed events emitted by the relay policy (for example relay-authored state
    /// snapshots). Each event is verified, admitted through Nostr lifecycle rules (bypassing
    /// `RelayPolicy::on_write`), and broadcast on `AdmissionOutcome::Stored`.
    pub emit: Vec<Event>,
    /// Exact stored event IDs to hard-delete immediately after the triggering event is stored.
    pub delete_ids: Vec<EventId>,
    /// Deletion tombstones resolved via `fava_event_store::resolve_deletions` and recorded in
    /// storage so deleted events cannot be re-submitted.
    pub mark_deleted: Vec<DeletionTarget>,
}

#[async_trait::async_trait]
pub trait RelayPolicy: Send + Sync + 'static {
    /// Called after cryptographic verification and kind-22242 exclusion, before storage and broadcast.
    /// For stored (non-ephemeral) events, evaluated under `ServerState::admission` mutex.
    async fn on_write(&self, _ctx: &ConnectionContext, _event: &Event) -> WriteDecision {
        WriteDecision::Accept
    }

    /// Called under `ServerState::admission` mutex after a non-ephemeral client event passes the
    /// lifecycle gate (`prepare_stored_event`), before committing the trigger event or broadcasting.
    /// Returning `Err(msg)` aborts commit and broadcast and replies `OK false msg`.
    async fn on_stored(
        &self,
        _ctx: &ConnectionContext,
        _event: &Event,
    ) -> Result<WriteEffects, String> {
        Ok(WriteEffects::default())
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
```

Re-export `WriteEffects` at crate root (`pub use policy::WriteEffects;`).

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
  let extra_nips = self.policy.supported_nips();
  let info = self.info.map(|info| info.finalize(auth_enabled, extra_nips));
  ```
- When `RelayInfo` is `None`, HTTP NIP-11 behavior stays unchanged (`404 Not Found`).

---

## 3. Exact `EVENT` Admission & `WriteEffects` Execution (`session.rs`)

1. Reject `event.kind == KIND_AUTH` (`22242`) -> `OK false "invalid: ..."`.
2. Run `verify_event(&event, VerifyTrust::Untrusted)` -> on `Err`, `OK false "invalid: ..."`.
3. Snapshot `let ctx = self.context();`.
4. **Ephemeral branch (`is_ephemeral(event.kind)`)** — does NOT acquire `ServerState::admission`, does NOT call `on_stored`:
   - Evaluate `self.state.policy.on_write(&ctx, &event).await`; on `Reject(reason)`, send `OK false reason`.
   - Check `expired(&event, Timestamp::now())`; if expired, send `OK false "invalid: event expired"`.
   - Broadcast via `self.state.hub.write().await.broadcast(Arc::clone(&event), self.state.policy.as_ref())`.
   - Reply `OK true ""`.
5. **Stored (non-ephemeral) branch**:
   - Acquire `let _admission = self.state.admission.lock().await;`.
   - Evaluate `self.state.policy.on_write(&ctx, &event).await`; on `Reject(reason)`, drop `_admission` and reply `OK false reason`.
   - Evaluate lifecycle gate via `prepare_stored_event(Arc::clone(&self.state.store), Arc::clone(&event)).await` **without writing to `store` yet**:
     - If the prepared outcome is NOT `Stored` (e.g., `Duplicate`, `Superseded`, `Expired`, `Deleted`, `StorageError`): drop `_admission`, format `(accepted, message) = outcome.ok_reply()`, and reply `RelayMessage::Ok` (skipping `on_stored`).
     - If the prepared outcome IS `Stored` (producing the trigger `EventChange`):
       1. Call `match self.state.policy.on_stored(&ctx, &event).await`:
          - On `Err(msg)`: skip committing the trigger `EventChange` and skip broadcasting; drop `_admission` and reply `OK false msg`.
          - On `Ok(effects)`:
            a. Commit the prepared trigger `EventChange` to `store`, and if `!effects.delete_ids.is_empty() || !effects.mark_deleted.is_empty()`, inside `tokio::task::spawn_blocking`, resolve `fava_event_store::resolve_deletions(store.as_ref(), &effects.mark_deleted)`, merge with `effects.delete_ids` into `deletes: BTreeSet<EventId>`, and write `EventChange { event: None, deletes, mark_deleted: effects.mark_deleted, ..Default::default() }` to `store`.
            b. Broadcast the admitted trigger event via `self.state.hub.write().await.broadcast(Arc::clone(&event), self.state.policy.as_ref())`.
            c. For each `emitted` event in `effects.emit`:
               - Skip if `emitted.kind == KIND_AUTH` or `verify_event(&emitted, VerifyTrust::Untrusted).is_err()`.
               - Wrap in `Arc::new(emitted)`.
               - If `is_ephemeral(emitted.kind)`: if `!expired(&emitted, Timestamp::now())`, broadcast via `hub.write().await.broadcast(...)`.
               - Else: run `admit_stored_event(Arc::clone(&self.state.store), Arc::clone(&emitted)).await`; if `AdmissionOutcome::Stored`, broadcast via `hub.write().await.broadcast(...)`.
            d. Release `_admission` (`drop(_admission)`), and reply `OK true ""`.

---

## 4. Dependency Boundary

`crates/fava-relay-server/Cargo.toml` adds **zero** new dependencies (`fava-event-model` and `fava-event-store` are already direct dependencies). No NIP-29 concepts, kinds, or `fava-signer` / client crate references appear anywhere in `fava-relay-server`.
