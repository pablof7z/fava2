# Implementation Plan: Single-Socket `Relay` & Multi-`Relay` Pool Selection

**Branch**: `015-relay-pool-connections` | **Date**: 2026-12-02 | **Spec**: [spec.md](spec.md)

**Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md), [Contract](contracts/relay-pool-connections.md)

## Summary

Keep `fava-relay::Relay` strictly single-socket and move multi-connection pooling per URL into `fava-relay-pools::FavaRelayPools`:

1. **`fava-relay`**: Expose `Relay::authentication() -> Live<RelayAuthState>` (`Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`), `Relay::account_match(Option<PublicKey>) -> RelayAccountMatch`, and `Relay::is_idle() -> bool` on the existing single-socket `Relay` (resetting `authentication` to `Unauthenticated` on disconnect).
2. **`fava-relay-pools`**: Pool `Vec<Relay>` per `RelayUrl`, update `relay(url, account)` to select `ExactAccount` → `Unattributed` → new unauthenticated `Relay` (with redundant idle extra pruning keeping ≥ 1 `Relay` per known URL), replace `RelayMap` with `relays() -> Live<Arc<[Relay]>>`, and sum `open_requests()` across all pooled `Relay`s.
3. **`fava-subscriptions`, `fava-publications`, & `fava`**: Pass `Option<PublicKey>` (`Scope::session()` / `PublicationRecord.session`) through `relay_for(url, account)` into `FavaRelayPools::relay`.
4. **`fava-transport-mock` & `examples/fava-repl`**: Support concurrent sessions per URL in `MockRelay`, and update `PoolCard` / `RelayCard` / JSON output to render `Arc<[Relay]>` with `Relay::authentication()`.

Zero NIP-42 wire/policy work and zero `Fava::new` call-site churn in this slice — lands cleanly on its own before `014-nip42-support`.

## Technical Context

**Language/Version**: Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace

**Primary Dependencies**: Zero new crates, zero new Cargo/Bazel dependency edges.

**Storage**: Zero schema or persistence changes.

**Testing**: `tools/bazelw test` and `cargo test` across `fava-relay`, `fava-relay-pools`, `fava-subscriptions`, `fava-publications`, `fava-transport-mock`, `fava`, and `examples/fava-repl` (unit + integration + Cucumber BDD suites with `fail_on_skipped()`).

**Target Platform**: Rust library workspace + `examples/fava-repl` (no UniFFI signature changes: `RelayMap` and `FavaRelayPools` are not exported in UniFFI; `Fava::open_requests` in `crates/fava/src/uniffi.rs` keeps its exact return type).

**Project Type**: Multi-crate Nostr client library workspace.

**Performance Goals**: Zero polling; 1 shared socket per URL for unauthenticated multi-account work; automatic pruning of redundant idle extra `Relay`s per URL on lookup.

**Constraints**:
- Strictly 1 socket per `Relay` — no multi-slot multiplexing in `fava-relay`.
- Zero authentication state or logic in `fava-subscriptions` or `fava-publications`.
- Retain at least 1 `Relay` per known URL across idle periods (`specs/crates/fava-relay-pools/spec.md` `idle_lifecycle`).

**Scale/Scope**: Small, surgical refactor across 6 workspace crates (`fava-relay`, `fava-relay-pools`, `fava-subscriptions`, `fava-publications`, `fava`, `fava-transport-mock`), 4 files in `examples/fava-repl`, and 3 specs. Zero Swift / UniFFI / `.fava` script breakage.

## Constitution Check

| Principle | Check |
|---|---|
| **I. Human Decisions Govern Behavior** | Implements the user's 2026-12-02 ruling that one `Relay` must not monitor multiple sockets, paired with 2026-11-02's unattributed-until-authenticated pooling rule and single-socket `Relay::authentication()`. |
| **II. One Owner per Concern** | `fava-relay` owns one socket's `Connection`, `RelayAuthState`, `account_match`, and `is_idle`; `fava-relay-pools` owns multi-`Relay` pooling per URL; `fava-subscriptions` and `fava-publications` pass acting account only. |
| **III. One Way to Do a Thing** | One `FavaRelayPools::relay(url, account)` (no dual `relay` + `relay_for`), one `FavaRelayPools::relays() -> Live<Arc<[Relay]>>`. |
| **IV. Build the Smallest Sound Design** | Zero new crates, zero new dependencies, zero `ConnectionSlot` multiplexer, zero UniFFI/Swift churn. |
| **V. Prefer Clean Breaks to Technical Debt** | Deletes `RelayMap` and old 1-arg `FavaRelayPools::relay(url)`; updates all in-repo callers in the same change with zero compatibility shims; reconciles `docs/specs/relays.md`, `docs/specs/authentication.md`, and `specs/crates/fava-relay-pools/spec.md`. |

**Gate Result**: PASS.

## Project Structure

### Documentation (this feature)

```text
specs/015-relay-pool-connections/
├── spec.md                                   # Feature specification
├── plan.md                                   # This file
├── research.md                               # Phase 0 research & caller footprint audit
├── data-model.md                             # RelayAuthState, RelayAccountMatch, & pool state model
├── quickstart.md                             # Validation commands & test scenarios
├── contracts/
│   └── relay-pool-connections.md             # Public API contracts across affected crates
└── tasks.md                                  # Phase 2 output (/speckit-tasks — not created here)
```

### Source Code (repository root)

```text
crates/
├── fava-relay/
│   └── src/
│       ├── lib.rs                            # Re-export RelayAuthState, RelayAccountMatch
│       └── relay.rs                          # authentication: Value<RelayAuthState>, Relay::authentication(), account_match(), is_idle(), reset on disconnect
├── fava-relay-pools/
│   ├── src/lib.rs                            # by_url: BTreeMap<RelayUrl, Vec<Relay>>, relay(url, account), relays() -> Live<Arc<[Relay]>>, open_requests(), idle extra pruning
│   └── tests/bdd.rs + features/              # Update & add multi-Relay pooling & idle-pruning scenarios
├── fava-subscriptions/
│   ├── src/lib.rs                            # RelayFor takes (&RelayUrl, Option<PublicKey>); refresh() passes scope.session().map(Session::public_key)
│   └── tests/bdd.rs                          # Update relay_for test harness
├── fava-publications/
│   ├── src/lib.rs                            # start_delivery relay_for takes (RelayUrl, Option<PublicKey>); start_sends() passes record.session
│   └── tests/bdd.rs                          # Update start_delivery test harness
├── fava-transport-mock/
│   └── src/lib.rs                            # Concurrent multi-session support per MockRelay URL
└── fava/
    └── src/lib.rs                            # Wire account-aware relay_for closures into FavaSubscriptions & FavaPublications

examples/fava-repl/
├── modules/fava_relay/
│   ├── mod.rs                                # Bind Relay::authentication()
│   └── relay_cards.rs                        # Adapt PoolCard & RelayCard to Arc<[Relay]> + render RelayAuthState
├── modules/fava_relay_pools.rs               # Adapt to Arc<[Relay]>, watch Relay::authentication(), optional 2nd account arg on REPL relay()
└── src/value.rs                              # Native::RelayList(Arc<[Relay]>), relay_list_json with "authentication"

docs/specs/ & specs/crates/
├── docs/specs/relays.md                      # Update A1, A19, A20, A38, A39 (pool owns multi-Relay per URL; Relay is 1 socket + exposes authentication())
├── docs/specs/authentication.md              # Update A11, A12, A18 (remove "how a Relay holds >1 socket" punt; pool selects Relays)
└── specs/crates/fava-relay-pools/spec.md     # Update FR-001, FR-004, FR-005 for Arc<[Relay]> & account-aware selection
```

**Structure Decision**: Strictly confined to existing crates; zero new crates, zero new Cargo/Bazel deps, zero UniFFI/Swift changes.

## File-by-File Edit Plan

### 1. `crates/fava-relay/src/{relay.rs, lib.rs}`
- Add `pub enum RelayAuthState { Unauthenticated, Requested, Authenticating(PublicKey), Authenticated(PublicKey), Rejected(String) }` and `pub enum RelayAccountMatch { ExactAccount, Unattributed, Incompatible }`.
- Add `authentication: Value<RelayAuthState>` (initialized to `RelayAuthState::Unauthenticated`) on `Inner`; reset to `RelayAuthState::Unauthenticated` when a transport session ends in `run`.
- Add `Relay::authentication(&self) -> Live<RelayAuthState>`, `Relay::account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch`, and `Relay::is_idle(&self) -> bool`.
- Re-export `RelayAuthState` and `RelayAccountMatch` in `lib.rs`.

### 2. `crates/fava-transport-mock/src/lib.rs`
- Replace `RelayState.session: Mutex<Option<Arc<Session>>>` with concurrent per-connection session tracking so two pooled `Relay` handles targeting the same URL operate simultaneously without overwriting each other.

### 3. `crates/fava-relay-pools/src/lib.rs` & `tests/bdd.rs`
- Remove `pub type RelayMap = BTreeMap<RelayUrl, Relay>;`.
- Replace `Inner.relays: Value<Arc<RelayMap>>` with `by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>` + `relays: Value<Arc<[Relay]>>`.
- Update `relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay` to prune redundant extra `Disconnected + is_idle()` relays (keeping ≥ 1 per known URL), pick `ExactAccount` → `Unattributed` → spawn new unauthenticated `Relay`, and publish updated `Arc<[Relay]>`.
- Update `relays(&self) -> Live<Arc<[Relay]>>` and `open_requests(&self)` (iterating `relays.iter().map(Relay::subscriptions)`).
- Update unit tests and Cucumber BDD suite; add scenarios proving:
  - 5 unauthenticated accounts share 1 `Relay` (1 socket),
  - `ExactAccount` reuses authenticated `Relay`,
  - different account spawns a 2nd unauthenticated `Relay` without disturbing the 1st,
  - redundant disconnected idle extra `Relay` is pruned on next lookup while primary `Relay` stays retained,
  - `open_requests()` sums across multiple `Relay`s for the same URL.

### 4. `crates/fava-subscriptions/src/lib.rs` & `tests/bdd.rs`
- Update `RelayFor` to `dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync`.
- In `refresh()`, pass `scope.session().map(Session::public_key)` to `relay_for(&relay, account)`.
- Update unit tests (~13 call sites) and BDD harness (`W::owner`).

### 5. `crates/fava-publications/src/lib.rs` & `tests/bdd.rs`
- Update `Delivery.relay_for` and `FavaPublications::start_delivery` to take `impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static`.
- In `start_sends()`, pass `record.session` to `(delivery.relay_for)(relay.clone(), record.session)`.
- Update unit tests (`open_with_delivery` + 2 direct sites) and BDD harness (`W::start_delivery_now`).

### 6. `crates/fava/src/lib.rs`
- Update the two `relay_for` closures in `Fava::new` (`:211`, `:224`) to forward `account` into `relays.relay(url, account)`.

### 7. `examples/fava-repl/`
- `modules/fava_relay/mod.rs`: bind `Relay::authentication()`.
- `modules/fava_relay_pools.rs`: update `pool_view` to `Live<Arc<[Relay]>>`, watch `Relay::authentication()`, keep REPL `pool.relay(url)` accepting optional 2nd account arg (default `None`) so all `.fava` scripts stay green.
- `modules/fava_relay/relay_cards.rs` & `src/value.rs`: adapt `PoolCard` / `RelayCard` / JSON rendering to `Arc<[Relay]>` and show `RelayAuthState` badge.

### 8. Spec Reconciliation
- Update `docs/specs/relays.md`, `docs/specs/authentication.md`, and `specs/crates/fava-relay-pools/spec.md` to match the single-socket `Relay` + pool-owned multi-`Relay` architecture.

## Complexity Tracking

Zero Constitution violations.
