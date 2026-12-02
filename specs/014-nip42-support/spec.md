# Feature Specification: NIP-42 Relay Authentication

**Feature Branch**: `014-nip42-support`
**Created**: 2026-12-02
**Status**: Planned (Architectural decisions converged)
**Product Authority**: [Authentication](../../docs/specs/authentication.md), [fava-relay and fava-relay-pools](../../docs/specs/relays.md), [fava](../../docs/specs/fava.md), [Boundaries](../../docs/specs/boundaries.md)

## Overview

Support Nostr NIP-42 relay authentication (`AUTH` challenge/response, kind `22242`) across `fava2` for both reads (`REQ`) and writes (`EVENT`), with clean single-responsibility boundaries:

- **`fava-relay`**: strictly **one socket per `Relay`**, owning wire `AUTH` frames, `RelayAuthState` (`Live<RelayAuthState>`), policy chain execution, kind `22242` signing via `fava-signer`, and parking/resending `REQ`s and `EVENT`s.
- **`fava-relay-pools`**: owns multi-`Relay` pooling per URL, starting with one unauthenticated `Relay` per URL and opening additional `Relay`s only when authentication attributes an existing socket to another account.
- **`fava`**: extends `Fava::builder(publication_store, event_cache, pool)` → `.routers(...)` → `.auth_policies(...)` → `.encryption_store(...)` → `.recent_check_capacity(...)` → `.build()?`, installing policies before routers and publication delivery start, and shipping `Decline` and `AcceptUserRelays` (NIP-65 kind `10002`).
- **`fava-subscriptions` & `fava-publications`**: forward acting identity (`account` + optional `signer`) only; neither carries authentication state or auth-specific outcome variants.

## User Scenarios & Testing

### User Story 1 - Authenticate a Read or Private Group Subscription (Priority: P1)

An application subscribes to a relay requiring NIP-42 authentication (such as a private NIP-29 group relay). The relay sends `AUTH` (proactively on connect and/or alongside `CLOSED <sub_id> auth-required: ...`). `fava-relay` evaluates the policy chain, builds and signs a kind `22242` event using the returned signer, writes `["AUTH", <event>]` on the same socket, and upon `OK <id> true` re-sends every open `REQ` on that `Relay` so events and `EOSE` arrive automatically.

**Acceptance Scenarios**:
1. **Given** a relay sends `["AUTH", "<challenge>"]` on connect, **When** the policy returns `Authenticate { signer }`, **Then** `fava-relay` signs a kind `22242` event (`relay` and `challenge` tags), writes `["AUTH", <event>]` on that socket, updates `Relay::authentication()` through `Requested` → `Authenticating(pk)` → `Authenticated(pk)`, and re-sends open `REQ`s after `OK true`.
2. **Given** a relay answers `REQ` with `["CLOSED", "<sub_id>", "auth-required: ..."]` before authentication settles, **When** authentication succeeds, **Then** the subscription never transitions to `ReqState::Closed`, re-sends the `REQ` under its id, and streams events and `EOSE`.
3. **Given** the policy declines, signing fails, or the relay answers `AUTH` with `OK false <reason>`, **When** a `REQ` was refused with `auth-required:`, **Then** `Relay::authentication()` reports `Rejected(reason)` and that `REQ` transitions to `ReqState::Closed(message)`.

---

### User Story 2 - Authenticate a Publication Without Losing Async/Offline Behavior (Priority: P1)

An application publishes an event to an auth-gated relay. While an interactive policy waits on user input or a remote signer takes real time, the send stays pending with no reply timeout and unrelated traffic keeps moving. On `OK true`, `fava-relay` re-sends the waiting event; on decline, signing error, or `OK false`, `Relay::send` returns `SendOutcome::Refused { message }` and `fava-publications` records `RelayAnswer::Refused { message }`.

**Acceptance Scenarios**:
1. **Given** a relay answers `EVENT` with `["OK", "<id>", false, "auth-required: ..."]`, **When** the policy future stays pending, **Then** the send does not time out or fail and unrelated reads on that `Relay` keep flowing.
2. **Given** the policy approves and the relay answers `AUTH` with `OK true`, **Then** `fava-relay` re-sends the waiting `EVENT` on that `Relay` and delivers `SendOutcome`.
3. **Given** decline, signing error, or `AUTH` `OK false <reason>`, **Then** `Relay::send` returns `SendOutcome::Refused { message }` and `fava-publications` records `RelayAnswer::Refused { message }` (no auth-specific variant).

---

### User Story 3 - Single-Socket `Relay` + Pool-Owned Multi-Account Selection (Priority: P1)

Each `Relay` owns exactly one WebSocket connection. `FavaRelayPools` pools `Relay` instances per URL: connections start unauthenticated so multiple accounts share one `Relay` (one socket) for any relay that never requires auth. When a `Relay` authenticates as Bob, it authenticates in place (`Authenticated(Bob)`): existing `REQ`s of other accounts keep running on it, Bob's subsequent lookups reuse `(url, Bob)`, and new lookups for Alice (or another account) find neither `(url, Alice)` nor `(url, unauth)` and create a second unauthenticated `Relay` in the pool.

**Acceptance Scenarios**:
1. **Given** five accounts subscribing to an unauthenticated relay URL, **Then** `FavaRelayPools` creates and reuses a single `Relay` (1 socket).
2. **Given** `Relay` #1 authenticated as Bob on `wss://r1`, **When** Bob starts another read or publish on `wss://r1`, **Then** `FavaRelayPools::relay(r1, Some(bob))` returns `Relay` #1.
3. **Given** `Relay` #1 authenticated as Bob on `wss://r1`, **When** Alice starts new work on `wss://r1`, **Then** `FavaRelayPools::relay(r1, Some(alice))` creates and returns a new unauthenticated `Relay` #2 (Alice's new work never runs on Bob's socket while Alice's prior `REQ` keeps running on `Relay` #1).
4. **Given** a pre-signed event authored by Bob published under Alice's session (`fava.publish(bob_signed_event)` while logged in as Alice), **Then** pool selection and auth use `PublicationRecord.session` (Alice), not `event.pubkey`.

---

### User Story 4 - `Fava::builder`, Ordered Policy Chain, & Shipped NIP-65 Policy (Priority: P1)

Apps assemble `Fava` via one builder (`Fava::builder(publication_store, event_cache, pool)` → optional `.routers(...)`, `.auth_policies(...)`, `.encryption_store(...)`, `.recent_check_capacity(...)` → `.build()?`). Policies evaluate sequentially: first `Some(decision)` wins; `None` continues; end of chain declines. `fava` ships `Decline` and `AcceptUserRelays` (auto-authenticates for relays in the acting account's NIP-65 kind `10002` list).

**Acceptance Scenarios**:
1. **Given** `Fava::builder(store, cache, pool).build()?` with no `auth_policies`, **When** a relay sends `AUTH`, **Then** the challenge is declined.
2. **Given** `.auth_policies([AcceptUserRelays::prepare(), custom_policy.into(), Decline.into()])` and Alice's kind `10002` lists `wss://r1` (read, write, or unmarked), **When** `wss://r1` challenges Alice, **Then** `AcceptUserRelays` approves without calling `custom_policy`.
3. **Given** `wss://r2` is not in Alice's kind `10002`, **When** `wss://r2` challenges, **Then** `AcceptUserRelays` returns `None` and `custom_policy` decides.
4. **Given** persisted unpublished events in `publication_store`, **When** `.build()?` runs, **Then** `auth_policies` are installed before routers and before `publications.start_delivery()` connects to relays.
5. **Given** nobody is logged in (`account: None, signer: None`), **When** a relay sends `AUTH`, **Then** the policy chain still runs so an app policy can sign the user in and return `Authenticate { signer }`.

---

### User Story 5 - Live Relay Authentication Status, Reconnects, & Under-Validation (Priority: P2)

Each `Relay` exposes `Relay::authentication() -> Live<RelayAuthState>` (`Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`). On reconnect, `Relay` resets challenge, auth state (`Unauthenticated`), and decline history, and cancels any in-flight policy/signing future. A replacement `AUTH` frame only updates stored challenge text without cancelling in-flight work or using a generation counter. Signed `AUTH` events are written verbatim without re-verification.

**Acceptance Scenarios**:
1. **Given** a `Relay` transitions through challenge, policy approval, signing, and `OK true`, **Then** `relay.authentication()` emits `Unauthenticated` → `Requested` → `Authenticating(pk)` → `Authenticated(pk)`.
2. **Given** a connected `Relay` disconnects and reconnects, **Then** `relay.authentication()` resets to `Unauthenticated`, decline history clears, and any in-flight policy/signing future is cancelled.
3. **Given** `["AUTH", "c2"]` arrives while a decision or signing for `"c1"` is in flight, **Then** stored challenge updates to `"c2"` and the in-flight operation completes without a generation counter or guard.
4. **Given** a `Relay` is already `Authenticated(pk)` or relay-rejected (`OK false`), **When** another `AUTH` frame or `auth-required:` refusal arrives, **Then** it does not loop or re-run the policy; refused work ends with the relay's message.

## Functional Requirements

- **FR-001**: `fava-primitives` MUST define `KIND_AUTH: Kind = Kind::new(22242)`.
- **FR-002**: `fava-relay` wire codec MUST encode `ClientMessage::Auth(Event)` as `["AUTH", <event>]` and decode `["AUTH", "<challenge>"]` as `RelayMessage::Auth { challenge }`.
- **FR-003**: `fava-relay` MUST classify `auth-required:` refusals on `CLOSED` and `OK false` when the prefix before the first `:` is `"auth-required"`.
- **FR-004**: `fava-relay::Relay` MUST own strictly one socket connection, including NIP-42 challenge storage, `RelayAuthState`, policy chain evaluation, kind `22242` construction + `Signer::signature`, `AUTH` transmission on that socket, and rewriting open `REQ`s / waiting `EVENT`s on `OK true`.
- **FR-005**: `fava-relay::Relay` MUST expose `authentication(&self) -> Live<RelayAuthState>` (`Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`).
- **FR-006**: `AUTH` events MUST NOT be published through `fava-publications` or fed to `fava-events`.
- **FR-007**: `FavaRelayPools` MUST own pooling of `Relay` instances per `RelayUrl`: `pool.relay(url, account)` selects an existing `Relay` authenticated/authenticating as `account`, else an unattributed usable `Relay` for `url`, else creates a new unauthenticated `Relay`. Unauthenticated multi-account work MUST share one `Relay` (one socket) per URL.
- **FR-008**: `FavaRelayPools::relays(&self)` MUST expose all pooled `Relay` instances (`Live<Arc<[Relay]>>`) so callers and `fava-repl` observe each socket's `connection()` and `authentication()` directly. `FavaRelayPools::open_requests()` MUST sum across all pooled `Relay`s.
- **FR-009**: `fava-subscriptions` MUST select relays via `relay_for(&relay, account)` and forward `Scope::session()` as `AuthIdentity` on `ReqOptions`, without inspecting authentication state.
- **FR-010**: `fava-publications` MUST select relays via `relay_for(relay, record.session)` and forward `record.session` + bound signer as `Option<AuthIdentity>` to `Relay::send`, without inspecting authentication state or adding auth `RelayAnswer` variants.
- **FR-011**: `fava` MUST provide `Fava::builder(publication_store, event_cache, pool)` with `.routers(...)`, `.auth_policies(...)`, `.encryption_store(...)`, `.recent_check_capacity(...)`, and `.build()?` (building on `master`'s `FavaBuilder::build()`). `.build()?` MUST install `auth_policies` before building routers and before calling `publications.start_delivery(...)`.
- **FR-012**: `fava` MUST ship `Decline` and `AcceptUserRelays` (NIP-65 kind `10002` read/write relays via `FavaObservations`), evaluated in the ordered policy chain (`None` falls through; end of chain declines).
- **FR-013**: `fava-relay` MUST invoke the policy chain proactively on `AUTH` frames (even with no waiting refusal or account), except after an anonymous decline on that socket or after AUTH has settled (`Authenticated` / relay `OK false`).
- **FR-014**: `fava-relay` MUST NOT verify signed `AUTH` events, MUST NOT add a `generation` counter or stale-challenge guard, MUST NOT cap authenticated `Relay`s per URL, and MUST NOT add a `Defer` decision or separate pending-challenge registry.
- **FR-015**: Sends waiting for authentication MUST have no reply timeout while awaiting policy decision, signing, or `AUTH` `OK`.

## Out of Scope / Explicitly Deferred

- `never_auth_to_blocked_relays_from_follows`: whose kind `10006` list it reads has not been defined.
- `Refusal` enum for machine-readable refusal prefixes (raw relay message string only).
- `strfry` `ERROR: auth-required:` workaround (not verified in strfry).
