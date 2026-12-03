# Implementation Plan: Strict Bottom-Up Runtime DAG (`RouterContext` & `AuthContext`)

- **Branch**: `016-router-context-dag`
- **Date**: 2026-12-03
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Eliminate the `Fava`–`OutboxRouter` strong `Arc` ownership cycle, post-build `FavaRelayPools` auth-policy mutation, `AcceptUserRelays`'s `Weak<Inner>` workaround, and fixed-relay refilter `FavaRouting` retention by implementing Option B's strict bottom-up runtime DAG across `fava-subscriptions`, `fava-relay-pools`, `fava`, and `fava-router-outbox`:

1. Remove stored `FavaRouting` from `FavaSubscriptions` (`FavaSubscriptions::builder(relay_for, settled)`), split `subscribe(input, routing: &FavaRouting)` and `subscribe_unrouted(input)` over one shared `subscribe_with(input, routing: Option<FavaRouting>)`, and capture `routing: Option<FavaRouting>` in the refilter task only when `scope.uses_routers()` is true.
2. Add build-time `FavaRelayPoolsBuilder::auth_policies(...)`, make `FavaRelayPools`'s auth policy chain immutable, and delete `FavaRelayPools::install_auth_policies` and its `Mutex`.
3. Introduce `AuthContext` (`events()`, `observations()`, read-only `session()`) in `fava`, change `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P`, and store `observations` + `session` directly in `AcceptUserRelays` (deleting `Weak<Inner>`).
4. Introduce `RouterContext` (`events()`, `observations()`, `pool()`, read-only `session()`, unrouted `subscribe(...)`) in `fava`, change `PreparedRouter::new` to `Fn(&RouterContext) -> R`, split `Ops` into `SubscribeOps` and `PublishOps`, and reorder `FavaBuilder::build` strictly bottom-up.
5. Switch `fava-router-outbox` (`Shared.ctx`) from `Fava` to `RouterContext` and verify full cycle-free teardown.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava-subscriptions`, `fava-relay-pools`, `fava`, `fava-router-outbox` |
| Dependencies added | None (zero new crates, zero new `Cargo.toml` / `BUILD.bazel` deps) |
| Public API changes | `fava-subscriptions`: `FavaSubscriptions::builder(relay_for, settled)` drops `routing`, `subscribe(input, routing: &FavaRouting)`, add `subscribe_unrouted(input)`; `fava-relay-pools`: add `FavaRelayPoolsBuilder::auth_policies(...)`, delete `FavaRelayPools::install_auth_policies`; `fava`: add `AuthContext` and `RouterContext`, change `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P` and `PreparedRouter::new` to `Fn(&RouterContext) -> R` |
| Downstream plans unblocked | Plan `006-outbox-router-correctness` (Slices 2–4) and Plan `007-restore-router-hints` (zero-arg `RelayHints::build()` reading `RouterContext::events()`) |
| Validation | Unit, integration, BDD, and doctest suites across `fava-subscriptions`, `fava-relay-pools`, `fava`, `fava-router-outbox`, plus `tools/bazelw build //...` and `cargo test` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly implements the user's 2026-12-03 09:50 & 10:06 UTC rulings (Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`; recorded in `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/routing.md` A39, `docs/specs/fava.md` A58, `docs/specs/subscriptions.md` A51, `docs/specs/relays.md` A66, `docs/specs/authentication.md` A1/A19): routers reuse underlying machinery without invoking routing, keeping `RouterContext` and `PreparedRouter` in `fava` with a strict bottom-up runtime DAG instead of `WeakFava`. |
| II. One Owner per Concern | Every owner sits strictly below its consumers: `fava-relay-pools` receives immutable auth policies at build time, `fava-subscriptions` owns relay demand and recent-check memory without holding `FavaRouting`, `fava` assembles the DAG via `AuthContext` and `RouterContext`, and `fava-router-outbox` holds only `RouterContext`. |
| III. One Way to Do a Thing | `RouterContext::subscribe` reuses `fava`'s exact `SubscribeBuilder` (`.use_relays(false)`, `.only_on_relays(...)`, callbacks, nested `LiveQuery`) over `FavaSubscriptions`'s single shared `subscribe_with` implementation (`routing: None`), with zero router-only lookup trait or parallel subscription path. |
| IV. Build the Smallest Sound Design | Zero new crates, zero new dependencies, zero `fava-routing` trait changes, zero `WeakFava`, and zero `Weak<Inner>` in `AcceptUserRelays`. |
| V. Prefer Clean Breaks to Technical Debt | Removes `FavaRelayPools::install_auth_policies` (and its `Mutex`), removes `AcceptUserRelays`'s `Weak<Inner>`, removes `FavaSubscriptions`'s stored `FavaRouting`, and updates all in-repo callers/tests cleanly with zero compatibility shims. |

All five constitution principles pass.

## Planned Code Changes

### 1. `fava-subscriptions` — Remove Stored `FavaRouting` & Add `subscribe_unrouted`

- **`crates/fava-subscriptions/src/lib.rs`**:
  - Remove `routing: FavaRouting` from `FavaSubscriptions` and `FavaSubscriptionsBuilder`.
  - Change `FavaSubscriptions::builder(relay_for: Arc<RelayFor>, settled: EventSettledCallback) -> FavaSubscriptionsBuilder`.
  - Extract private `fn subscribe_with(&self, input: SubscribeInput, routing: Option<FavaRouting>) -> RelayRequests`:
    - `pub fn subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests` passes `input.scope.uses_routers().then(|| routing.clone())`.
    - `pub fn subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests` passes `None`.
  - In `subscribe_with`, initialize `route` from `routing.as_ref().filter(|_| !current.is_empty())` and move `routing: Option<FavaRouting>` into the refilter task so neither `subscribe_unrouted` nor fixed-relay `subscribe` (`!scope.uses_routers()`) retains a `FavaRouting` clone.
  - Update doctests and unit tests in `crates/fava-subscriptions/src/lib.rs`, and add tests verifying `subscribe_unrouted` never consults routing and fixed-relay `subscribe` does not retain `FavaRouting` in its refilter task.
- **`crates/fava-subscriptions/tests/bdd.rs`**:
  - Update `FavaSubscriptions::builder` and `subscribe` call sites to the new two-argument builder and `subscribe(input, &self.routing)`.
- **`crates/fava-subscriptions/README.md`**:
  - Update builder/subscribe signatures, examples, and `subscribe_unrouted` documentation.

### 2. `fava-relay-pools` — Build-Time Immutable Auth Policies

- **`crates/fava-relay-pools/src/lib.rs`**:
  - Add `auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>` to `FavaRelayPoolsBuilder` (default empty `Arc::from([])`) with `#[must_use] pub fn auth_policies(mut self, policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>) -> Self`.
  - Change `Inner::auth_policies` from `Mutex<Arc<[Arc<dyn AuthenticationPolicy>]>>` to immutable `Arc<[Arc<dyn AuthenticationPolicy>]>`, passing `Arc::clone(&self.inner.auth_policies)` into `Relay::builder(...).auth_policies(...)`.
  - Delete `FavaRelayPools::install_auth_policies`.
  - Update `installed_auth_policy_authenticates_over_nip42_and_splits_pool_for_other_accounts` (and any other pool tests) to pass `.auth_policies(Arc::from([policy]))` on `FavaRelayPools::builder(...)`.
- **`crates/fava-relay-pools/README.md`**:
  - Document `FavaRelayPoolsBuilder::auth_policies(...)` as the build-time policy setter.

### 3. `fava` — `AuthContext`, `AcceptUserRelays`, `RouterContext`, `SubscribeOps`/`PublishOps`, and Bottom-Up `FavaBuilder::build`

- **`crates/fava/src/auth.rs`**:
  - Define `#[derive(Clone)] pub struct AuthContext { events: FavaEvents, observations: FavaObservations, session: Live<Option<Session>> }` with `pub(crate) fn new(...)`, `pub fn events(&self) -> FavaEvents`, `pub fn observations(&self) -> FavaObservations`, and `pub fn session(&self) -> Live<Option<Session>>`.
  - Change `BuildPolicy` and `PreparedAuthPolicy::new` to take `&AuthContext` instead of `&Fava`.
  - Change `AcceptUserRelays` to store `{ observations: FavaObservations, session: Live<Option<Session>> }` directly, deleting `Weak<Inner>` and `inner.upgrade()?`.
  - Update unit tests in `crates/fava/src/auth.rs` to build `AuthContext` directly, verify `AcceptUserRelays` resolves signers against live `session` updates, and verify `Fava::inner` drops immediately with `AcceptUserRelays::prepare()` installed.
- **`crates/fava/src/lib.rs`**:
  - Re-export `AuthContext` (`pub use auth::{AcceptUserRelays, AuthContext, PreparedAuthPolicy};`).
  - Define `#[derive(Clone)] pub struct RouterContext { events: FavaEvents, observations: FavaObservations, pool: FavaRelayPools, subscriptions: FavaSubscriptions, session: Live<Option<Session>> }` with `events()`, `observations()`, `pool()`, `session()`, and `subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder`.
  - Change `Build` and `PreparedRouter::new` to take `&RouterContext` instead of `&Fava`.
  - Split `Ops` into:
    - `SubscribeOps { subscriptions: FavaSubscriptions, observations: FavaObservations, routing: Option<FavaRouting>, session: Live<Option<Session>> }`
    - `PublishOps { publications: FavaPublications, session: Live<Option<Session>> }`
    and update `Settings::resolve` / `Settings::session_now` to read `&Live<Option<Session>>`.
  - In `SubscribeBuilder::start_inner`: call `ops.subscriptions.subscribe(input, routing)` when `ops.routing` is `Some(routing)` and `ops.subscriptions.subscribe_unrouted(input)` when `None`.
  - Reorder `FavaBuilder::build` strictly bottom-up:
    1. Open `publications = FavaPublications::open(self.publication_store)?`; create `events`, `observations`, `session`, `current_pubkey`; wire publication callbacks, call `publications.restore_events()`, wait on `input.settled`.
    2. Build `auth_ctx = AuthContext::new(events.clone(), observations.clone(), session.live())`; evaluate `self.auth_policies` into `policies`.
    3. Build `relays = self.pool.auth_policies(policies).build(input)`.
    4. Build `subscriptions = FavaSubscriptions::builder(relay_for, settled)[.recent_check_capacity(...)].build()`.
    5. Build `router_ctx = RouterContext::new(events, observations.clone(), relays.clone(), subscriptions.clone(), session.live())`; fold `self.routers` into `Routers`.
    6. Create `routing = FavaRouting::new(); routing.install(routers);`.
    7. Start `publications.start_delivery(routing.clone(), move |url, account| pub_relays.relay(url, account))`.
    8. Wrap into `Fava { inner: Arc::new(Inner { ... }) }`.
  - Reconcile `crates/fava/src/lib.rs` unit tests (`router_is_none_inside_a_prepared_construction`, `routers_run_in_the_order_listed_and_a_subscription_made_while_building_is_routed`, `builder_shares_encryption_store_and_recent_check_capacity_with_router_clones`) and add tests verifying unrouted `ctx.subscribe(...)` never invokes routing and `fava::Inner` drops immediately when a router retains `RouterContext`.
- **`crates/fava/tests/bdd.rs`** & **`crates/fava/tests/features/assembly_and_session.feature`**:
  - Update `ordered_prepared_routers` and `assembly_and_session.feature` for `&RouterContext` (removing the obsolete `fava.router::<FirstRouter>()` inside build check).
  - Update `assemble_logged_out_signin_policy` in `crates/fava/tests/bdd.rs` to coordinate logged-out sign-in via an app-side channel/task holding `w.fava().clone()` (matching real app architecture and `assemble_interactive_oneshot_policy`) instead of capturing `&Fava` inside `PreparedAuthPolicy::new`.
- **`crates/fava/README.md`**:
  - Update `PreparedRouter::new(&RouterContext)`, `PreparedAuthPolicy::new(&AuthContext)`, and bottom-up build order description.

### 4. `fava-router-outbox` — Switch `Shared` to `RouterContext` & Verify Teardown

- **`crates/routers/outbox/src/lib.rs`**:
  - Replace `fava: Fava` in `Shared` with `ctx: RouterContext`.
  - Update `OutboxRouterBuilder::build` (`PreparedRouter::new(move |ctx| ...)`), `OutboxRouter::with_capacity(ctx: &RouterContext, ...)`, and all `self.shared.ctx.subscribe(...)` call sites in `open_for` and `Lookup::search`.
  - Update `a_route_naming_more_keys_than_the_capacity_keeps_every_key_for_the_next_route` (`:1091-1125`) to construct `OutboxRouter::with_capacity(ctx, 2, None)` through `Fava::builder(...).routers([PreparedRouter::new(|ctx| ...)]).build()` and retrieve it via `fava.router::<OutboxRouter>().unwrap()`.
  - Add teardown regression tests:
    1. Build `Fava` with `OutboxRouter::builder([indexer]).build()` and `AcceptUserRelays::prepare()`, open and drop a routed read populating held entries, drop `fava`, and verify `OutboxRouter::Shared` drops synchronously and `Arc::downgrade(&cache)` drops once aborted held tasks finish.
    2. Keep an `OutboxRouter` handle alive after dropping `fava`, verify calling `open` / `add` does not panic, then drop the `OutboxRouter` handle and verify `Shared` and `EventCache` release cleanly.
- **`crates/routers/outbox/README.md`**:
  - Update description of `OutboxRouter`'s retained handle from `Fava` to `RouterContext` and document clean teardown on `Fava` drop.

### 5. Spec Reconciliation

- **`docs/specs/fava.md`** (A58), **`docs/specs/routing.md`** (A39), **`docs/specs/subscriptions.md`** (A51), **`docs/specs/relays.md`** (A66), and **`docs/specs/authentication.md`** (A1/A19):
  - Mark each Option B assumption as `built` once implementation and validation pass.
