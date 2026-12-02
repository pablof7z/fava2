# Quickstart & Validation Guide: Single-Socket `Relay` & Multi-`Relay` Pool Selection

**Feature**: `015-relay-pool-connections`
**Contracts**: [relay-pool-connections.md](contracts/relay-pool-connections.md), [data-model.md](data-model.md)

## Validation Commands

```bash
# Crate-scoped Cargo tests (unit, integration, Cucumber BDD)
cargo test -p fava-relay -p fava-relay-pools -p fava-subscriptions -p fava-publications -p fava-transport-mock -p fava

# Bazel test targets
tools/bazelw test \
  //crates/fava-relay/... \
  //crates/fava-relay-pools/... \
  //crates/fava-subscriptions/... \
  //crates/fava-publications/... \
  //crates/fava-transport-mock/... \
  //crates/fava/... \
  //examples/fava-repl/...

# Full workspace build
tools/bazelw build //...
```

## Validation Scenarios

### Scenario 1: Unauthenticated Multi-Account Sharing (US1)
- Call `pool.relay(r1, Some(alice))`, `pool.relay(r1, Some(bob))`, `pool.relay(r1, Some(charlie))`, and `pool.relay(r1, None)` against an unauthenticated relay.
- **Expected**: All calls return the exact same `Relay` instance (`pool.relays().snapshot().len() == 1`); opening requests opens only 1 transport connection.

### Scenario 2: In-Place Attribution Splits New Work for Other Accounts (US2)
- Start with `Relay` #1 (`Unauthenticated`) for `r1`; mark `Relay` #1 as `Authenticated(bob)` while Alice holds an active `REQ` on `Relay` #1.
- Call `pool.relay(r1, Some(bob))` → returns `Relay` #1 (`pool.relays().len() == 1`).
- Call `pool.relay(r1, Some(alice))` → spawns `Relay` #2 (`Unauthenticated`, `pool.relays().len() == 2`); Alice's existing `REQ` on `Relay` #1 remains open.
- Call `pool.relay(r1, Some(charlie))` and `pool.relay(r1, None)` → both reuse `Relay` #2 (`pool.relays().len() == 2`).
- Open concurrent requests on `Relay` #1 and `Relay` #2 via multi-session `MockRelay` → both sockets exchange frames independently, and `pool.open_requests()` equals the sum across both `Relay`s.

### Scenario 3: Idle Extra Pruning & Known-Relay Retention (US2)
- With `Relay` #1 and `Relay` #2 pooled for `r1`, drop all demand on `Relay` #2 so it transitions to `Connection::Disconnected` with `is_idle() == true`.
- Next `pool.relay(r1, ...)` prunes the redundant idle extra `Relay` (`pool.relays().len() == 1`).
- Drop all demand on the remaining `Relay` #1 → it disconnects, stays in `pool.relays()` (`len == 1`), and repeat lookup returns that same handle.

### Scenario 4: `Relay::authentication()` & Disconnect Reset (US3)
- Verify newly created `Relay::authentication().snapshot() == RelayAuthState::Unauthenticated`.
- After a session transitions auth state and the transport disconnects, verify `Relay::authentication()` resets to `RelayAuthState::Unauthenticated`.

### Scenario 5: Account Forwarding from Subscriptions & Publications (US4)
- Subscribe with `.with_session(alice)` → `fava-subscriptions` calls `relay_for(&url, Some(alice))`.
- Publish Bob's pre-signed event while logged in as Alice (`PublicationRecord.session = Some(alice)`) → `fava-publications` calls `relay_for(url, Some(alice))`, not `Some(bob)`.

### Scenario 6: `examples/fava-repl` Pool & Relay Cards (US3)
- Run `examples/fava-repl` unit & script tests (`tools/bazelw test //examples/fava-repl/...`) confirming `PoolCard`, `RelayCard`, JSON output, and existing `.fava` pool scripts pass with `Arc<[Relay]>` and `Relay::authentication()`.
