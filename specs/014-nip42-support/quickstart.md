# Quickstart & Validation Guide: NIP-42 Relay Authentication

**Feature**: `014-nip42-support`
**Contracts**: [fava-relay contract](contracts/fava-relay-auth.md), [fava-relay-pools & Fava::builder contract](contracts/fava-assembly-and-policies.md), [Data model](data-model.md)

## Prerequisites

- Rust toolchain matching root `Cargo.toml`
- Bazel wrapper (`tools/bazelw`)
- Python 3 (for live scripted WebSocket relay verification under `examples/crates/e2e-support/live/`)

## Validation Commands

```bash
# Crate-scoped unit, integration, and Cucumber BDD tests
cargo test -p fava-primitives -p fava-transport-mock -p fava-relay -p fava-relay-pools -p fava-subscriptions -p fava-publications -p fava

# Bazel test targets
tools/bazelw test \
  //crates/fava-primitives:... \
  //crates/fava-transport-mock:... \
  //crates/fava-relay:... \
  //crates/fava-relay-pools:... \
  //crates/fava-subscriptions:... \
  //crates/fava-publications:... \
  //crates/fava:...

# Full workspace build (includes fava-repl and UniFFI targets)
tools/bazelw build //...
```

## End-to-End Validation Scenarios

All scenarios must pass deterministically via unit/integration/Cucumber BDD suites and a live scripted WebSocket relay without polling or wall-clock sleeps.

### Scenario 1: Private Subscription Auth & `Relay::authentication()` Progression (US1, US5)
- **Setup**: `Fava::builder(store, cache, pool).auth_policies([approve_policy]).build()?`; `MockRelay` (and live scripted WS relay) sends `["AUTH", "c1"]` on connect and replies `["CLOSED", "<sub_id>", "auth-required: auth needed"]` to unauthenticated `REQ`s.
- **Action**: Subscribe under Alice's signer (`fava.log_in(alice)` or `.with_session(alice)`).
- **Expected**:
  - `relay.authentication()` transitions `Unauthenticated` → `Requested` → `Authenticating(alice)` → `Authenticated(alice)`.
  - Relay receives `["AUTH", <kind-22242>]` with `["relay", url]` and `["challenge", "c1"]`; event never enters `fava-events` or `fava-publications`.
  - After `OK true`, `REQ` is re-sent under its existing id, `ReqState` never enters `Closed`, and events + `EOSE` arrive (including `close_on_eose`).

### Scenario 2: Async Prompt / Remote Signer & Publication Refusal (US2)
- **Setup**: Policy backed by a manual `oneshot` channel; relay answers `EVENT` with `OK <id> false "auth-required: please auth"` + `AUTH "c2"`.
- **Action**: Publish as Bob; hold policy `oneshot` unresolved (verify `relay.authentication() == Requested`, send stays pending with no timeout, unrelated reads still flow), then resolve with `Authenticate { signer: bob }`.
- **Expected**: `AUTH` sent → `OK true` → `EVENT` re-sent → `RelayAnswer::Accepted`.
- **Negative Branch**: Resolve with `Decline`, `SignerError`, and relay `OK false "restricted: not member"` → `relay.authentication() == Rejected(...)`, `Relay::send` returns `SendOutcome::Refused { message }`, and `fava-publications` records `RelayAnswer::Refused { message }`.

### Scenario 3: Single-Socket `Relay` & Pool-Owned Multi-Account Splitting (US3)
- **Setup**: `Fava::builder(store, cache, pool).auth_policies([policy]).build()?` against a multi-session stepped `MockRelay`.
- **Action & Expected**:
  1. Start reads for 5 accounts on `wss://r1` → `pool.relays().snapshot().len() == 1`, `connects() == 1` (single shared unauthenticated `Relay`).
  2. Bob publishes on `wss://r1`; relay requires auth; policy approves Bob → `Relay` #1 authenticates **in place** (`Relay::authentication() == Authenticated(bob)`); Alice's existing `REQ` keeps receiving events on `Relay` #1.
  3. Bob starts another read and publish on `wss://r1` → reuses `Relay` #1 (`pool.relays().snapshot().len() == 1`, `connects() == 1`).
  4. Alice starts a new read or publish on `wss://r1` → `pool.relay(r1, Some(alice))` spawns `Relay` #2 (`Unauthenticated`); `pool.relays().snapshot().len() == 2`, `connects() == 2`.
  5. Logged in as Alice, publish a pre-signed event authored by Bob (`fava.publish(bob_signed_event)`) → routes via `PublicationRecord.session` (`Some(alice)`), never `event.pubkey`.

### Scenario 4: `Fava::builder` Startup Order, Policy Chain, & NIP-65 `AcceptUserRelays` (US4)
- **Setup**:
  - Pre-populate `publication_store` with an unpublished event targeting an auth-gated relay, AND seed Alice's kind `10002` list (`wss://r1` unmarked, `wss://r2` `read`, `wss://r3` `write`).
  - Construct `Fava::builder(store, cache, pool).routers([...]).auth_policies([AcceptUserRelays::prepare(), spy.into(), Decline.into()]).encryption_store(enc).recent_check_capacity(cap).build()?`.
- **Expected**:
  - Restored unpublished event authenticates cleanly on startup (proving `auth_policies` installed before `publications.start_delivery()`).
  - `r1`, `r2`, `r3` auto-authenticate via `AcceptUserRelays` without calling `spy`; unlisted `r4` falls through to `spy` (and `Decline` if `spy` returns `None`).
  - Default `Fava::builder(store, cache, pool).build()?` (no `auth_policies`) declines all challenges.
  - Logged out (`account: None, signer: None`), `AUTH` still invokes `spy`, which may return `Authenticate { signer: newly_signed_in }`.

### Scenario 5: Reconnect Reset, Replacement `AUTH`, & Under-Validation (US5)
- **Action & Expected**:
  1. Receive `AUTH "c1"`, hold policy pending, receive `AUTH "c2"` → in-flight decision completes without cancellation or generation guard.
  2. After `Authenticated(alice)`, receive `CLOSED sub_id "auth-required: still forbidden"` → immediately enters `ReqState::Closed` with no policy re-run or loop.
  3. Disconnect and reconnect → `relay.authentication()` resets to `Unauthenticated`, decline memory clears, in-flight policy/signing future drops, fresh `AUTH` runs policy cleanly.
  4. Custom test signer returning arbitrary signature/fields is written verbatim in `["AUTH", event]` with zero re-verification.
