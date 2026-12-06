# Contract: `fava-publications` & `fava-subscriptions` Signer Lifecycle

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Spec**: [../spec.md](../spec.md)

## Public API Compatibility

No public method signatures change in `fava-publications` or `fava-subscriptions`:
- `FavaPublications::publish(&self, event: impl Into<Publishable>, scope: Scope) -> Result<PublicationId, PublishError>` — unchanged.
- `FavaPublications::bind_signer(&self, signer: Arc<dyn Signer>)` — unchanged signature; narrowed internal behavior (see below).
- `FavaPublications::stop(&self, id: PublicationId)` — unchanged signature; also releases any held signer immediately.
- `FavaSubscriptions::subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests` and `subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests` — unchanged.

## Behavioral Contracts

### 1. `fava-publications` Signer Retention

1. **No account-wide signer cache (`bound_signers` deleted)**:
   - `FavaPublications` holds no `PublicKey -> Arc<dyn Signer>` map.
   - `start_sends` passes `record.session` (`Option<PublicKey>`) directly to `relay_handle.send(event.clone(), record.session)`.
2. **Pre-signed events (`Publishable::Event` with `sig.is_some()`)**:
   - `publish()` never retains `scope.signer()`. Dropping the caller's `Arc<S>` releases the signer immediately upon `publish()` return.
3. **Unsigned events (`Publishable::Builder` or unsigned `Event`)**:
   - `publish()` stores `signer` in `Inner.signers` keyed by `PublicationId`.
   - `signed_event()` keeps `id` present in `Inner.signers` while awaiting `signer.signature(&event).await` (so a concurrent `bind_signer` sees `Entry::Occupied` and does not overwrite or double-bind).
   - Immediately after `signer.signature(&event).await` resolves:
     - The local `Arc<dyn Signer>` handle is dropped.
     - On `Ok(signature)`: `record.event` is updated with `sig = Some(signature)` and saved, then `id` is removed from `Inner.signers`. The signer is released **before** relay delivery completes (even when target relays are offline or unanswered).
     - On `Err(error)`: `state.signing_error` is updated to `Some(SignError::Signer(error))`, then `id` is removed from `Inner.signers`.
4. **`stop(id)` cleanup**:
   - Marks `record.stopped = true`, removes `id` from `Inner.signers`, and cancels any active delivery task (dropping any in-flight signing future). Works identically whether or not `start_delivery()` was called.
5. **`bind_signer(signer)` (restored unsigned publications only)**:
   - Atomically checks eligibility under `records.lock()` -> `signers.lock()` (`event.sig.is_none() && event.pubkey == author && !stopped && !matches!(signing_error, Some(SignError::Signer(_)))`) and inserts into `Inner.signers` only on `Entry::Vacant(id)`, then resumes newly bound IDs outside both locks.
   - Retains zero signers when no unsigned matching publications exist (restored pre-signed publications carry `record.session: Option<PublicKey>` directly to `Relay::send` without needing `bind_signer`).
6. **Delivery exit & panic safety**:
   - `finish_delivery(id)` removes `id` from `Inner.signers` unless `id` is still unsigned, unstopped, reporting `SignError::SignerUnavailable`, and already has a newly bound signer waiting to resume.
   - `DeliveryGuard::drop` panic path removes `id` from both `Inner.running` and `Inner.signers`.

### 2. `fava-subscriptions` Signer Retention

1. **Zero signer retention**:
   - `subscribe_with` immediately projects `SubscribeInput.scope` into private `SubscriptionScope { uses_relays, uses_routers, work_relays, account }` and drops `Scope` (including any `Session::Signer(Arc<dyn Signer>)`) before spawning the refilter task.
   - Dropping the caller's `Arc<S>` releases the signer immediately even while the `RelayRequests` handle stays open and refiltering runs.
2. **Account forwarding**:
   - `refresh` passes `scope.account` (`Option<PublicKey>`) to `relay_for(&relay, scope.account)` and sets `ReqOptions::with_account(account)` when `scope.account` is `Some(account)`.
