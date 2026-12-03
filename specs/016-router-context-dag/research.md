# Research & Design Decisions: Strict Bottom-Up Runtime DAG (`RouterContext` & `AuthContext`)

## 1. Observed Ownership Cycle & Related Workarounds

1. **Closed strong `Arc` cycle (`Fava` <-> `OutboxRouter`)**:
   `Fava` (`crates/fava/src/lib.rs:288-290`) -> `Arc<fava::Inner>` (`:58-71`) -> `FavaRouting` (`crates/fava-routing/src/lib.rs:461-463`) -> `Arc<Owner>` -> `Routers` -> `Arc<OutboxRouter>` (`crates/routers/outbox/src/lib.rs:25-27`) -> `Arc<outbox::Shared>` (`:275-282`) -> `Fava` (`:276`).
   Although `run_held` only captures `Weak<Shared>`, `OutboxRouter::Shared` itself holds a strong `Fava` clone, so `Arc<fava::Inner>` never reaches strong count 0 when the app drops its `Fava` handles. `OutboxRouter::Shared::drop` never runs, held cache-watch tasks stay alive, `FavaEvents`'s OS worker thread never exits, and `EventStore`'s OS writer thread never exits.
2. **`FavaSubscriptions` coupling to `FavaRouting`**:
   `FavaSubscriptions` (`crates/fava-subscriptions/src/lib.rs:495-500`) stores `routing: FavaRouting`, and `subscribe` (`:654-670`) unconditionally moves a clone of `self.routing` into the spawned refilter task even when `!scope.uses_routers()`. Because of that, giving a router access to `FavaSubscriptions` would recreate the cycle through `FavaRouting`, and fixed-relay subscriptions needlessly retain `FavaRouting`.
3. **Post-build auth-policy mutation & `AcceptUserRelays` `Weak<Inner>`**:
   `FavaRelayPools` (`crates/fava-relay-pools/src/lib.rs:26, 108-114`) stores `auth_policies` inside a `Mutex` and exposes `install_auth_policies(...)` solely because `FavaBuilder::build` builds `FavaRelayPools` before `Fava`, then passes `&Fava` to `PreparedAuthPolicy::new`. `AcceptUserRelays` (`crates/fava/src/auth.rs:64-75`) works around the resulting `Fava -> FavaRelayPools -> AcceptUserRelays -> Fava` cycle by holding `Weak<Inner>`.
4. **Prior consolidation (commit `7d420545`, 2026-12-02)**:
   `Fava` is already consolidated into a single `Arc<Inner>` assembled via `Fava::builder(...).build()?` (`subscriptions`, `publications`, and immutable `encryption_store` already live in `Inner`; `with_recent_check_capacity` and `with_encryption_store` are already removed).

## 2. User Clarification & Selection of Option B

- **2026-12-03 09:50 UTC** (Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`):
  > *"yeah, I think routers shouldnt need to ever use other routes; what I wanted was for routers to not need to reimplement access to cache, live subscriptions, talking to relays; all the underlying machinery that comes from fava-events,observations,subscriptions,cache etc etc"*
- **2026-12-03 10:06 UTC** (same session):
  The user selected **Option B** over adding `WeakFava`: keep `RouterContext` and `PreparedRouter` in `fava` (zero new crates) and assemble owners in a strict bottom-up runtime DAG.

## 3. Architectural Decision (Option B)

- **Decision**:
  1. **`fava-subscriptions`**: Remove `routing: FavaRouting` from `FavaSubscriptions` and `FavaSubscriptionsBuilder` (`FavaSubscriptions::builder(relay_for, settled)`). Share one internal `subscribe_with(input, routing: Option<FavaRouting>)` between `subscribe(input, routing: &FavaRouting)` (passing `input.scope.uses_routers().then(|| routing.clone())`) and `subscribe_unrouted(input)` (passing `None`). Fixed-relay and unrouted refilter tasks capture `routing: Option<FavaRouting> = None` and never retain `FavaRouting`.
  2. **`fava-relay-pools`**: Add `FavaRelayPoolsBuilder::auth_policies(impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>) -> Self` (matching `RelayBuilder::auth_policies`, default empty `Arc::from([])`), make `Inner::auth_policies` immutable (`Arc<[Arc<dyn AuthenticationPolicy>]>`), and delete `FavaRelayPools::install_auth_policies` and its `Mutex`.
  3. **`fava` (`AuthContext` + `PreparedAuthPolicy` + `AcceptUserRelays`)**: Introduce `AuthContext` (`#[derive(Clone)]`, exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, and read-only `session() -> Live<Option<Session>>`), change `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P`, and store `observations` + `session` directly in `AcceptUserRelays` (deleting `Weak<Inner>`).
  4. **`fava` (`RouterContext` + `PreparedRouter` + `SubscribeOps`/`PublishOps`)**: Introduce `RouterContext` (`#[derive(Clone)]`, exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, `pool() -> FavaRelayPools`, read-only `session() -> Live<Option<Session>>`, and `subscribe(...) -> SubscribeBuilder`), change `PreparedRouter::new` to `Fn(&RouterContext) -> R`, and split `Ops` into `SubscribeOps { subscriptions, observations, routing: Option<FavaRouting>, session: Live<Option<Session>> }` and `PublishOps { publications, session: Live<Option<Session>> }`. `Fava::subscribe` passes `routing: Some(...)`; `RouterContext::subscribe` passes `routing: None`.
  5. **Strict bottom-up build order in `FavaBuilder::build`**:
     - Layer 0–1: open `publications = FavaPublications::open(publication_store)?`; build `events = FavaEvents::new(event_cache)`, `observations = FavaObservations::new(events.clone())`, `session = Value::new(None)`, `current_pubkey = Value::new(None)`; wire publication callbacks, call `publications.restore_events()`, wait on `input.settled`.
     - Layer 2: build `AuthContext`, evaluate `auth_policies`.
     - Layer 3: build `relays = self.pool.auth_policies(policies).build(input)`.
     - Layer 4: build `subscriptions = FavaSubscriptions::builder(relay_for, settled)[.recent_check_capacity(...)].build()`.
     - Layer 5: build `RouterContext`, fold `routers` into `Routers`.
     - Layer 6: create `routing = FavaRouting::new(); routing.install(routers);`.
     - Layer 7: call `publications.start_delivery(routing.clone(), relay_for)`.
     - Layer 8: construct `Fava { inner: Arc::new(Inner { ... }) }`.
  6. **`fava-router-outbox`**: Store `ctx: RouterContext` in `OutboxRouter::Shared` instead of `Fava`, calling `self.shared.ctx.subscribe(...)`.
- **Rationale**:
  - Eliminates the cycle structurally in the type graph instead of hiding a cycle behind runtime `Weak::upgrade()` checks; also eliminates `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>`.
  - Enforces the user's 2026-12-03 ruling at compile time: routers reuse `SubscribeBuilder`, `FavaEvents`, `FavaObservations`, and `FavaRelayPools`, and can never invoke routing (even accidentally) or look up other routers during construction.
  - Unblocks Plan `007-restore-router-hints` with `ctx.events()` for zero-argument `RelayHints::build()`.
  - Zero new crates and zero new dependencies.
- **Alternatives considered**:
  - **`WeakFava` handle**: Rejected — preserves a cyclic architecture hidden behind runtime `Weak::upgrade()` fallbacks, leaves `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>` intact, and still lets routers accidentally invoke routing.
  - **Extracting a separate `fava-router-context` crate**: Rejected — unnecessary crate sprawl; `RouterContext` wraps `fava::SubscribeBuilder` cleanly inside `fava` with zero extra crates.

## 4. Drop Trace & Interactive Auth Policy Note

- **Drop trace**:
  1. When all external `Fava` handles (and any active `Route` / `OutboxRouter` handle) drop, `Arc<fava::Inner>` reaches strong count 0 **synchronously**.
  2. `Inner::publications` drops (dropping its `FavaRouting` clone), then `Inner::routing` drops -> `Routers` drops -> `OutboxRouter::Shared` reaches strong count 0 **synchronously** (`run_held` tasks hold only `Weak<Shared>`).
  3. `OutboxRouter::Shared::drop` aborts every `Entry::held` `AbortHandle`.
  4. As Tokio polls the aborted `run_held` tasks, their held `Subscription`s (`Observation` + unrouted `RelayRequests`) drop; `Inner::subscriptions`, `Inner::relays` (`FavaRelayPools` + `Relay`s + `AcceptUserRelays`), and `Inner::observations` drop; every `mpsc::Sender` to `FavaEvents`'s worker closes, so the `FavaEvents` OS worker thread exits, drops `Arc<dyn EventCache>`, and `EventStore`'s writer thread exits.
  *(Note: teardown while a publication delivery task is still parked/retrying is closed separately in Plan `008-publications-terminal-and-durability`.)*
- **Logged-out sign-in BDD test (`crates/fava/tests/bdd.rs:2108-2132`)**:
  The existing Cucumber step `assemble_logged_out_signin_policy` previously captured `fava.clone()` inside `PreparedAuthPolicy::new` to call `fava.log_in(signer)` when an anonymous NIP-42 challenge arrived. Under Option B, `AuthContext::session()` is strictly read-only (`Live<Option<Session>>`), so the test step is updated to model real app interactive sign-in: the policy signals an app-side oneshot/task (matching `assemble_interactive_oneshot_policy` right below it), which calls `fava.log_in(signer)` and unblocks the policy's decision without retaining any cycle inside `FavaRelayPools`.
