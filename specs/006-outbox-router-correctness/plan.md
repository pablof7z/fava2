# Implementation Plan: Outbox Router Correctness and Routing Hygiene

- **Branch**: `006-outbox-router-correctness`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land eleven focused, verified correctness fixes across `fava`, `fava-relay-pools`, `fava-subscriptions`, `fava-routing`, `fava-router-outbox`, `fava-router-fallback`, and `fava-profile` documentation: eliminate the `OutboxRouter` ownership cycle (and post-build auth-policy mutation) via Option B's strict bottom-up runtime DAG (`RouterContext`, `AuthContext`, unrouted `FavaSubscriptions`, build-time `FavaRelayPoolsBuilder::auth_policies`), gate `kind:3` / `10000..=19999` / `>= 5` `p`-tag inbox fan-out and NIP-22 `"P"` recipients in `fava-routing::recipients`, backfill local cache before indexer queries with active-route LRU pinning, fix live kind-10002 replacement in `pick_relays`, deduplicate `RelayList::parse`, stop caching indexer `CLOSED` as `State::NoList`, align `#p`-only read handoff and limited-filter narrowing between `fava-router-outbox` and `fava-router-fallback`, and correct `fava-profile`'s stale documentation.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava`, `fava-relay-pools`, `fava-subscriptions`, `fava-routing`, `fava-router-outbox`, `fava-router-fallback`, `fava-profile` (docs only) |
| Dependencies added | None |
| Public API changes | `fava`: add `RouterContext` and `AuthContext`, change `PreparedRouter::new` to `Fn(&RouterContext) -> R` and `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P`; `fava-relay-pools`: add `FavaRelayPoolsBuilder::auth_policies(...)`, remove `FavaRelayPools::install_auth_policies`; `fava-subscriptions`: remove `routing` from `FavaSubscriptions::builder(relay_for, settled)`, change `subscribe(input, routing: &FavaRouting)` and add `subscribe_unrouted(input)` |
| Independence from other plans | Completely self-contained (Plan `007-restore-router-hints` builds cleanly on `RouterContext::events()` once this lands) |
| Validation | Unit, integration, BDD, and doctest suites across all seven crates under `tools/bazelw test` and `cargo test` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly enforces verbatim user rulings: routers reusing underlying machinery without routing and selecting Option B (`2026-12-03` 09:50 & 10:06 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`; recorded in `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/routing.md` A39, `docs/specs/fava.md` A58), kind `3` / `10xxx`–`1xxxx` / `>= 5` `p`-tag inbox exclusion (`2026-12-03` 09:08 UTC; A36–A38), cache-before-indexer (`docs/specs/routing.md` A15), `CLOSED` retryability (A15/A27), and the 2026-11-06 deferral of indexer reads. Leaves empty-indexer `routing_finished` (A27/A29/A31) untouched for an owner decision. |
| II. One Owner per Concern | Strict bottom-up DAG keeps every owner strictly below its consumers: `fava-relay-pools` takes immutable auth policies at build time, `fava-subscriptions` owns relay demand without holding `FavaRouting`, `fava-routing::recipients` owns publication recipient selection once for both `fava-router-outbox` and `fava-router-fallback`, and `fava-router-outbox` owns eviction pinning, cache backfill, and indexer settlement. |
| III. One Way to Do a Thing | `RouterContext::subscribe` reuses `fava`'s exact `SubscribeBuilder` (`.use_relays(false)`, `.only_on_relays(...)`, callbacks, nested `LiveQuery`) over `FavaSubscriptions`'s single shared implementation (`routing: None`), with zero router-only lookup trait or parallel subscription path. |
| IV. Build the Smallest Sound Design | Zero new crates, zero new dependencies, zero `fava-routing` trait changes, zero `WeakFava`, zero `Weak<Inner>` in `AcceptUserRelays`, and no speculative refactors (shared kind-10002 watch and `fava-relay-list` remain out of scope). |
| V. Prefer Clean Breaks to Technical Debt | Removes `FavaRelayPools::install_auth_policies` (and its `Mutex`), removes `AcceptUserRelays`'s `Weak<Inner>`, removes `FavaSubscriptions`'s stored `FavaRouting`, removes `if filter.limit.is_none()` guards, removes retired-relay overcounting, and removes permanent `NoList` caching on `CLOSED` with zero compatibility shims. |

All five constitution principles pass.

## Planned Code Changes

### 1. `fava-subscriptions`, `fava-relay-pools`, and `fava` — Strict Bottom-Up Runtime DAG (Option B)

- **`crates/fava-subscriptions/src/lib.rs`** (plus `tests/bdd.rs` and `README.md`):
  - Remove `routing: FavaRouting` from `FavaSubscriptions` and `FavaSubscriptionsBuilder`; `FavaSubscriptions::builder(relay_for, settled)` takes two arguments.
  - Extract shared internal `fn subscribe_with(&self, input: SubscribeInput, routing: Option<FavaRouting>) -> RelayRequests`:
    - `pub fn subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests` passes `input.scope.uses_routers().then(|| routing.clone())`.
    - `pub fn subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests` passes `None`.
  - In the spawned refilter task, hold `routing: Option<FavaRouting>` so `subscribe_unrouted` and `!scope.uses_routers()` never retain `FavaRouting`.
  - Update crate unit tests, doctests, `tests/bdd.rs`, and `README.md` to the new `builder` / `subscribe` signatures, and add a unit test verifying `subscribe_unrouted` and fixed-relay `subscribe` never consult or retain `FavaRouting`.
- **`crates/fava-relay-pools/src/lib.rs`** (plus `README.md`):
  - Add `auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>` to `FavaRelayPoolsBuilder` (default empty `Arc::from([])`) with `pub fn auth_policies(mut self, policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>) -> Self` (matching `RelayBuilder::auth_policies`).
  - Change `Inner::auth_policies` from `Mutex<Arc<[Arc<dyn AuthenticationPolicy>]>>` to immutable `Arc<[Arc<dyn AuthenticationPolicy>]>`, and delete `FavaRelayPools::install_auth_policies`.
  - Update `crates/fava-relay-pools/src/lib.rs` tests and `README.md` to use `FavaRelayPools::builder(...).auth_policies(...).build(input)`.
- **`crates/fava/src/auth.rs`**:
  - Define `#[derive(Clone)] pub struct AuthContext { events: FavaEvents, observations: FavaObservations, session: Live<Option<Session>> }` with `events(&self) -> FavaEvents`, `observations(&self) -> FavaObservations`, and `session(&self) -> Live<Option<Session>>`.
  - Change `BuildPolicy` and `PreparedAuthPolicy::new` to take `&AuthContext` instead of `&Fava`.
  - Change `AcceptUserRelays` to store `{ observations: FavaObservations, session: Live<Option<Session>> }` directly (deleting `Weak<Inner>` and its `upgrade()` check).
  - Update unit tests in `crates/fava/src/auth.rs` to test `AuthContext` directly and verify `Fava::inner` still drops immediately with `AcceptUserRelays::prepare()` installed.
- **`crates/fava/src/lib.rs`** (plus `tests/bdd.rs`, `tests/features/assembly_and_session.feature`, `README.md`):
  - Re-export `AuthContext` from `auth` and define `#[derive(Clone)] pub struct RouterContext { events: FavaEvents, observations: FavaObservations, pool: FavaRelayPools, subscriptions: FavaSubscriptions, session: Live<Option<Session>> }` with `events()`, `observations()`, `pool()`, `session()`, and `subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder`.
  - Change `Build` and `PreparedRouter::new` to take `&RouterContext` instead of `&Fava`.
  - Split `Ops` into `SubscribeOps { subscriptions, observations, routing: Option<FavaRouting>, session: Live<Option<Session>> }` and `PublishOps { publications, session: Live<Option<Session>> }`.
    - `Fava::subscribe` sets `routing: Some(self.inner.routing.clone())` -> `SubscribeBuilder::start_inner` calls `ops.subscriptions.subscribe(input, routing)`.
    - `RouterContext::subscribe` sets `routing: None` -> `SubscribeBuilder::start_inner` calls `ops.subscriptions.subscribe_unrouted(input)`.
  - Reorder `FavaBuilder::build` strictly bottom-up:
    1. Open `publications = FavaPublications::open(self.publication_store)?`; create `events`, `observations`, `session`, `current_pubkey`; attach publication callbacks, call `publications.restore_events()`, wait on `input.settled`.
    2. Build `AuthContext` and evaluate `self.auth_policies` into `policies`.
    3. Build `relays = self.pool.auth_policies(policies).build(input)`.
    4. Build `subscriptions = FavaSubscriptions::builder(relay_for, settled)[.recent_check_capacity(...)].build()`.
    5. Build `RouterContext` and fold `self.routers` into `Routers`.
    6. Create `routing = FavaRouting::new(); routing.install(routers);`.
    7. Start `publications.start_delivery(routing.clone(), relay_for)`.
    8. Wrap into `Fava { inner: Arc::new(Inner { ... }) }`.
  - Reconcile `crates/fava/src/lib.rs` unit tests (`router_is_none_inside_a_prepared_construction`, `routers_run_in_the_order_listed_and_a_subscription_made_while_building_is_routed`, `builder_shares_encryption_store_and_recent_check_capacity_with_router_clones`) and `crates/fava/tests/bdd.rs` / `crates/fava/tests/features/assembly_and_session.feature` for `&RouterContext` (verifying build order, unrouted `ctx.subscribe(...)` sharing `recent_check_capacity`, and immediate `fava::Inner` drop with no cycle).

### 2. `crates/fava-routing/src/lib.rs` & `tests.rs` — Publication Recipient Rules

- **`crates/fava-routing/src/lib.rs:62-75`**:
  - Exclude `KIND_CONTACT_LIST` (`3`) and `10_000..=19_999` from `recipients(event)`.
  - Include uppercase `"P"` tags when and only when `event.kind == KIND_COMMENT` (`1111`), counted together with lowercase `"p"` toward the recipient limit.
  - Return empty `BTreeSet` when distinct valid recipient pubkeys are 5 or more (`>= 5`; at most 4 allowed).
  - Update `Destination.covers` doc comment (`:84-87`) to cover `#p` pubkeys on reads as well as authors.
- **`crates/fava-routing/src/tests.rs`**:
  - Keep existing `publication_recipients_read_hex_p_tags_only` passing on `KIND_TEXT_NOTE`.
  - Add tests for `kind:3`, `kind:10000`/`10002`/`19999`, `4` vs `5` distinct `p` tags, `5` duplicate `p` tags for 1 pubkey, `KIND_COMMENT` uppercase `"P"` + lowercase `"p"` (including combined count `4` vs `5`), and non-comment `kind:9735` ignoring `"P"`.

### 3. `crates/routers/outbox/src/lib.rs` — Outbox Correctness Fixes

- **`RouterContext` instead of `Fava`**:
  - Change `Shared.ctx` from `Fava` to `RouterContext` (received via `PreparedRouter::new(move |ctx| ...)` in `OutboxRouterBuilder::build`).
  - Update private `OutboxRouter::with_capacity(ctx: &RouterContext, capacity: usize, author_max_write_relays: Option<usize>)`, and call `self.shared.ctx.subscribe(...)` in `open_for` and `Lookup::search`.
  - Update unit tests in `crates/routers/outbox/src/lib.rs` to construct test `OutboxRouter` instances via `Fava::builder(...).routers([PreparedRouter::new(|ctx| OutboxRouter::with_capacity(ctx, ...))]).build()` and retrieve them via `fava.router::<OutboxRouter>().unwrap()`.
- **Active-route LRU pinning**:
  - Add `active_routes: usize` to `Entry` and `RoutePins` drop guard to `OutboxWork`.
  - Increment `active_routes` for every key in `wanted` on route open; decrement via `entries.peek_mut` in `RoutePins::drop`.
  - Guard `evict_unused` with `entry.active_routes == 0 && entry.lookup.strong_count() == 0`.
- **Cache-before-indexer backfill & lock hygiene (`:162-229`)**:
  - Start per-key `.use_relays(false)` subscriptions outside the `entries` lock.
  - Re-acquire `entries` lock, reconcile any concurrent insertion for the same key, drain synchronous `changes.try_recv()` backfill, and collect `still_unknown` (keys still `State::Pending`).
  - Create `Lookup` only for `still_unknown`, snapshot `indexers` under the `entries` lock, run `evict_unused`, drop the `entries` lock, abort evicted tasks, and start `lookup.search(...)` outside the `entries` lock (deduplicating relay URLs inside `Lookup::search`).
- **Live kind-10002 replacement (`:648-680`)**:
  - In `pick_relays`, count `picked.iter().filter(|(relay, authors)| authors.contains(author) && relays.contains(relay)).count() >= RELAYS_PER_AUTHOR`.
- **`RelayList::parse` deduplication (`:691-707`)**:
  - Deduplicate `list.read` and `list.write` in first-seen order before pushing.
- **Indexer `CLOSED` vs `EOSE` (`:314-396, 399-423, 478-489, 501-505`)**:
  - Replace `Searches.done: BTreeSet<RelayUrl>` with `answers: BTreeMap<RelayUrl, IndexerAnswer>` and `concluded: bool`.
  - Record `State::NoList` only when every current indexer answered `IndexerAnswer::Eose`.
  - On `CLOSED`, set `concluded = true` once every current indexer has answered, wake `self.shared.changed()`, and treat a `Pending` key as finished in `OutboxWork::routes` when the route's own `Lookup` covering that key has `concluded == true`.
  - When a new route opens for a `Pending` key whose attached `Lookup` is already `concluded`, start a fresh `Lookup` for retry.
  - Guard `Lookup::drop` so it pops a `Pending` entry only when `active_routes == 0` and no newer lookup owns it.
- **`#p` coverage and limited-filter narrowing (`:527-535, 632-646`)**:
  - Set `covers: served.clone()` for both `Basis::Authors` and `Basis::Tagged`.
  - Remove `if filter.limit.is_none()` in `narrow`.
- **Tests (`crates/routers/outbox/src/lib.rs`)**:
  - Add regression tests for: `Fava` teardown cycle break (`OutboxRouter::Shared` drops synchronously on `drop(fava)` and `EventCache` / worker threads drop after aborted tasks complete), orphaned `OutboxRouter` handle not pinning `Fava::inner`, kind-3/`1xxxx` zero recipient lookups, cold-start cache hit with zero indexer `REQ`s, same-route and concurrent-route LRU pinning, live full and partial kind-10002 replacement on open routes, duplicate `r` tags with `author_max_write_relays`, indexer `CLOSED` finishing without caching `NoList` vs `EOSE` caching `NoList`, `#p` coverage, and limited-filter narrowing.

### 4. `crates/routers/fallback/src/lib.rs` & `tests.rs` — Symmetric `#p` Handoff & Limited Narrowing

- **`crates/routers/fallback/src/lib.rs:107-131`**:
  - Remove `if filter.limit.is_none()` guard on `authors` narrowing.
  - Add `#p` branch when `filter.authors.is_none()` and `#p` contains valid hex pubkeys: subtract `covered`, narrow `#p` to `remaining` (preserving `limit`), and emit `covers: remaining`.
  - Fall back to exact-filter containment check only when a filter has neither `authors` nor valid `#p` pubkeys.
- **`crates/routers/fallback/src/tests.rs`**:
  - Update `limited_reads_stay_whole_when_only_some_authors_are_covered` (`:140-154`) to assert limited reads narrow `authors` to uncovered authors while preserving `.limit(5)`.
  - Add tests for `#p` full coverage, partial `#p` coverage with `AppRouter` present, limited `#p` narrowing, and kind-3/`1xxxx`/`>= 5` `p`-tag publications staying silent once the author is covered.

### 5. Documentation & Spec Reconciliation

- **`crates/fava-profile/src/lib.rs`** & **`crates/fava-profile/README.md`**: Fix inaccurate indexer-read claim for `fava.profile(key)`.
- **`crates/fava/README.md`**, **`crates/fava-subscriptions/README.md`**, **`crates/fava-relay-pools/README.md`**, **`crates/routers/outbox/README.md`**, & **`crates/routers/fallback/README.md`**: Update `PreparedRouter::new(&RouterContext)`, `PreparedAuthPolicy::new(&AuthContext)`, `FavaRelayPoolsBuilder::auth_policies`, `FavaSubscriptions::builder(relay_for, settled)` / `subscribe` / `subscribe_unrouted`, limited-filter narrowing, `#p` `covers`, and `CLOSED` retry descriptions.
- **`docs/specs/routing.md`**: Reconcile A13 (limited-filter narrowing, `#p` `covers`, `RelayList` dedup, live replacement), A15 (`CLOSED` retryability, cache-before-indexer), A18 (`FallbackRouter` `#p` and limited-filter narrowing), and mark A36–A39 built.
- **`docs/specs/fava.md`**, **`docs/specs/subscriptions.md`**, **`docs/specs/relays.md`**, & **`docs/specs/authentication.md`**: Mark `fava` A58, `subscriptions` A51, `relays` A66, and `authentication` A1/A19 built upon implementation.
