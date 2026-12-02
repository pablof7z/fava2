# Feature Specification: Single-Socket `Relay` & Multi-`Relay` Pool Selection

**Feature Branch**: `015-relay-pool-connections`
**Created**: 2026-12-02
**Status**: Planned
**Product Authority**: [fava-relay and fava-relay-pools](../../docs/specs/relays.md), [Authentication](../../docs/specs/authentication.md), [Boundaries](../../docs/specs/boundaries.md)

## Overview

Establish clean separation between `fava-relay` and `fava-relay-pools` before NIP-42 protocol handling lands:

- **1 `Relay` = 1 socket (`fava-relay`)**: `Relay` never multiplexes sockets. It owns one WebSocket connection, one `Connection` status, one `RelayAuthState` (`Live<RelayAuthState>`), one `Requests` table, and one `Pending` sends map.
- **Pool owns multi-`Relay` selection (`fava-relay-pools`)**: `FavaRelayPools` pools single-socket `Relay` instances per `RelayUrl`. Unauthenticated work across any number of accounts shares one `Relay` (one socket) per URL. Once a `Relay` becomes attributed to an account (e.g., Bob), Bob's future lookups reuse it while other accounts' new lookups spawn a fresh unauthenticated `Relay` for that URL.
- **Account-aware lookup plumbing**: `fava-subscriptions` and `fava-publications` pass their already-resolved acting account (`Option<PublicKey>`) when requesting a `Relay` from the pool, without inspecting authentication state.

## User Scenarios & Testing

### User Story 1 - Unauthenticated Multi-Account Sharing (Priority: P1)

Five different accounts (logged-in or read-only) subscribe or publish to `wss://relay1.com` while the relay requires no authentication. `FavaRelayPools` creates and returns the same single unauthenticated `Relay` (1 WebSocket) for all five accounts.

**Acceptance Scenarios**:
1. **Given** an empty pool, **When** five accounts call `pool.relay(url, Some(pk_i))` and `pool.relay(url, None)`, **Then** all six calls return handles to the same `Relay` instance and `pool.relays()` has length `1`.
2. **Given** that `Relay` goes idle and disconnects, **When** another lookup arrives for `url`, **Then** the same retained `Relay` handle is returned (preserving known-relay retention).

---

### User Story 2 - In-Place Attribution Splits Only New Work for Other Accounts (Priority: P1)

`Relay` #1 starts unauthenticated carrying Alice's `REQ` and Bob's work. When `Relay` #1 transitions to `Authenticating(Bob)` / `Authenticated(Bob)`:
- Alice's existing `REQ` keeps running on `Relay` #1.
- Bob's next `pool.relay(url, Some(bob))` reuses `Relay` #1.
- Alice's next `pool.relay(url, Some(alice))` (or anonymous `pool.relay(url, None)`) finds no matching or unattributed `Relay` and spawns `Relay` #2 (`Unauthenticated`).

**Acceptance Scenarios**:
1. **Given** `Relay` #1 for `url` has `RelayAuthState::Authenticated(bob)`, **When** `pool.relay(url, Some(bob))` is called, **Then** it returns `Relay` #1 (`pool.relays().len() == 1`).
2. **Given** `Relay` #1 for `url` has `RelayAuthState::Authenticated(bob)`, **When** `pool.relay(url, Some(alice))` is called, **Then** the pool spawns and returns a new unauthenticated `Relay` #2 (`pool.relays().len() == 2`).
3. **Given** `Relay` #1 (`Authenticated(bob)`) and `Relay` #2 (`Unauthenticated`) both exist for `url`, **When** `pool.relay(url, Some(charlie))` or `pool.relay(url, None)` is called, **Then** it reuses `Relay` #2 (`pool.relays().len() == 2`).
4. **Given** `Relay` #2 (`Unauthenticated`) later disconnects with zero demand while `Relay` #1 exists, **When** redundant idle cleanup runs on lookup, **Then** extra idle `Relay`s are pruned while keeping at least one `Relay` for `url`.

---

### User Story 3 - Per-Socket Introspection & `fava-repl` Visibility (Priority: P1)

Apps and `examples/fava-repl` inspect every socket in `FavaRelayPools` directly, seeing each `Relay`'s `url()`, `connection()`, `authentication()`, and `subscriptions()` without fake multi-socket aggregation.

**Acceptance Scenarios**:
1. **Given** `Relay` #1 (`Authenticated(bob)`) and `Relay` #2 (`Unauthenticated`) on `wss://relay1.com`, **When** reading `pool.relays()` and `pool.open_requests()`, **Then** `pool.relays()` exposes both `Relay` instances in deterministic order and `pool.open_requests()` sums active subscriptions across both.
2. **Given** a `Relay` handle, **When** reading `relay.authentication()`, **Then** it returns `Live<RelayAuthState>` (`Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`), starting at `Unauthenticated`.

---

### User Story 4 - Subscriptions & Publications Pass Acting Account to Pool (Priority: P1)

`fava-subscriptions` and `fava-publications` pass their resolved acting account (`Scope::session().map(Session::public_key)` and `PublicationRecord.session`) to `relay_for(url, account)` so pool selection automatically matches the acting account (not `event.pubkey` for republished events).

**Acceptance Scenarios**:
1. **Given** a subscription scoped with Alice's session, **When** `fava-subscriptions` opens a relay request, **Then** it calls `relay_for(&url, Some(alice))`.
2. **Given** a publication of Bob's pre-signed event admitted under Alice's session (`PublicationRecord.session = Some(alice)`), **When** `fava-publications` delivers to `url`, **Then** it calls `relay_for(url, Some(alice))`.

## Functional Requirements

- **FR-001**: `fava-relay::Relay` MUST own strictly one WebSocket connection and MUST NOT multiplex multiple sockets.
- **FR-002**: `fava-relay` MUST define `RelayAuthState::{ Unauthenticated, Requested, Authenticating(PublicKey), Authenticated(PublicKey), Rejected(String) }` and expose `Relay::authentication(&self) -> Live<RelayAuthState>` (defaulting to `Unauthenticated`, resetting to `Unauthenticated` on disconnect).
- **FR-003**: `fava-relay::Relay` MUST expose `account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch` (`ExactAccount | Unattributed | Incompatible`) and `is_idle(&self) -> bool` so `FavaRelayPools` delegates attribution/decline checks to the owning `Relay`.
- **FR-004**: `fava-relay-pools::FavaRelayPools` MUST store `Vec<Relay>` per `RelayUrl` and select in `relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay`: `ExactAccount` → `Unattributed` → spawn new unauthenticated `Relay`.
- **FR-005**: `FavaRelayPools::relays(&self)` MUST return `Live<Arc<[Relay]>>` (ordered by URL, then creation order), replacing `RelayMap = BTreeMap<RelayUrl, Relay>`.
- **FR-006**: `FavaRelayPools::open_requests(&self)` MUST sum `Relay::subscriptions().len()` across all pooled `Relay` instances without creating demand.
- **FR-007**: `FavaRelayPools` MUST prune redundant idle (`Connection::Disconnected` + `is_idle()`) extra `Relay` instances per URL on lookup while always retaining at least one `Relay` per known URL.
- **FR-008**: `fava-subscriptions` `RelayFor` MUST take `(&RelayUrl, Option<PublicKey>) -> Relay`, passing `scope.session().map(Session::public_key)`.
- **FR-009**: `fava-publications` `start_delivery` `relay_for` MUST take `(RelayUrl, Option<PublicKey>) -> Relay`, passing `record.session`.
- **FR-010**: `fava-transport-mock::MockRelay` MUST support concurrent open sessions on the same URL so multi-`Relay` pool tests work deterministically.
- **FR-011**: `examples/fava-repl` MUST migrate from `RelayMap` to `Arc<[Relay]>` and surface `Relay::authentication()` on `PoolCard` / `RelayCard` and JSON output.

## Out of Scope (Owned by Separate Plans)

- NIP-42 wire `AUTH` encoding/decoding, `auth-required:` parsing, policy trait/chain, kind `22242` signing, and `AcceptUserRelays` (owned by `014-nip42-support`, which builds cleanly on top of this plan).
- `Fava::builder(...).start()?` assembly refactor (can land independently or with `014-nip42-support`).
