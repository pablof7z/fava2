# Feature Specification: Strict Bottom-Up Runtime DAG (`RouterContext` & `AuthContext`)

- **Feature Branch**: `016-router-context-dag`
- **Created**: 2026-12-03
- **Status**: Draft
- **Audit Reference**: [NMP vs `fava2` Architectural Audit](../../docs/notes/nmp-audit/README.md) (Part 4 verification log, item 1 — extracted from `006-outbox-router-correctness` Slice 1)
- **Specs Affected**: [`docs/specs/fava.md`](../../docs/specs/fava.md), [`docs/specs/routing.md`](../../docs/specs/routing.md), [`docs/specs/subscriptions.md`](../../docs/specs/subscriptions.md), [`docs/specs/relays.md`](../../docs/specs/relays.md), [`docs/specs/authentication.md`](../../docs/specs/authentication.md)

## Problem & Goal

`fava`, `fava-relay-pools`, `fava-subscriptions`, and `fava-router-outbox` currently form a closed strong `Arc` ownership cycle and rely on post-build mutation and weak back-references to keep the runtime assembled:

1. **Strong ownership cycle leaking threads and tasks**: `Fava` -> `Arc<fava::Inner>` -> `FavaRouting` -> `Routers` -> `Arc<OutboxRouter>` -> `Arc<outbox::Shared>` -> `Fava` is a closed strong cycle. Dropping an app's `Fava` handle never drops `fava::Inner`, `FavaPublications`, `FavaRouting`, `OutboxRouter::Shared` (or its held cache-watch tasks), `FavaRelayPools`, `FavaEvents`'s OS worker thread, or `EventStore`'s OS writer thread.
2. **`FavaSubscriptions` retains `FavaRouting` directly and captures it even on fixed-relay refilter tasks**: Because `FavaSubscriptions` stores `routing: FavaRouting`, routers cannot reuse `FavaSubscriptions` / `SubscribeBuilder` without recreating a cycle through `FavaRouting`, and fixed-relay subscriptions (`!scope.uses_routers()`) still retain a `FavaRouting` clone inside their spawned refilter task.
3. **Post-build auth-policy mutation and `Weak<Inner>` workaround**: `FavaRelayPools` exposes `install_auth_policies` behind a `Mutex` because `FavaBuilder::build` currently builds `FavaRelayPools` before `Fava`, then passes `&Fava` to `PreparedAuthPolicy::new` and forces `AcceptUserRelays` to hold `Weak<Inner>` to avoid forming a second cycle back into `Fava`.

Following the user's 2026-12-03 rulings (Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`, Option B):

- Routers never invoke routing; they reuse the underlying lower-layer machinery (`fava-events`, `fava-observations`, `fava-subscriptions`, `fava-relay-pools`, `SubscribeBuilder`) through `RouterContext` kept in `fava` (zero new crates, zero `WeakFava`).
- Auth policies are constructed with `&AuthContext` before `FavaRelayPools` is built and installed immutably via `FavaRelayPoolsBuilder::auth_policies(...)` (deleting `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>`).
- `FavaSubscriptions` sits below `FavaRouting` in the DAG, taking `&FavaRouting` only on `subscribe(input, routing)` (capturing it only when `scope.uses_routers()`) and providing `subscribe_unrouted(input)` for routers.
- `FavaBuilder::build` assembles every owner strictly bottom-up so every strong `Arc` edge points strictly downward.

### Out of Scope

- **Outbox router correctness fixes (Slices 2–4: publication recipient gating, cache-before-indexer backfill, LRU active-route pinning, live kind-10002 replacement, `RelayList::parse` dedup, indexer `CLOSED` vs `EOSE`, `#p` coverage, limited-filter narrowing, and `fava-profile` docs)**: Remain in Plan `006-outbox-router-correctness`.
- **Restoring `fava-router-hints`**: Tracked in Plan `007-restore-router-hints` (which consumes `RouterContext::events()` introduced here).
- **Drop-triggered abort of detached `FavaPublications` delivery tasks when a publication is still parked**: Tracked separately in Plan `008-publications-terminal-and-durability`.

## User Scenarios & Testing

### User Story 1 — `FavaSubscriptions` Below `FavaRouting` with Unrouted Entry Point and No Fixed-Relay Routing Capture (Priority: P1)

`FavaSubscriptions` owns relay demand and recent-check memory without storing a `FavaRouting` handle. Routed app subscriptions pass `&FavaRouting` into `FavaSubscriptions::subscribe(input, routing)`, while fixed-relay subscriptions (`!input.scope.uses_routers()`) and router subscriptions (`FavaSubscriptions::subscribe_unrouted(input)`) share the same internal implementation with `routing: None` and never retain `FavaRouting` in their refilter tasks.

**Why this priority**: Placing `FavaSubscriptions` structurally below `FavaRouting` is the prerequisite that lets routers reuse `SubscribeBuilder` and shared recent-check memory without forming a cycle through `FavaRouting`.

**Independent Test**: Unit-test and BDD-test `fava-subscriptions` with `FavaSubscriptions::builder(relay_for, settled)` verifying routed `subscribe(input, &routing)`, `subscribe_unrouted(input)` (even when `scope.uses_routers()` is true), and fixed-relay `subscribe(input, &routing)` where dropping external `FavaRouting` handles leaves zero `FavaRouting` references retained by the refilter task.

**Acceptance Scenarios**:

1. **Given** a `FavaSubscriptions` built via `FavaSubscriptions::builder(relay_for, settled).build()`, **When** a caller calls `subscribe(input, &routing)` with a routed scope (`scope.uses_routers() == true`), **Then** `FavaRouting` routes initial filters and subsequent refilters identically to prior behavior.
2. **Given** a `FavaSubscriptions` and a scope with `only_on_relays([relay])` (`scope.uses_routers() == false`), **When** `subscribe(input, &routing)` opens a subscription and its refilter task is running, **Then** the refilter task captures `routing: None` and holds no `FavaRouting` clone (dropping the caller's `FavaRouting` immediately drops any installed router).
3. **Given** a `FavaSubscriptions` and a default scope (`scope.uses_routers() == true`) with `on_relays([relay])` or empty relays, **When** `subscribe_unrouted(input)` is called and filters later change, **Then** routing is never consulted, recent-check memory / hooks / `close_on_eose` / refiltering work identically through the shared implementation, and no `FavaRouting` handle is held.

---

### User Story 2 — Build-Time `FavaRelayPools` Auth Policies and Cycle-Free `AuthContext` / `AcceptUserRelays` (Priority: P1)

`FavaRelayPoolsBuilder` accepts the ordered NIP-42 authentication policy chain at build time via `auth_policies(...)`, making `FavaRelayPools`'s policy chain immutable from construction and removing `FavaRelayPools::install_auth_policies` and its `Mutex`. `fava` introduces `AuthContext` (`events()`, `observations()`, read-only `session()`), evaluates `PreparedAuthPolicy::new(Fn(&AuthContext) -> P)` before building `FavaRelayPools`, and stores `observations` and `session` directly in `AcceptUserRelays` with zero `Weak<Inner>`.

**Why this priority**: Eliminates post-build mutation on `FavaRelayPools` and removes `AcceptUserRelays`'s `Weak<Inner>` cycle workaround so Layers 2–3 sit cleanly below `FavaSubscriptions`, `RouterContext`, and `Fava`.

**Independent Test**: Build `FavaRelayPools::builder(transport).auth_policies([policy]).build(input)` in `fava-relay-pools` tests; test `AcceptUserRelays` against `&AuthContext` directly in `crates/fava/src/auth.rs` and end-to-end in `crates/fava/tests/features/authentication.feature`; verify `fava::Inner` drops immediately when `Fava` is dropped with `AcceptUserRelays::prepare()` installed.

**Acceptance Scenarios**:

1. **Given** `FavaRelayPools::builder(transport).auth_policies(policies).build(input)`, **When** pooled relays are created for NIP-42 challenging relays, **Then** every created `Relay` inherits that immutable policy chain from construction, and `FavaRelayPools::install_auth_policies` no longer exists.
2. **Given** `Fava::builder(...).auth_policies([AcceptUserRelays::prepare(), Decline.into()]).build()?`, **When** `FavaBuilder::build` runs, **Then** each `PreparedAuthPolicy` receives `&AuthContext` (`events()`, `observations()`, read-only `session() -> Live<Option<Session>>`) before `FavaRelayPools::build` runs, and `AcceptUserRelays` stores `observations` and `session` directly without `Weak<Inner>`.
3. **Given** a `Fava` instance assembled with `AcceptUserRelays::prepare()`, **When** all external `Fava` handles drop, **Then** `fava::Inner` drops immediately with zero reference cycle, while an `AcceptUserRelays` policy constructed directly from an `AuthContext` still decides NIP-42 challenges using its `observations` and `session` handles.

---

### User Story 3 — `RouterContext`, Strict Bottom-Up `FavaBuilder::build`, and Acyclic `OutboxRouter` Teardown (Priority: P1)

`fava` introduces `RouterContext` (`events()`, `observations()`, `pool()`, read-only `session()`, and unrouted `subscribe(...) -> SubscribeBuilder`), updates `PreparedRouter::new` to `Fn(&RouterContext) -> R`, splits `SubscribeOps` (`routing: Option<FavaRouting>`) from `PublishOps`, and assembles owners strictly bottom-up in `FavaBuilder::build`. `fava-router-outbox` stores `RouterContext` instead of `Fava`, breaking the closed strong `Arc` cycle so dropping `Fava` immediately tears down `fava::Inner`, `FavaPublications`, `FavaRouting`, `OutboxRouter::Shared` (aborting all held cache-watch tasks), `FavaRelayPools`, `FavaEvents`'s worker thread, and `EventStore`'s writer thread.

**Why this priority**: Structurally eliminates the thread/task/FD leak on `Fava` teardown and enforces at compile time that routers reuse lower-layer machinery without ever invoking routing.

**Independent Test**: Assemble `Fava` with `OutboxRouter::builder([indexer]).build()` and `AcceptUserRelays::prepare()`, open and drop a routed subscription that spawns held per-pubkey tasks, drop `fava`, and assert `fava::Inner` and `OutboxRouter::Shared` drop synchronously, held tasks terminate, and `Arc::downgrade(&cache)` drops once aborted tasks finish.

**Acceptance Scenarios**:

1. **Given** a `Fava` instance with `OutboxRouter` and `AcceptUserRelays` installed and cached relay-list entries holding per-pubkey cache-watch tasks, **When** all app `Fava` handles and active routes/subscriptions are dropped, **Then** `fava::Inner`, `FavaPublications`, `FavaRouting`, and `OutboxRouter::Shared` drop immediately, `OutboxRouter`'s `Shared::drop` aborts every held task, and once aborted tasks finish, `FavaRelayPools`, `FavaEvents`'s worker thread, and `EventStore`'s writer thread exit with zero leaked references.
2. **Given** a router built through `PreparedRouter::new(|ctx: &RouterContext| ...)` calling `ctx.subscribe(...)` (with `.use_relays(false)`, `.only_on_relays([relay])`, or no relay chaining at all), **When** that subscription starts and refilters, **Then** it reuses `fava`'s `SubscribeBuilder` and `FavaSubscriptions`'s shared `recent_check_capacity` memory without ever invoking `FavaRouting` or retaining a `FavaRouting` handle.
3. **Given** an `OutboxRouter` handle retrieved via `fava.router::<OutboxRouter>()` and kept alive after `fava` is dropped, **When** `fava` drops, **Then** `fava::Inner`, `FavaPublications`, and `FavaRouting` still drop immediately (the router holds only `RouterContext`), and calling `open` or `add` on that handle does not panic; once that handle drops too, `Shared::drop` aborts all held tasks and lower layers release cleanly.
4. **Given** `Fava::builder(...).routers([first, second]).build()?`, **When** `FavaBuilder::build` runs, **Then** routers are constructed in list order with `&RouterContext` (after `FavaEvents`, `FavaObservations`, `AuthContext`/`auth_policies`, `FavaRelayPools`, and `FavaSubscriptions`, and before `FavaRouting::install` and `publications.start_delivery`), and `fava.router::<R>()` returns the installed handle afterward.

---

### Edge Cases

- **Router calling `ctx.subscribe(...)` without explicit relays**: Because `RouterContext::subscribe` sets `routing: None` on `SubscribeOps`, omitting `.use_relays(false)` or `.only_on_relays(...)` still never invokes routing (it observes the cache with zero relay REQs and cannot recurse or form a cycle).
- **Fixed-relay `Fava::subscribe(...).only_on_relays([r])` refilter task**: `FavaSubscriptions::subscribe(input, routing)` passes `input.scope.uses_routers().then(|| routing.clone())`, so fixed-relay app subscriptions never hold a `FavaRouting` clone in their refilter task either.
- **Read-only session access on `RouterContext` and `AuthContext`**: Both `RouterContext::session()` and `AuthContext::session()` return `Live<Option<Session>>` (never `Value<Option<Session>>`), so neither routers nor auth policies can mutate the logged-in session or bypass `Fava::log_in` / `Fava::log_out`.
- **Interactive logged-out sign-in auth policy in apps/BDD**: Because `AuthContext` does not expose `Fava::log_in`, an app-level interactive policy that triggers sign-in upon receiving an anonymous NIP-42 challenge coordinates with the app layer (which holds `Fava`, e.g., via a oneshot/channel, matching `assemble_interactive_oneshot_policy`), never via a cyclic `&Fava` capture inside `PreparedAuthPolicy::new`.
- **Reconciling pre-Option-B `PreparedRouter::new` tests in `fava`**: Existing tests (`router_is_none_inside_a_prepared_construction`, `routers_run_in_the_order_listed_and_a_subscription_made_while_building_is_routed`, `builder_shares_encryption_store_and_recent_check_capacity_with_router_clones`, and `assembly_and_session.feature` line 11) that called `fava.router::<R>()`, `fava.decrypt(...)`, or opened a routed `fava.subscribe(...)` inside `PreparedRouter::new` are updated because `RouterContext` eliminates those paths at compile time (`FavaRouting` does not exist yet while routers are being built).

## Requirements

### Functional Requirements

- **FR-001**: `fava-subscriptions` MUST stop storing `FavaRouting` (`FavaSubscriptions::builder(relay_for, settled)`), expose `FavaSubscriptions::subscribe(input, routing: &FavaRouting)` and `FavaSubscriptions::subscribe_unrouted(input)` over one shared internal `subscribe_with(input, routing: Option<FavaRouting>)` implementation, and MUST NOT retain a `FavaRouting` handle in its refilter task for `subscribe_unrouted` or when `!input.scope.uses_routers()`.
- **FR-002**: `fava-relay-pools` MUST add `FavaRelayPoolsBuilder::auth_policies(impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>) -> Self` (default empty `Arc::from([])`), store `auth_policies` immutably on `FavaRelayPools` (removing its internal `Mutex`), and delete `FavaRelayPools::install_auth_policies`.
- **FR-003**: `fava` MUST introduce `#[derive(Clone)] pub struct AuthContext` (`events() -> FavaEvents`, `observations() -> FavaObservations`, read-only `session() -> Live<Option<Session>>`), re-export `AuthContext` from `fava`, change `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P`, and update `AcceptUserRelays` to hold `observations: FavaObservations` and `session: Live<Option<Session>>` directly (deleting `Weak<Inner>`).
- **FR-004**: `fava` MUST introduce `#[derive(Clone)] pub struct RouterContext` (`events() -> FavaEvents`, `observations() -> FavaObservations`, `pool() -> FavaRelayPools`, read-only `session() -> Live<Option<Session>>`, and unrouted `subscribe(filters) -> SubscribeBuilder`), change `PreparedRouter::new` to `Fn(&RouterContext) -> R`, and split `Ops` into `SubscribeOps` (with `routing: Option<FavaRouting>` and read-only `session: Live<Option<Session>>`) and `PublishOps` (with `publications` and read-only `session: Live<Option<Session>>`) so `Fava::subscribe` calls `FavaSubscriptions::subscribe` and `RouterContext::subscribe` calls `FavaSubscriptions::subscribe_unrouted`.
- **FR-005**: `FavaBuilder::build` MUST assemble owners strictly bottom-up (`publications` open -> `events`/`observations`/`session`/`current_pubkey` + restored events -> `AuthContext` + `auth_policies` -> `FavaRelayPools` -> `FavaSubscriptions` -> `RouterContext` + `Routers` -> `FavaRouting::install` -> `publications.start_delivery` -> `Fava`) with zero new crates, zero `WeakFava`, and zero strong cycles.
- **FR-006**: `fava-router-outbox` MUST store `ctx: RouterContext` in `Shared` instead of `Fava`, calling `self.shared.ctx.subscribe(...)`, so dropping all `Fava` handles immediately drops `fava::Inner`, `FavaPublications`, `FavaRouting`, and `OutboxRouter::Shared` (aborting all held tasks) and releases `EventCache` and worker threads cleanly.
- **FR-007**: Crate READMEs (`fava`, `fava-relay-pools`, `fava-subscriptions`, `fava-router-outbox`) and specs (`docs/specs/{fava,routing,subscriptions,relays,authentication}.md`) MUST be updated so A58, A39, A51, A66, and A1/A19 reflect the implemented strict bottom-up DAG.

### Key Entities

- **`AuthContext`** (`fava`): `Clone` lower-layer context passed to `PreparedAuthPolicy::new` exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, and read-only `session() -> Live<Option<Session>>`.
- **`RouterContext`** (`fava`): `Clone` lower-layer context passed to `PreparedRouter::new` exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, `pool() -> FavaRelayPools`, read-only `session() -> Live<Option<Session>>`, and unrouted `subscribe(...) -> SubscribeBuilder`.
- **`SubscribeOps` / `PublishOps`** (`fava`, private): Split operation handles replacing `Ops` so `SubscribeBuilder` can run either routed (`routing: Some(FavaRouting)`) or unrouted (`routing: None`) without carrying `FavaPublications` or mutable `Value<Option<Session>>`.

## Success Criteria

- **SC-001**: Dropping `Fava` after opening and dropping routed reads/publications with `OutboxRouter` and `AcceptUserRelays` installed immediately drops `fava::Inner`, `FavaPublications`, `FavaRouting`, and `OutboxRouter::Shared`, aborts all held outbox tasks, and releases `EventCache` and worker threads cleanly — with zero `WeakFava`, zero `Weak<Inner>` in `AcceptUserRelays`, and no `FavaRelayPools::install_auth_policies`.
- **SC-002**: `FavaSubscriptions::subscribe_unrouted` and fixed-relay `FavaSubscriptions::subscribe` (`!scope.uses_routers()`) never invoke or retain `FavaRouting` in their refilter tasks, while `RouterContext::subscribe` reuses `fava`'s `SubscribeBuilder` and shared `recent_check_capacity`.
- **SC-003**: Keeping an `OutboxRouter` handle alive after dropping `Fava` still allows `fava::Inner`, `FavaPublications`, and `FavaRouting` to drop immediately without panicking on `open`/`add`, and dropping that handle aborts all held tasks cleanly.
- **SC-004**: All affected crate test, BDD, and doctest suites (`fava`, `fava-relay-pools`, `fava-subscriptions`, `fava-router-outbox`) and workspace builds pass cleanly under both `tools/bazelw test` and `cargo test`, and `docs/specs/{fava,routing,subscriptions,relays,authentication}.md` mark the Option B assumptions built.
