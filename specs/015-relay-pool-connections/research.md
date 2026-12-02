# Phase 0 Research: Single-Socket `Relay` & Multi-`Relay` Pool Selection

**Date**: 2026-12-02
**Feature**: `015-relay-pool-connections`
**Authoritative Specs**: `docs/specs/relays.md`, `docs/specs/authentication.md`, `docs/specs/boundaries.md`, `specs/crates/fava-relay-pools/spec.md`

## Why This Standalone Refactor Exists

`docs/specs/authentication.md` A11 (2026-11-02) kept `FavaRelayPools` as `BTreeMap<RelayUrl, Relay>` while NIP-42 was unbuilt and deferred multi-socket handling with *"How a `Relay` holds more than one socket once a second account authenticates is decided when AUTH is built."*

Putting multiple sockets inside a single `fava-relay::Relay` violates Single Responsibility:
- A `Relay` represents one WebSocket connection, one `Connection` state, one `Requests` table, one `Pending` map, and one `RelayAuthState`.
- Multiplexing sockets inside `Relay` forces fake `Connection` aggregation, fake `subscriptions()` unioning, ambiguous `transport()`, and multi-socket `Relay::authentication()`.
- Pooling multiple `Relay` connections per URL is literally the job of `fava-relay-pools`.

Splitting this refactor into `015-relay-pool-connections` keeps it small, reviewable, and independently landable before NIP-42 protocol handling (`014-nip42-support`) lands on top of it.

---

## Research Decisions

### Decision 1: `Relay` Owns Strictly One Socket + `Relay::authentication()` + `Relay::account_match()`

- **Decision**:
  - Keep `fava-relay::Relay` strictly single-socket (no `ConnectionSlot`).
  - Add `RelayAuthState`:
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
  - Add `authentication: Value<RelayAuthState>` (initialized to `Unauthenticated`, reset to `Unauthenticated` on disconnect) and expose `Relay::authentication(&self) -> Live<RelayAuthState>`.
  - Expose `Relay::account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch` (`ExactAccount | Unattributed | Incompatible`) and `Relay::is_idle(&self) -> bool`.
- **Rationale**:
  - Single owner per concern (Constitution Principle II): `Relay` owns its own attribution and idle state; `FavaRelayPools` queries `account_match` and `is_idle` instead of inspecting internals or duplicating rules.
  - When `014-nip42-support` adds NIP-42 wire/policy handling, `Relay` simply drives `authentication` and decline flags in place without changing `FavaRelayPools` at all.
- **Alternatives considered**:
  - `FavaRelayPools` reading `Relay::authentication().snapshot()` directly without `account_match()`: rejected because once `014-nip42-support` adds per-account decline memory vs terminal relay `OK false`, `FavaRelayPools` would otherwise have to duplicate that decision logic.

### Decision 2: `FavaRelayPools` Uses Per-URL `Vec<Relay>` & Exposes `Live<Arc<[Relay]>>`

- **Decision**:
  - Replace `RelayMap = BTreeMap<RelayUrl, Relay>` with internal `by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>` and public `relays(&self) -> Live<Arc<[Relay]>>` (sorted by URL, then creation order).
  - Replace `FavaRelayPools::relay(&self, url: RelayUrl) -> Relay` with `FavaRelayPools::relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay`.
  - Selection order under lock:
    1. Prune redundant idle extra `Relay`s for `url`: while `list.len() > 1`, remove entries where `*r.connection().snapshot() == Connection::Disconnected && r.is_idle()` (always keeping at least 1 `Relay` for `url`).
    2. If `account.is_some()`: return first `Relay` in `list` with `r.account_match(account) == ExactAccount`.
    3. Return first `Relay` in `list` with `r.account_match(account) == Unattributed`.
    4. Otherwise create a new `Relay`, push to `list`, republish `relays`, return it.
  - `open_requests(&self)` maps `relays.iter().map(Relay::subscriptions).collect()` and sums lengths across every pooled `Relay`.
- **Rationale**:
  - Verified caller footprint across the entire workspace:
    - `RelayMap` is used in **only 5 Rust files** (`crates/fava-relay-pools/src/lib.rs`, `crates/fava-relay-pools/tests/bdd.rs`, `examples/fava-repl/modules/fava_relay_pools.rs`, `examples/fava-repl/modules/fava_relay/relay_cards.rs`, `examples/fava-repl/src/value.rs`) and is **not exported in UniFFI**.
    - `FavaRelayPools::relay(` has only **16 Rust call sites** (2 in `fava/src/lib.rs`, 1 in REPL bindings, 13 in `fava-relay-pools` tests).
    - `FavaRelayPools::open_requests(` has only **1 prod caller** (`crates/fava/src/uniffi.rs:133`).
  - `Arc<[Relay]>` is flatter than `BTreeMap<RelayUrl, Vec<Relay>>` because each `Relay` already carries `relay.url()`, and `fava-repl`'s JSON representation (`relay_map_json`) already outputs a flat JSON array!
  - Preserves `specs/crates/fava-relay-pools/spec.md` `idle_lifecycle` Scenario 2 (at least 1 `Relay` per known URL stays retained across idle periods) while preventing unbounded growth of extra sockets after multi-account auth splits.
- **Alternatives considered**:
  - `BTreeMap<RelayUrl, Vec<Relay>>`: rejected as nested boilerplate for every consumer (`relays.values().flatten()`).
  - Keeping `FavaRelayPools::relay(url)` beside `relay_for(url, account)`: rejected under Constitution Principle III ("One Way to Do a Thing").

### Decision 3: Account-Aware `relay_for` in `fava-subscriptions`, `fava-publications`, & `fava`

- **Decision**:
  - `fava-subscriptions`: change `RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync`; in `refresh()`, pass `scope.session().map(Session::public_key)`.
  - `fava-publications`: change `start_delivery`'s `relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static`; in `start_sends()`, pass `record.session` (note: the existing doc comment at `crates/fava-publications/src/lib.rs:557` already described `(RelayUrl, Option<PublicKey>)`).
  - `fava`: update the two closures inside `Fava::new` (`crates/fava/src/lib.rs:211, 224`) to forward `account` into `relays.relay(url, account)`.
- **Rationale**:
  - Zero new dependencies or auth leakage into `fava-subscriptions` or `fava-publications`.
  - Small test update surface: 13 test call sites in `fava-subscriptions`, 4 sites (+ helper) in `fava-publications`.

### Decision 4: `examples/fava-repl` & `fava-transport-mock` Alignment

- **Decision**:
  - `examples/fava-repl`:
    - `modules/fava_relay_pools.rs`: update `pool_view` to watch `Relay::authentication()` alongside `connection`, `connect_error`, `subscriptions`; keep REPL script `$fava.pool().relay("wss://...")` accepting 1 arg (default `None`) or optional 2nd arg (account pubkey) so existing `.fava` scripts need zero churn.
    - `modules/fava_relay/relay_cards.rs` & `src/value.rs`: adapt `PoolCard` and `relay_list_json` to `Arc<[Relay]>` and show each relay's `RelayAuthState` badge when non-`Unauthenticated`.
    - `modules/fava_relay/mod.rs`: bind `Relay::authentication()`.
  - `fava-transport-mock`:
    - Replace `RelayState.session: Mutex<Option<Arc<Session>>>` with concurrent multi-session storage so two pooled `Relay` instances targeting the same `RelayUrl` can connect and exchange frames simultaneously in tests.
- **Rationale**: Proves multi-`Relay` pooling cleanly in both automated tests and the interactive REPL without breaking existing `.fava` showcase scripts.
