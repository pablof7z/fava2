# Implementation Plan: NIP-42 Relay Authentication

**Branch**: `014-nip42-support` | **Date**: 2026-12-02 | **Spec**: [spec.md](spec.md)

**Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md), [fava-relay contract](contracts/fava-relay-auth.md), [fava-relay-pools & Fava::builder contract](contracts/fava-assembly-and-policies.md)

## Summary

Implement NIP-42 relay authentication for reads and writes across `fava2` with four converged architectural choices:

1. **Single-socket `fava-relay::Relay` + public `Relay::authentication() -> Live<RelayAuthState>`**: Each `Relay` owns strictly one WebSocket connection, wire `AUTH` encoding/decoding, `auth-required:` classification, `RelayAuthState` (`Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`), sequential policy chain evaluation, kind `22242` signing via `fava-signer`, and parking/resending `REQ`s and `EVENT`s.
2. **Pool-owned multi-`Relay` selection in `fava-relay-pools`**: `FavaRelayPools` pools single-socket `Relay` instances per `RelayUrl`. Unauthenticated multi-account work shares one `Relay` (1 socket). `pool.relay(url, account)` selects `ExactAccount` → `Unattributed` → new unauthenticated `Relay`. In-place auth attributes a `Relay` to Bob while Alice's existing `REQ`s keep running; Alice's new lookups spawn a fresh unauthenticated `Relay`. `FavaRelayPools::relays()` returns `Live<Arc<[Relay]>>`.
3. **One assembly door via `Fava::builder(...).build()?`**: Builds on `master`'s non-generic, cloneable `FavaBuilder` (Rust + UniFFI) by adding `.auth_policies(...)`. `.build()?` guarantees exact startup order: `recent_check_capacity` + `encryption_store` → `auth_policies` installed → `routers` built & installed → `publications.start_delivery()` → live `Fava`. Ships `Decline` and `AcceptUserRelays` (NIP-65 kind `10002` via `FavaObservations`).
4. **Zero auth leakage into `fava-subscriptions` and `fava-publications`**: Both select relays via `relay_for(url, account)` and pass `Option<AuthIdentity>` (`account` + optional `signer`) only; neither inspects auth state or gains auth outcome variants.

## Technical Context

**Language/Version**: Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace

**Primary Dependencies**: Workspace crates only (`fava-primitives`, `fava-event-model`, `fava-live`, `fava-signer`, `tokio`, `serde_json`). Adding `fava-signer` to `fava-relay` is verified acyclic. Zero new external crates.

**Storage**: Zero schema changes. `PublicationRecord.session` is already persisted by `fava-publications-store-json`; kind `22242` `AUTH` events are never stored in `fava-event-store`; events read over auth carry no per-account visibility tag.

**Testing**: `tools/bazelw test`, `cargo test` (unit + integration + Cucumber BDD suites with `fail_on_skipped()`), `fava-transport-mock` concurrent multi-session tests, and a live Python scripted WebSocket relay test.

**Target Platform**: Rust library workspace (macOS/Linux), UniFFI Swift bindings (`crates/fava/src/uniffi.rs`, `fixtures/swift-fava`, `examples/fava-groups`, `examples/fava-showcase`), and `examples/fava-repl`.

**Project Type**: Multi-crate Nostr client library workspace.

**Performance Goals**: Zero polling (pure `tokio::select!` + `Wake` + `Live<T>` signals); non-blocking async policy and remote-signer futures; single shared socket per URL for unauthenticated multi-account reads; idle extra `Relay` cleanup per URL.

**Constraints**:
- Strictly 1 socket per `Relay` instance; pooling lives in `fava-relay-pools`.
- Zero auth state or auth variants in `fava-subscriptions` or `fava-publications`.
- Under-validate: no verification of signed `AUTH` events, no `generation` counter or stale-challenge guard, no cap on authenticated `Relay`s per URL.
- Sends parked on auth have no reply timeout (`authentication.md` A16).
- Auth policies installed before routers and `publications.start_delivery()` inside `FavaBuilder::build()`.

**Scale/Scope**: Touches `fava-primitives`, `fava-relay`, `fava-relay-pools`, `fava-subscriptions`, `fava-publications`, `fava-transport-mock`, `fava` (Rust + UniFFI), `examples/fava-repl` (widgets, traffic, bindings, `.fava` scripts), Swift fixtures/examples (~23 calls), Rust `Fava::new` callers (~67 calls), per-crate BDD suites, and `docs/specs/{authentication,relays,fava}.md` + `specs/crates/{fava-relay,fava-relay-pools,fava}/spec.md`.

## Constitution Check

*Pre-Design & Post-Design Gate Evaluation against `.specify/memory/constitution.md` (v1.0.0)*

| Principle | Check |
|---|---|
| **I. Human Decisions Govern Behavior** | All three architectural calls explicitly converged with the user on 2026-12-02: 1 socket per `Relay` with `FavaRelayPools` owning pooling, public `Relay::authentication() -> Live<RelayAuthState>`, and `Fava::builder(...).build()?` (aligned with `master`'s `FavaBuilder::build()`). Also honors all prior rulings (unattributed-until-authenticated, in-place auth, policy chain + `Decline` + NIP-65 `AcceptUserRelays`, under-validation, no `generation` counter). Underspecified `never_auth_to_blocked_relays_from_follows` stays out of scope. |
| **II. One Owner per Concern** | `fava-relay` owns one socket's wire `AUTH`, `RelayAuthState`, policy execution, and signing; `fava-relay-pools` owns multi-`Relay` selection per URL (querying `Relay::account_match` rather than duplicating decline logic); `fava-subscriptions` and `fava-publications` forward acting identity only; `AcceptUserRelays` queries `FavaObservations` via `Weak<Inner>` (zero cycle, zero second cache). Zero polling. |
| **III. One Way to Do a Thing** | One construction door (`Fava::builder(...).build()?`), one `Relay::builder(...).auth_policies(...).build()`, one `Relay::send(event, auth)`, one `FavaRelayPools::relay(url, account)`, no `Defer`/registry beside the policy future, no `AuthenticationSigner` wrapper beside `Signer`, no `PolicyChain` wrapper type. |
| **IV. Build the Smallest Sound Design** | No new crate, no `ConnectionSlot` multiplexer inside `Relay`, no state aggregation hacks, no `generation` counter, no `AUTH` event re-verification, no artificial account caps. |
| **V. Prefer Clean Breaks to Technical Debt** | Builds on `master`'s clean break (`Fava::builder(...).build()?`, `Relay::builder(...).build()`, `RelayMap` deleted); updates all in-repo Rust, REPL, and Swift callers in the same change with zero shims. Reconciles `docs/specs/` and `specs/crates/`. |

**Gate Result**: PASS. Zero unresolved clarifications, zero Constitution violations.

## Project Structure

### Documentation (this feature)

```text
specs/014-nip42-support/
├── spec.md                                   # Converged NIP-42 feature specification
├── plan.md                                   # This file
├── research.md                               # Phase 0 decisions & codebase audit
├── data-model.md                             # Entities, pool selection, & RelayAuthState state machine
├── quickstart.md                             # End-to-end validation scenarios & commands
├── contracts/
│   ├── fava-relay-auth.md                    # fava-relay wire, RelayAuthState, policy, & Relay API contract
│   └── fava-assembly-and-policies.md         # fava-relay-pools, Fava::builder, & shipped policies contract
└── tasks.md                                  # Phase 2 output (/speckit-tasks — not created here)
```

### Source Code (repository root)

```text
crates/
├── fava-primitives/
│   └── src/kind.rs                           # Add KIND_AUTH (22242)
├── fava-relay/
│   ├── Cargo.toml & BUILD.bazel              # Add fava-signer dep
│   ├── src/
│   │   ├── lib.rs                            # Re-export auth types, RelayAuthState, RelayBuilder, RelayAccountMatch, Decline
│   │   ├── auth.rs                           # NEW: AuthIdentity, AuthenticationChallenge, AuthenticationDecision, AuthenticationPolicy, Decline, kind-22242 builder
│   │   ├── wire.rs                           # ClientMessage::Auth, RelayMessage::Auth, encode/decode, update doc-test
│   │   ├── requests.rs                       # Demand.auth, Request.waiting_auth, rewrite_all_open, fail_waiting_auth, candidate_identity
│   │   └── relay.rs                          # Single-socket AuthTracker, Relay::authentication(), account_match(), is_idle(), RelayBuilder::auth_policies(), send(event, auth), ReqOptions::with_auth()
│   └── tests/
│       ├── relay.rs                          # Single-socket NIP-42 unit/integration tests
│       └── bdd.rs + features/authentication.feature
├── fava-relay-pools/
│   ├── src/lib.rs                            # Multi-Relay per URL Vec, relay(url, account), relays() -> Live<Arc<[Relay]>>, install_auth_policies(), idle extra pruning
│   └── tests/bdd.rs + features/              # Update & add multi-account auth pooling scenarios
├── fava-subscriptions/
│   ├── src/lib.rs                            # RelayFor takes (&RelayUrl, Option<PublicKey>); pass AuthIdentity on ReqOptions
│   └── tests/bdd.rs                          # Update relay_for & add auth identity forwarding scenario
├── fava-publications/
│   ├── src/lib.rs                            # start_delivery relay_for takes (RelayUrl, Option<PublicKey>); track bound_signers by PublicKey; pass Option<AuthIdentity> to Relay::send
│   └── tests/bdd.rs                          # Update start_delivery & add auth send recovery/refusal scenarios
├── fava-transport-mock/
│   └── src/lib.rs                            # Sent::Auth, RelayMessage::Auth, concurrent multi-session MockRelay support
└── fava/
    ├── src/
    │   ├── auth.rs                           # NEW: PreparedAuthPolicy, AcceptUserRelays (NIP-65 kind 10002 via Weak<Inner>)
    │   ├── lib.rs                            # FavaBuilder::auth_policies(...) installed in FavaBuilder::build(); wire account-aware relay_for; re-exports
    │   └── uniffi.rs                         # FavaBuilder::authPolicies + PreparedAuthPolicy + AcceptUserRelays + Decline
    └── tests/
        ├── scoped_sdk.rs & other tests       # Exercise FavaBuilder::auth_policies(...).build()?
        └── bdd.rs + features/authentication.feature

examples/
├── fava-repl/
│   ├── modules/fava_relay/
│   │   ├── mod.rs                            # Bind Relay::authentication()
│   │   ├── relay_cards.rs                    # Adapt PoolCard & RelayCard to Arc<[Relay]> + render RelayAuthState badge
│   │   └── traffic.rs                        # Exhaustive RelayMessage::Auth arm
│   ├── modules/fava_relay_pools.rs           # Adapt to Arc<[Relay]>, optional account arg on relay(url, [account]), watch Relay::authentication()
│   ├── src/{value.rs, app.rs}                # Adapt Native::RelayList(Arc<[Relay]>), relay_list_json, update Fava::builder calls
│   ├── init.fava & showcase/**/*.fava        # Update Fava::builder(...).build()
│   └── modules/fava/mod.rs                   # Bind Fava::builder(...).routers(...).auth_policies(...).build()
└── crates/e2e-support/live/
    └── Scripted NIP-42 WebSocket relay test

fixtures/swift-fava/ & examples/{fava-groups,fava-showcase}/
└── Update Swift FavaBuilder(...).routers(...).build() calls

docs/specs/ & specs/crates/
├── docs/specs/{authentication,relays,fava}.md
└── specs/crates/{fava-relay,fava-relay-pools,fava}/spec.md
```

**Structure Decision**: Implement entirely within existing workspace crates — zero new crates (`fava-auth` / `fava-nip42` explicitly ruled out). Keep `fava-relay` strictly 1 socket per `Relay`, move multi-`Relay` pooling per URL to `fava-relay-pools`, and add `.auth_policies(...)` to `Fava::builder(...).build()?` and `Relay::builder(...).build()`.

## Slice-by-Slice Implementation Plan

### Slice 1 — `fava-primitives`, `fava-relay` Wire Codec, & `fava-transport-mock`
1. **`crates/fava-primitives/src/kind.rs`**: Add and re-export `pub const KIND_AUTH: Kind = Kind::new(22242);`.
2. **`crates/fava-relay/src/wire.rs`**:
   - Add `ClientMessage::Auth(Event)` and `RelayMessage::Auth { challenge: String }`.
   - Update `wire.rs:166` doc-test to use an unknown verb (e.g. `["UNKNOWN", "x"]`) and add `AUTH` encode/decode unit tests.
3. **`crates/fava-transport-mock/src/lib.rs`**:
   - Add `Sent::Auth { relay, event }`, serialize `RelayMessage::Auth` in `relay_text`, handle `ClientMessage::Auth` in `Writer::receive`.
   - Replace single overwriting `RelayState.session` with concurrent multi-session support (each `Connect::accept()` returns a per-session handle while preserving `MockRelay::reply()` convenience for single-session tests) so two `Relay` instances can connect simultaneously to the same mock URL.

### Slice 2 — Single-Socket NIP-42 in `fava-relay`
1. **`crates/fava-relay/Cargo.toml` & `BUILD.bazel`**: Add `fava-signer` dependency.
2. **`crates/fava-relay/src/auth.rs`**:
   - Define `RelayAuthState`, `AuthIdentity`, `AuthenticationChallenge`, `AuthenticationDecision`, `AuthenticationDecisionFuture`, `AuthenticationPolicy`, `Decline`, `RelayAccountMatch`.
   - Implement `build_auth_event` (kind `22242`, `relay` + `challenge` tags, `Timestamp::now()`, `compute_id`), sequential `evaluate_policies`, and `is_auth_required`.
3. **`crates/fava-relay/src/requests.rs`**:
   - Add `Demand.auth: Option<AuthIdentity>` and `Request.waiting_auth: Option<String>`.
   - Add `mark_waiting_auth`, `rewrite_all_open` (resets `sent_on = 0` on every open `Request` per A15), `fail_waiting_auth`, and `candidate_identity`.
4. **`crates/fava-relay/src/relay.rs` & `lib.rs`**:
   - Add `RelayBuilder::auth_policies(...)` alongside `RelayBuilder::req_debounce(...)` (on `master`'s `Relay::builder(relay, transport, input)...build()`).
   - Update `Relay::send(&self, event: Event, auth: Option<AuthIdentity>) -> SendHandle` and `ReqOptions::with_auth(self, auth: AuthIdentity) -> Self`.
   - Add `authentication: Value<RelayAuthState>` + `auth: Mutex<AuthTracker>` on `Inner`; expose `Relay::authentication()`, `Relay::account_match()`, `Relay::is_idle()`.
   - Integrate `AuthTracker` into the existing single-socket `run` loop via `tokio::select!`:
     - Handle proactive `AUTH` frames (A6/A7) and passive replacement `AUTH` frames (A9).
     - Poll policy + `signer.signature()` future inside `run` so unrelated traffic flows and disconnect cancels in-flight futures automatically (A3/A8).
     - Write `ClientMessage::Auth(event)` verbatim without re-verification (A10).
     - On `AUTH` `OK true`: set `Authenticated(account)`, rewrite all open `REQ`s (A15) and waiting sends.
     - On `AUTH` `OK false <msg>`: set `RelayRejected` + `RelayAuthState::Rejected(msg)`, close waiting `REQ`s and refuse waiting sends with `msg` (A14).
     - On policy `Decline` / `None` / `SignerError`: set `RelayAuthState::Rejected(...)`, record `declined_anonymous` or `declined_accounts`, end only that account's waiting work, continue with any other waiting account.
     - On `CLOSED` / `OK false` with `is_auth_required`: park as `waiting_auth` if socket can still authenticate for that account (starting policy if challenge already stored); else close/refuse immediately.
     - On transport disconnect: reset `AuthTracker` and `RelayAuthState::Unauthenticated`.
   - Re-export new public types from `lib.rs`.

### Slice 3 — Multi-`Relay` Pool Selection in `fava-relay-pools`, Plus `fava-subscriptions` & `fava-publications`
1. **`crates/fava-relay-pools/src/lib.rs`**:
   - Store `by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>`, `relays: Value<Arc<[Relay]>>`, and `auth_policies: Mutex<Arc<[Arc<dyn AuthenticationPolicy>]>>`.
   - Add `install_auth_policies(&self, ...)`.
   - Update `relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay` with `ExactAccount` → `Unattributed` → new `Relay` selection + idle extra pruning (keeping ≥ 1 `Relay` per known URL).
   - Update `relays(&self) -> Live<Arc<[Relay]>>` and `open_requests(&self)` (summing across all pooled `Relay`s); remove `RelayMap`.
   - Update `fava-relay-pools` unit tests and BDD suite.
2. **`crates/fava-subscriptions/src/lib.rs`**:
   - Update `RelayFor` to `dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync`.
   - In `refresh()`, extract `scope.session()`, call `relay_for(&relay, account)`, and attach `Option<AuthIdentity>` to `ReqOptions`.
   - Update unit tests and BDD suite (`crates/fava-subscriptions`).
3. **`crates/fava-publications/src/lib.rs`**:
   - Update `start_delivery` `relay_for` to `impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static`.
   - Track `bound_signers: BTreeMap<PublicKey, Arc<dyn Signer>>` (updated on publish with signer and `bind_signer`).
   - In `start_sends()`, call `(delivery.relay_for)(relay.clone(), record.session)` and `relay_handle.send(event.clone(), auth)`.
   - Update unit tests and BDD suite (`crates/fava-publications`).

### Slice 4 — `FavaBuilder::auth_policies(...)`, `PreparedAuthPolicy`, `AcceptUserRelays`, & Call-Site Updates
1. **`crates/fava/src/auth.rs`**:
   - Define `PreparedAuthPolicy` (`Clone`, UniFFI `Object`, `new`, `From<P>`, `From<Arc<dyn AuthenticationPolicy>>`).
   - Implement `AcceptUserRelays::prepare()` holding `Weak<Inner>`, querying `observations.query` for `KIND_RELAY_LIST` (`10002`), matching `r` tags (`read`, `write`, unmarked), and returning `Some(AuthenticationDecision::Authenticate { signer })` or `None`.
2. **`crates/fava/src/lib.rs` & `crates/fava/src/uniffi.rs`**:
   - Extend `master`'s non-generic `FavaBuilder` (`#[derive(Clone)]`, UniFFI `Object`) with `.auth_policies(...)`.
   - In `FavaBuilder::build()`: configure `recent_check_capacity` & `encryption_store` up front, install `auth_policies` into `relays` **before** building routers and **before** `publications.start_delivery(...)`, wire account-aware `relay_for` closures into `FavaSubscriptions` and `FavaPublications`.
   - Mirror `FavaBuilder::authPolicies`, `PreparedAuthPolicy`, `AcceptUserRelays`, and `Decline` in `crates/fava/src/uniffi.rs`.
3. **Update `examples/fava-repl`**:
   - Bind `FavaBuilder::auth_policies(...)`, `Relay::authentication()`, and `RelayMessage::Auth` in traffic widget.
   - Update `PoolCard`, `RelayCard`, `fava_relay_pools.rs`, and `src/value.rs` from `RelayMap` to `Arc<[Relay]>` and display per-relay `RelayAuthState` alongside `Connection`.
   - Keep `app.rs`, `init.fava`, and showcase `.fava` scripts on `Fava::builder(...).build()`.
4. **Update remaining Rust tests & Swift fixtures/examples**:
   - Ensure all Rust and Swift call sites use `Fava::builder(...).build()` and add NIP-42 coverage.

### Slice 5 — End-to-End Verification & Spec Reconciliation
1. Add Cucumber BDD suites for `fava-relay`, `fava-relay-pools`, and `fava` covering all 5 user stories (see [quickstart.md](quickstart.md)).
2. Add live scripted WebSocket relay test verifying real WebSocket NIP-42 read + write flows.
3. Reconcile `docs/specs/authentication.md`, `docs/specs/relays.md`, `docs/specs/fava.md`, and `specs/crates/{fava-relay,fava-relay-pools,fava}/spec.md` with the built design.

## Complexity Tracking

Zero Constitution violations.
