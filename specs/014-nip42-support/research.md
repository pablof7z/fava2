# Phase 0 Research: NIP-42 Relay Authentication (Single-Socket `Relay`, Pool Selection, `Fava::builder`)

**Date**: 2026-12-02
**Feature**: `014-nip42-support`
**Authoritative Specs**: `docs/specs/authentication.md`, `docs/specs/relays.md`, `docs/specs/fava.md`, `docs/specs/scope.md`, `docs/specs/signer.md`, `docs/specs/publications.md`, `docs/specs/subscriptions.md`, `docs/specs/boundaries.md`

## Baseline Audit of `master` (Commit `662a2167`)

- **NIP-42 status**: Completely unbuilt (`wire.rs` returns `Ok(None)` for `AUTH`; doc-test at `wire.rs:166`).
- **Already present on `master`**:
  - `Scope` carries `Option<Session>` (`Session::Signer(Arc<dyn Signer>) | Session::ReadOnly(PublicKey)`), resolved at `.start()` by `Settings::session_now()`.
  - `PublicationRecord` already stores and JSON-persists `pub session: Option<PublicKey>` independently of `event.pubkey`, and `FavaPublications` has `impl<S: PublicationStore + ?Sized> PublicationStore for Arc<S>` (`crates/fava-publications/src/lib.rs:309-317`).
  - `PreparedRouter` (`Clone`, UniFFI `Object`) + `FavaRouting::install(routers)` already establish the exact `&Fava`-bound recipe pattern.
  - `FavaRelayPools` is currently a thin wrapper (`235` lines) around `Value<Arc<RelayMap>>` (`RelayMap` is used in only 5 Rust files and is NOT exported in UniFFI).
  - `crates/routers/outbox/src/lib.rs:686-735` already implements NIP-65 kind `10002` `r`-tag parsing.
  - `Fava::with_encryption_store` has only 2 test callers; `Fava::with_recent_check_capacity` has 0 callers on `Fava`; both currently diverge from routers cloned inside `Fava::new`.

---

## Research Decisions

### Decision 1: Strictly One Socket per `Relay`; `FavaRelayPools` Owns Multi-`Relay` Pooling per URL

- **Decision**: Keep `fava-relay::Relay` strictly single-socket (one `TransportSession`, one `Connection`, one `RelayAuthState`, one `Requests` table, one `Pending` map). Move multi-connection pooling per URL into `fava-relay-pools::FavaRelayPools`:
  - `FavaRelayPools::relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay` selects:
    1. If `Some(x)`: an existing `Relay` for `url` whose `authentication()` is `Authenticated(x)` or `Authenticating(x)`.
    2. Else: an existing unattributed `Relay` for `url` that can still accept `account` (i.e., not attributed to another account `y != x`, not terminal relay-rejected `OK false`, and not already declined for `x`).
    3. Else: creates a new unauthenticated `Relay` for `url`, appends it to the pool, and returns it.
  - `FavaRelayPools::relays(&self) -> Live<Arc<[Relay]>>` exposes all pooled `Relay` handles (ordered by URL, then creation order), replacing `RelayMap = BTreeMap<RelayUrl, Relay>`.
  - Idle pruning: when selecting for `url`, if multiple `Relay`s exist for `url`, prune any redundant extra `Relay` that is `Connection::Disconnected` with zero demand, while always keeping at least one `Relay` per known URL (preserving `specs/crates/fava-relay-pools/spec.md` `idle_lifecycle` Scenario 2).
- **Rationale**:
  - Directly resolves the SRP violation of one `Relay` multiplexing multiple WebSockets (user feedback 2026-12-02: *"why is one relay instance monitoring multiple sockets? that sounds incorrect"*).
  - Satisfies the 2026-11-02 ruling: 5 unauthenticated accounts share 1 `Relay` (1 socket); authenticating in place turns that `Relay` into `(url, Bob)` while Alice's existing `REQ`s keep running; Alice's next lookup finds neither `(url, Alice)` nor `(url, unauth)` and spawns a second `Relay`.
  - Eliminates all `ConnectionSlot` machinery, fake `Connection` aggregation, fake `subscriptions()` unioning, and multi-socket `Relay::authentication()` ambiguity.
  - Small migration surface: `RelayMap` is only referenced in 5 Rust files (`fava-relay-pools` + `examples/fava-repl`), and `FavaRelayPools` is not exported in UniFFI (only `FavaRelayPoolsBuilder` is).
- **Alternatives considered**:
  - Multi-slot `ConnectionSlot` inside `fava-relay::Relay`: rejected by user — violates SRP and forces awkward state aggregation on `Relay`.
  - Eagerly keying `FavaRelayPools` by `(RelayUrl, Option<PublicKey>)`: rejected on 2026-11-02 because it opens N sockets for N unauthenticated accounts.

### Decision 2: Expose `Relay::authentication() -> Live<RelayAuthState>` Directly

- **Decision**: Expose `Relay::authentication(&self) -> Live<RelayAuthState>` on `fava-relay::Relay` alongside `Relay::connection() -> Live<Connection>`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub enum RelayAuthState {
      Unauthenticated,
      Requested,
      Authenticating(PublicKey),
      Authenticated(PublicKey),
      Rejected(String),
  }
  ```
- **Rationale**:
  - With 1 `Relay` = 1 socket, `RelayAuthState` is an unambiguous single-socket state machine matching the user's 2026-09-01 sketch (`requested`, `authenticating`, `authenticated`, `rejected` with reason string; one rejected state per 2026-09-01 14:39).
  - Lets apps and `examples/fava-repl` (`PoolCard` / `RelayCard`) render auth status directly beside connection status without duplicating state inside policies.
  - On reconnect, resets cleanly to `Unauthenticated`.
  - `FavaRelayPools` uses `Relay::accepts_account(account: Option<PublicKey>) -> bool` (a tiny query method on `Relay` backed by its single-owner `SlotAuth` / `AuthState` + decline memory) so `FavaRelayPools` never duplicates decline tracking.
- **Alternatives considered**:
  - Keeping auth state private inside `fava-relay`: superseded once 1 `Relay` = 1 socket made the public shape simple and direct.

### Decision 3: `Fava::builder(...).build()?` Replaces `Fava::new` and Post-Construction `with_*` Mutators

- **Decision**: Extend `master`'s single non-generic `FavaBuilder` (`#[derive(Clone)] #[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`, which replaced `Fava::new`, `Fava::with_encryption_store`, and `Fava::with_recent_check_capacity`) with `.auth_policies(...)`:
  ```rust
  let fava = Fava::builder(publication_store, event_cache, pool)
      .routers([OutboxRouter::builder([indexer]).build(), FallbackRouter::build(fallbacks)])
      .auth_policies([AcceptUserRelays::prepare(), my_policy.into(), Decline.into()])
      .encryption_store(enc_store)
      .recent_check_capacity(cap)
      .build()?;
  ```
  Startup sequence inside `FavaBuilder::build(self)`:
  1. `FavaPublications::open(self.publication_store)?`, build `FavaEvents` + `FavaObservations`, restore unpublished events and wait for `input.settled`.
  2. Build `relays = self.pool.build(input)`.
  3. Build `FavaSubscriptions` with `self.recent_check_capacity` already applied (if set).
  4. Construct `Fava` with `self.encryption_store` already attached (if set).
  5. Evaluate `self.auth_policies` with `&fava` and call `fava.inner.relays.install_auth_policies(policies)` — **before** routers and **before** `start_delivery`.
  6. Evaluate `self.routers` with `&fava` and call `fava.inner.routing.install(routers)`.
  7. Call `fava.publications.start_delivery(...)`.
  8. Return `Ok(fava)`.
- **Rationale**:
  - Avoids a 5th positional argument on `Fava::new` and avoids half-initialized `Fava` instances (impossible to forget `.build()` or call it twice).
  - Prevents the startup race where `publications.start_delivery(...)` connects to relays before `auth_policies` are installed.
  - Fixes the existing bug where `with_encryption_store` and `with_recent_check_capacity` did not apply to routers cloned during `Fava::new`.
  - Works seamlessly in UniFFI/Swift because `FavaPublications::open` already has `impl<S: PublicationStore + ?Sized> PublicationStore for Arc<S>`, making `FavaBuilder` non-generic and `Clone` just like `FavaRelayPoolsBuilder`.
  - Clean break (Constitution Principle III & V): one construction door; update all in-repo callers in Rust, REPL scripts, and Swift in the same change.
- **Alternatives considered**:
  - `Fava::new(...)` + `fava.start()` on a live `Fava`: rejected because it creates a half-initialized `Fava` and breaks single-step ownership in UniFFI (`Arc<Fava>`).
  - 5th positional arg on `Fava::new`: rejected as positional bloat alongside `with_encryption_store` and `with_recent_check_capacity`.

### Decision 4: Direct `fava-signer` Dependency in `fava-relay` (No `AuthenticationSigner` Seam)

- **Decision**: Add `fava-signer` to `fava-relay` (`Cargo.toml` and `BUILD.bazel`; verified acyclic since `fava-signer` depends only on `fava-primitives` + `fava-event-builder`). Build kind `22242` `Event` directly from `fava-primitives` (`KIND_AUTH`, `[["relay", url], ["challenge", text]]`, `compute_id`) and sign via `signer.signature(&event).await` on `AuthenticationDecision::Authenticate { signer }`.
- **Rationale**: `fava-accounts` no longer exists and `AuthenticationDecision::Authenticate` carries `Arc<dyn Signer>` directly (`authentication.md` A4). No `AuthenticationSigner` trait or `NoSigner` stub is needed.
- **Alternatives considered**: Keeping an `AuthenticationSigner` adapter in `fava`: rejected as obsolete indirection.

### Decision 5: Acting Identity (`AuthIdentity`) Plumbing Without Coupling `fava-relay` to `fava-scope`

- **Decision**: Define `AuthIdentity { pub account: PublicKey, pub signer: Option<Arc<dyn Signer>> }` in `fava-relay`.
  - `Relay::send(&self, event: Event, auth: Option<AuthIdentity>) -> SendHandle`.
  - `ReqOptions::with_auth(self, auth: AuthIdentity) -> Self`.
  - `AuthenticationChallenge { pub relay: RelayUrl, pub challenge: String, pub account: Option<PublicKey>, pub signer: Option<Arc<dyn Signer>> }` (no `attempt` or `generation`).
  - `fava-subscriptions`: `RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync`; `refresh()` extracts `scope.session()`, calls `relay_for(&relay, account)`, and attaches `AuthIdentity` to `ReqOptions`.
  - `fava-publications`: `start_delivery` takes `relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static`; tracks bound signers by `PublicKey` (updated on publish with signer and `bind_signer`); `start_sends()` calls `(delivery.relay_for)(relay.clone(), record.session)` and `relay_handle.send(event.clone(), auth)`.
- **Rationale**: Keeps `fava-relay` below `fava-scope`, preserves "signers are told, never looked up" (so `.with_session(bob_signer)` works even when Alice or nobody is logged in), and still invokes policies with `signer: None` for read-only / logged-out / restarted-publication cases.

### Decision 6: Policy Chain, Proactive `AUTH`, Refusals, Under-Validation, & Reconnects

- **Decision**:
  - `AuthenticationPolicy::decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture` returns `Option<AuthenticationDecision>` (`Some(Authenticate { signer })`, `Some(Decline)`, or `None` to fall through; end of chain declines).
  - `Relay` holds `Arc<[Arc<dyn AuthenticationPolicy>]>` directly (no separate `PolicyChain` wrapper). Ships `Decline` in `fava-relay` and `AcceptUserRelays::prepare()` (NIP-65 kind `10002` via `Weak<fava::Inner>` -> `FavaObservations::query`, zero reference cycle) in `fava`.
  - Proactive `AUTH`: when `Relay` receives `RelayMessage::Auth { challenge }` while not `Authenticated` / `Authenticating` / relay-rejected, sets `RelayAuthState::Requested` and immediately evaluates the policy chain (using waiting-auth work's identity if any, else unanimous active work's identity, else `None` unless `declined_anonymous`).
  - `CLOSED` / `OK false` with `auth-required:` (exact prefix before `:`): parks REQ/send as `waiting_auth` if the socket can still authenticate for that account (starting policy immediately if `challenge` is already stored); otherwise ends immediately with `ReqState::Closed(msg)` / `SendOutcome::Refused { message }`.
  - `AUTH` `OK true`: transitions to `Authenticated(account)`, rewrites every open `REQ` on that `Relay` under its existing id (A15), and rewrites waiting `EVENT`s.
  - `AUTH` `OK false <msg>`: transitions to `Rejected(msg)` (terminal for this socket until reconnect), closes all waiting `REQ`s and refuses all waiting sends with `msg`.
  - Policy `Decline` / `None` / `SignerError`: sets `RelayAuthState::Rejected(...)`, records `declined_anonymous` or inserts into `declined_accounts`, ends only that account's waiting work with its `auth-required:` message, and proceeds to any other waiting account on that socket.
  - Replacement `AUTH` frame while `Authenticating` / policy running: updates stored `challenge` text only (no cancellation, no `generation` counter).
  - Under-validate: writes signed `AUTH` event verbatim without verifying id/sig/kind/tags, and trusts the policy's chosen `signer.public_key()`.
  - Waiting sends have no reply timeout (A16).
  - Reconnect drops in-flight policy/signing futures (scoped to `run`'s session loop) and resets `RelayAuthState::Unauthenticated`, `challenge = None`, and decline sets.

### Decision 7: `fava-transport-mock` & `fava-repl` Updates

- **Decision**:
  - Extend `fava-transport-mock` with `Sent::Auth`, `RelayMessage::Auth`, and concurrent multi-session support per `MockRelay` URL so tests can step two simultaneous `Relay` instances against the same URL.
  - Update `examples/fava-repl`:
    - `modules/fava_relay/traffic.rs`: add `RelayMessage::Auth` arm.
    - `modules/fava_relay/mod.rs`: bind `Relay::authentication()`.
    - `modules/fava_relay_pools.rs`, `modules/fava_relay/relay_cards.rs`, `src/value.rs`: adapt `PoolCard`, `RelayCard`, and `relay_map_json` to `Arc<[Relay]>` and show `Relay::authentication()` state alongside `Connection`.
    - `.fava` scripts & `src/app.rs`: use `Fava::builder(...).build()`.
