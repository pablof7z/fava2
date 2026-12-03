# Feature Specification: Outbox Router Correctness and Routing Hygiene

- **Feature Branch**: `006-outbox-router-correctness`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Reference**: [NMP vs `fava2` Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `006-outbox-router-correctness` and Part 4 verification log)
- **Specs Affected**: [`docs/specs/routing.md`](../../docs/specs/routing.md), [`docs/specs/fava.md`](../../docs/specs/fava.md), [`docs/specs/subscriptions.md`](../../docs/specs/subscriptions.md), [`docs/specs/relays.md`](../../docs/specs/relays.md), [`docs/specs/authentication.md`](../../docs/specs/authentication.md)

## Problem & Goal

`fava-router-outbox`, `fava-routing`, `fava-router-fallback`, `fava-subscriptions`, `fava-relay-pools`, and `fava` currently contain ten verified routing and lifecycle bugs plus one inaccurate doc claim in `fava-profile`:

1. **Strong ownership cycle leaking threads and tasks (and post-build auth-policy mutation)**: `Fava` -> `Arc<fava::Inner>` -> `FavaRouting` -> `Routers` -> `Arc<OutboxRouter>` -> `Arc<outbox::Shared>` -> `Fava` is a closed strong cycle, and `FavaSubscriptions` retains `FavaRouting` directly while `AcceptUserRelays` relies on a `Weak<Inner>` + post-build `FavaRelayPools::install_auth_policies` workaround. Dropping an app's `Fava` handle never drops `FavaEvents`'s OS worker thread, `EventStore`'s OS writer thread, `fava-relay`'s tasks, or `OutboxRouter`'s held cache-watch tasks.
2. **List and high-fan-out `p`-tag inbox storms on publish**: `fava-routing::recipients` extracts every lowercase `p` tag regardless of event kind or tag count. Publishing a 500-follow kind-3 contact list or a kind `10000..=19999` list spawns 500 cache-only subscriptions and tasks in `fava-router-outbox`, queries indexers for all 500 pubkeys, routes the list to 500 recipients' read relays, and triggers `fava-router-fallback` for every uncovered `p` tag.
3. **Nested NIP-22 replies miss the root author's inbox**: `fava-event-builder`'s NIP-22 reply builder puts the root author exclusively in uppercase `"P"` on nested kind-1111 comments, but `fava-routing::recipients` reads only lowercase `"p"`.
4. **Cold-start indexer queries fire before local cache backfill**: `OutboxRouter::open_for` starts network indexer `REQ`s before draining local cache backfill, wasting indexer traffic on every restart (contravening `docs/specs/routing.md` A15) while holding the `entries` mutex across `.start()` calls.
5. **LRU eviction strands active routes**: `evict_unused` checks only `entry.lookup.strong_count() == 0`. Once an earlier route's `Arc<Lookup>` drops, a cached entry can be evicted out from under a newly opened or concurrent live route, leaving `entries.peek(&key) == None` and `finished == false` forever with zero outbox relays for that key.
6. **Live kind-10002 replacement ignored on open routes**: `pick_relays` counts retired relays still present in `picked` against `RELAYS_PER_AUTHOR`, so when an author replaces `[r1, r2]` with `[r3, r4]` (or `[r1, r3]`) while a route is open, the newly declared relays are never added.
7. **Duplicate `r` tags consume `author_max_write_relays` slots**: `RelayList::parse` pushes duplicate `r` tags (including trailing-slash variants normalized by `RelayUrl`) without deduplication before `writes()` applies `.take(maximum)`, silently dropping later write relays.
8. **Indexer `CLOSED` permanently poisons the LRU with `State::NoList`**: `on_closed` calls the same `answered()` path as `on_eose`, writing `State::NoList` permanently into the LRU so later routes and newly added indexers never retry (contravening `docs/specs/routing.md` A15 and A27).
9. **Broken `#p`-only read handoff to `fava-router-fallback`**: `fava-router-outbox` narrows `#p` reads per relay while emitting `covers: BTreeSet::new()`, so a multi-pubkey `#p` read fully covered across disjoint relays unconditionally triggers `fava-router-fallback` (and `fava-router-app` suppresses `fava-router-fallback` even for completely uncovered `#p` pubkeys).
10. **Limited filters skip author/`#p` narrowing**: `filter.limit.is_none()` skips narrowing in both `fava-router-outbox` and `fava-router-fallback`, sending all ~1,000 authors of a paginated `fava-feed` subscription to every relay and letting unrelated authors crowd out assigned authors' `limit` slots.
11. **Stale `fava-profile` documentation**: `crates/fava-profile/src/lib.rs` and `crates/fava-profile/README.md` falsely claim `fava.profile(key)` queries indexers for kind `0`, contradicting `fava-router-outbox`, `docs/specs/routing.md`, and the 2026-11-06 user ruling.

This feature fixes all eleven items in one pragmatically small, independently landable change across `fava`, `fava-relay-pools`, `fava-subscriptions`, `fava-routing`, `fava-router-outbox`, `fava-router-fallback`, and `fava-profile` docs.

### Out of Scope

- **Reading kinds `0`, `3`, or `10000..=19999` from indexers**: Explicitly deferred by the user's 2026-11-06 ruling (`docs/EXPLICIT_REQUIREMENTS.md`) and `docs/specs/routing.md` (`## Design`, Built-in routers). Only `fava-profile`'s inaccurate docs are fixed here.
- **Empty-indexer `routing_finished` behavior (`OutboxRouter::builder([]).build()`)**: Intentionally specified in `docs/specs/routing.md` A27/A29/A31 so `outbox.add(indexer)` works after startup; changing it requires an owner product decision.
- **Collapsing per-pubkey held kind-10002 cache watches into a single shared watch**: Deferred performance optimization tracked separately in Audit Part 2C.
- **Restoring `fava-router-hints`**: Tracked separately in Plan `007-restore-router-hints`.
- **App-facing kind-10002 read/edit API (`fava-relay-list`), passive connected-relay preference, and runtime pick reasons**: Tracked separately in Audit Part 2.

## User Scenarios & Testing

### User Story 1 — Strict Bottom-Up Runtime DAG Releases All Resources Without Cycles (Priority: P1)

An application constructs `Fava` via `Fava::builder(...)` with `OutboxRouter::builder([indexer]).build()` and `AcceptUserRelays::prepare()`, opens and drops routed reads or publications, and then drops its `Fava` handle. Because `fava` assembles owners strictly bottom-up — passing `&AuthContext` to `PreparedAuthPolicy::new` before `FavaRelayPools` is built, building `FavaSubscriptions` without `FavaRouting`, and passing `&RouterContext` (with unrouted `SubscribeBuilder`) to `PreparedRouter::new` before `FavaRouting` is created — no strong ownership cycle exists anywhere in the graph. Dropping `Fava` releases `fava::Inner`, `FavaPublications`, `FavaRouting`, `OutboxRouter::Shared` (aborting every held cache-watch task), `AcceptUserRelays`, `FavaRelayPools`, `FavaEvents`'s worker thread, and `EventStore`'s writer thread cleanly with no `WeakFava` and no `Weak<Inner>`.

**Why this priority**: A closed strong `Arc` cycle leaks OS threads, tasks, file descriptors, and memory for the lifetime of the process whenever a `Fava` instance is torn down or replaced; Option B eliminates the cycle structurally rather than patching it with weak back-references.

**Independent Test**: Build `Fava` with `OutboxRouter::builder([indexer]).build()` and `AcceptUserRelays::prepare()`, open and drop a routed subscription that spawns held per-pubkey tasks, drop `fava`, and verify `fava::Inner` and `OutboxRouter::Shared` drop immediately, held tasks terminate, and `EventCache` / `FavaEvents` worker threads release cleanly.

**Acceptance Scenarios**:

1. **Given** a `Fava` instance with `OutboxRouter` and `AcceptUserRelays` installed and cached relay-list entries holding per-pubkey cache-watch tasks, **When** all app `Fava` handles and active routes/subscriptions are dropped, **Then** `fava::Inner`, `FavaPublications`, `FavaRouting`, and `OutboxRouter::Shared` drop immediately, `OutboxRouter`'s `Shared::drop` aborts every held task, and once aborted tasks finish, `FavaRelayPools`, `FavaEvents`'s worker thread, and `EventStore`'s writer thread exit with zero leaked references.
2. **Given** a router built through `PreparedRouter::new(|ctx: &RouterContext| ...)` calling `ctx.subscribe(...)` (with `.use_relays(false)`, `.only_on_relays([relay])`, or no relay chaining at all), **When** that subscription starts and refilters, **Then** it reuses `fava`'s `SubscribeBuilder` and `FavaSubscriptions`'s recent-check memory without ever invoking `FavaRouting` or retaining a `FavaRouting` handle.
3. **Given** an `OutboxRouter` handle retrieved via `fava.router::<OutboxRouter>()` and kept alive after `fava` is dropped, **When** `fava` drops, **Then** `fava::Inner`, `FavaPublications`, and `FavaRouting` still drop immediately (the router holds only `RouterContext`), and calling `open` or `add` on that handle does not panic; once that handle drops too, `Shared::drop` aborts all held tasks and lower layers release cleanly.
4. **Given** `Fava::builder(...).auth_policies([AcceptUserRelays::prepare(), Decline.into()]).build()?`, **When** `FavaBuilder::build` runs, **Then** policies are evaluated with `&AuthContext` (`events()`, `observations()`, read-only `session()`) and passed into `FavaRelayPoolsBuilder::auth_policies(...)` at build time (with `FavaRelayPools::install_auth_policies` removed), and `AcceptUserRelays` holds `observations` and `session` directly with no `Weak<Inner>` and no reference cycle.

---

### User Story 2 — Accurate Publication Recipient Routing Without List Fan-Out Storms (Priority: P1)

When an application publishes events through `fava-router-outbox` and `fava-router-fallback`, contact lists (`kind:3`), replaceable lists (`10000..=19999`), and events carrying 5 or more (`>= 5`; at most 4 allowed) distinct recipient pubkeys do not fan out to recipients' inbox relays or trigger `fava-router-fallback` for those `p` tags; meanwhile, nested NIP-22 comments (`kind:1111`) include the root author's uppercase `"P"` tag (counted together with lowercase `"p"` toward the same `< 5` limit) so the root author receives the reply on their inbox relays.

**Why this priority**: Publishing a 500-follow kind-3 contact list currently triggers a 500-pubkey indexer and task storm and floods `fava-router-fallback`, while nested NIP-22 comments silently fail to reach the root author's read relays.

**Independent Test**: Unit-test `fava_routing::recipients`, `fava-router-outbox`, and `fava-router-fallback` with kind `3`, kind `10000`–`19999`, kind `1` with 4 vs 5 distinct `p` tags, kind `1111` with uppercase `"P"` + lowercase `"p"` (including combined distinct count 4 vs 5), and kind `1` / kind `9735` with uppercase `"P"`.

**Acceptance Scenarios**:

1. **Given** a `kind:3` contact list or any `kind:10000..=19999` event carrying `p` tags, **When** routed for publication through `fava-router-outbox` and `fava-router-fallback`, **Then** `fava_routing::recipients` returns an empty set; `fava-router-outbox` routes only to the author's write relays and configured indexers, spawns zero recipient lookups, and `fava-router-fallback` stays silent once the author's write relays are covered.
2. **Given** a `kind:1` event with 4 distinct valid `p` tags, **When** `recipients(&event)` is called, **Then** all 4 pubkeys are returned; **Given** 5 distinct valid `p` tags, **Then** `recipients(&event)` returns an empty set (skipping inbox fan-out across both `fava-router-outbox` and `fava-router-fallback`).
3. **Given** a `kind:1111` (`KIND_COMMENT`) event carrying `["P", root_author]` and `["p", parent_author]` (fewer than 5 combined distinct valid pubkeys), **When** `recipients(&event)` is called, **Then** both `root_author` and `parent_author` are returned; **Given** `["P", root_author]` plus 4 additional distinct lowercase `p` tags (5 combined), **Then** `recipients(&event)` returns an empty set.
4. **Given** a `kind:1` text note or `kind:9735` zap receipt carrying `["P", sender]`, **When** `recipients(&event)` is called, **Then** uppercase `"P"` is ignored.

---

### User Story 3 — Reliable Outbox Cache, Backfill, Replacement, and Indexer `CLOSED` Handling (Priority: P1)

`fava-router-outbox` serves cached relay lists without firing redundant cold-start indexer queries, never evicts a pubkey needed by an open route, adds newly declared relays when an author updates their kind-10002 list while a route is open, deduplicates duplicate `r` tags before enforcing `author_max_write_relays`, and finishes the current route on indexer `CLOSED` without poisoning future routes with `State::NoList`.

**Why this priority**: Each of these five defects causes either silent routing failure (stranded `finished == false`, missing relays on replacement, permanently dropped write relays, permanent `NoList` poison after a transient `CLOSED`) or unnecessary indexer load on every startup.

**Independent Test**: Targeted async unit tests in `crates/routers/outbox/src/lib.rs` over `MockTransport` covering each of the five scenarios independently.

**Acceptance Scenarios**:

1. **Given** an author's kind-10002 relay list already stored in the local event cache before `OutboxRouter` has seen that pubkey, **When** a route opens for that author, **Then** `fava-router-outbox` resolves the relays synchronously from cache, fires zero indexer `REQ`s for that author, and pins the entry against LRU eviction while the route is open.
2. **Given** an `OutboxRouter` with capacity `N` holding a cached entry `key_a` whose earlier `Lookup` has dropped, **When** a new route opens naming `{key_a}` plus `N` unknown keys — OR a live route holds `key_a` while a concurrent route opens `N` other keys — **Then** `key_a` is never evicted while any open route names it, its relays remain emitted, and `finished` transitions normally.
3. **Given** an open route where Alice's kind-10002 list initially declares `[r1, r2]`, **When** Alice publishes a newer kind-10002 declaring `[r3, r4]` (full replacement) or `[r1, r3]` (partial replacement), **Then** the open route keeps earlier relays (grow-only) and adds `r3` and `r4` (or `r3`).
4. **Given** an author's kind-10002 containing `["r", "wss://a.example"]`, `["r", "wss://a.example/", "write"]`, and `["r", "wss://b.example", "write"]` with `author_max_write_relays(Some(2))`, **When** a publication by that author is routed, **Then** both `wss://a.example` and `wss://b.example` are selected.
5. **Given** an indexer that answers a kind-10002 lookup with `CLOSED`, **When** the open route observes that settlement, **Then** the open route transitions to `finished == true` with empty destinations, **And** `State::NoList` is not persisted in the LRU so a later route (after the indexer stops refusing) retries the indexer and resolves the list — whereas an indexer answering `EOSE` with no list does persist `State::NoList` and is not re-queried on the next route.

---

### User Story 4 — Consistent `#p` Read Handoff, Limited-Filter Narrowing, and Accurate `fava-profile` Docs (Priority: P2)

`fava-router-outbox` and `fava-router-fallback` cooperate cleanly on `#p`-only reads and limited filters, and `fava-profile` accurately describes where kind-0 reads are routed.

**Why this priority**: Eliminates redundant fallback traffic on covered `#p` reads, prevents `AppRouter` from silently suppressing fallback for uncovered `#p` pubkeys, prevents 1,000-author ~67 KB filters on paginated `fava-feed` requests, and removes a misleading doc claim in `fava-profile`.

**Independent Test**: Router composition tests pairing `fava-router-outbox`, `fava-router-app`, and `fava-router-fallback` for multi-pubkey `#p` reads and limited `authors`/`#p` reads, plus doc inspection / doctests in `fava-profile`.

**Acceptance Scenarios**:

1. **Given** `OutboxRouter` + `FallbackRouter` and a `#p:[alice, bob]` read where Alice and Bob have disjoint read relays, **When** both relay lists are resolved, **Then** `OutboxRouter` populates `covers` with the `#p` pubkeys each relay serves and `FallbackRouter` emits no destination.
2. **Given** `AppRouter` + `OutboxRouter` + `FallbackRouter` and a `#p:[alice, bob]` read where only Alice has a relay list, **When** routed, **Then** `FallbackRouter` covers only `bob` (with `#p:[bob]`), even though `AppRouter` emitted the full original filter with empty `covers`.
3. **Given** a read filter carrying `.limit(20)` and authors `[alice, bob]` (or `#p:[alice, bob]`) where `OutboxRouter` assigns `alice` to `r1` and leaves `bob` uncovered, **When** routed through `OutboxRouter` and `FallbackRouter`, **Then** `r1` receives `authors:[alice], limit:20` and `FallbackRouter` receives `authors:[bob], limit:20`.
4. **Given** `crates/fava-profile/src/lib.rs` and `crates/fava-profile/README.md`, **When** a developer reads the `fava.profile(key)` documentation, **Then** it accurately states that `fava-router-outbox` uses indexers to resolve the author's relay list and reads kind `0` from the author's own write relays.

---

### Edge Cases

- **Duplicate `p` tags on the same event**: 5 identical `["p", alice]` tags represent 1 distinct recipient (`< 5`), so Alice is still returned; 5 distinct valid `p` pubkeys hit the `>= 5` threshold and return an empty set. Malformed `p` tag values that fail `PublicKey::from_hex` do not count toward the threshold (`docs/specs/routing.md` A37).
- **Invalid or malformed `#p` filter values**: An authorless filter whose `#p` tag contains no valid hex `PublicKey` values falls through to `FallbackRouter`'s existing authorless branch (`!earlier.iter().any(|d| d.filters.contains(filter))`).
- **Concurrent `open_for` on the same unknown pubkey**: Because the `entries` lock is released while starting cache-only subscriptions, a second concurrent `open_for` re-checks `entries` after re-acquiring the lock so it does not overwrite an entry inserted in the meantime or leak a duplicate held task.
- **Concurrent `OutboxRouter::add(indexer)` during `open_for`**: Snapshotting `indexers` under the `entries` lock after installing `entry.lookup` and deduplicating relay URLs inside `Lookup::search` ensures an indexer added concurrently is asked at most once and never missed.
- **Partial `CLOSED` + `EOSE` across multiple indexers**: If indexer A answers `EOSE` (no list) and indexer B answers `CLOSED`, the combined lookup did not achieve full `EOSE`; the open route finishes (`finished: true`), `State::NoList` is not cached, and removing indexer B leaves only indexer A (`EOSE`) which concludes `State::NoList`.
- **A new route opens while a prior `CLOSED`-concluded route is still open**: If `entry.state` is `State::Pending` and its attached `Lookup` has already concluded via `CLOSED`, a newly opened route starts a fresh `Lookup` rather than inheriting the concluded failed lookup, and dropping the older `Lookup` does not pop `Pending` if `entry.lookup` now points to the newer lookup.
- **Unrouted subscriptions in `fava-subscriptions`**: `FavaSubscriptions::subscribe_unrouted(input)` runs with `routing: None`, and `FavaSubscriptions::subscribe(input, routing)` passes `input.scope.uses_routers().then(|| routing.clone())`, so neither router subscriptions nor fixed-relay app subscriptions retain `FavaRouting` in their refilter task.
- **Router calling `ctx.subscribe(...)` without explicit relays**: Because `RouterContext::subscribe` sets `routing: None` on `SubscribeBuilder`, omitting `.use_relays(false)` or `.only_on_relays(...)` still never invokes routing (it observes the cache with zero relay REQs and cannot recurse or form a cycle).
- **Read-only session access on `RouterContext` and `AuthContext`**: Both `RouterContext::session()` and `AuthContext::session()` return `Live<Option<Session>>` (never `Value<Option<Session>>`), so neither routers nor auth policies can mutate the logged-in session or bypass `Fava::log_in` / `Fava::log_out`.
- **Reconciling pre-Option-B `PreparedRouter::new` tests in `fava`**: Existing tests that called `fava.router::<R>()` or opened a routed `fava.subscribe(...)` inside `PreparedRouter::new` are updated because `RouterContext` eliminates both paths at compile time (`FavaRouting` does not exist yet while routers are being built).

## Requirements

### Functional Requirements

- **FR-001**: `fava` MUST keep `RouterContext` (`events()`, `observations()`, `pool()`, read-only `session()`, and unrouted `subscribe(...)` reusing `SubscribeBuilder`), `PreparedRouter::new(Fn(&RouterContext) -> R)`, `AuthContext` (`events()`, `observations()`, read-only `session()`), and `PreparedAuthPolicy::new(Fn(&AuthContext) -> P)` in `fava` (zero new crates); `FavaRelayPoolsBuilder` MUST accept auth policies at build time via `auth_policies(...)` (removing `FavaRelayPools::install_auth_policies` and its internal `Mutex`); `AcceptUserRelays` MUST hold `observations` and `session` directly (removing `Weak<Inner>`); `FavaBuilder::build` MUST assemble owners strictly bottom-up (`events`/`observations`/`session` -> auth policies -> `FavaRelayPools` -> `FavaSubscriptions` -> routers -> `FavaRouting` -> `FavaPublications` delivery -> `Fava`) with no `WeakFava`; and `fava-router-outbox` MUST store `RouterContext` so dropping all `Fava` handles tears down all internal owners, tasks, and worker threads cleanly.
- **FR-002**: `fava-subscriptions` MUST stop storing `FavaRouting` (`FavaSubscriptions::builder(relay_for, settled)`), expose `FavaSubscriptions::subscribe(input, routing: &FavaRouting)` and `FavaSubscriptions::subscribe_unrouted(input)` over one shared internal implementation, and MUST NOT retain a `FavaRouting` handle in its refilter task for `subscribe_unrouted` or when `!scope.uses_routers()`.
- **FR-003**: `fava-routing::recipients(event)` MUST return an empty `BTreeSet<PublicKey>` for `event.kind == KIND_CONTACT_LIST` (`3`) and `10_000..=19_999` (`docs/specs/routing.md` A36), and MUST return an empty `BTreeSet<PublicKey>` when an event carries 5 or more (`>= 5`; at most 4 allowed) distinct valid recipient pubkeys (`docs/specs/routing.md` A37).
- **FR-004**: `fava-routing::recipients(event)` MUST include valid hex pubkeys from uppercase `"P"` tags when and only when `event.kind == KIND_COMMENT` (`1111`) — counted together with lowercase `"p"` toward the FR-003 `< 5` distinct recipient limit (`docs/specs/routing.md` A38) — while continuing to ignore `"P"` for all other kinds.
- **FR-005**: `fava-router-outbox` MUST drain synchronous local cache backfill for unknown pubkeys before opening network indexer subscriptions, querying indexers only for keys that remain `State::Pending` after cache backfill, and MUST NOT hold the `entries` mutex across `ctx.subscribe(...).start()` calls.
- **FR-006**: `fava-router-outbox` MUST pin every pubkey referenced by any open `OutboxWork` (via an active-route pin count released on `OutboxWork` drop) so `evict_unused` never evicts an entry named by an open route, whether resolved from cache, resolved earlier, or pending.
- **FR-007**: `fava-router-outbox`'s `pick_relays` MUST count only still-valid relays (`authors.contains(author) && relays.contains(relay)`) against `RELAYS_PER_AUTHOR`, adding newly declared relays on full or partial kind-10002 replacement while retaining previously picked relays (grow-only).
- **FR-008**: `fava-router-outbox`'s `RelayList::parse` MUST deduplicate `read` and `write` relay lists in first-seen order using `RelayUrl` equality before `author_max_write_relays` truncation is applied.
- **FR-009**: `fava-router-outbox` MUST distinguish indexer `EOSE` from `CLOSED`: the active route MUST still become `finished == true` once every current indexer has answered (by `EOSE` or `CLOSED`), `State::NoList` MUST be recorded only when every current indexer answered with `EOSE`, and a `CLOSED`-settled lookup MUST leave still-pending pubkeys unresolved so a later route or added indexer retries.
- **FR-010**: `fava-router-outbox` MUST populate `Destination.covers` for `#p`-only reads identically to `authors` reads, and `fava-router-fallback` MUST subtract `earlier` `covers` from `#p` pubkeys and narrow `#p` to uncovered pubkeys when a read filter has no `authors` and at least one valid `#p` pubkey.
- **FR-011**: Both `fava-router-outbox` and `fava-router-fallback` MUST narrow `authors` and `#p` pubkey sets on read filters regardless of whether `filter.limit` is `Some(_)` or `None`.
- **FR-012**: `crates/fava-profile/src/lib.rs` and `crates/fava-profile/README.md` MUST accurately document that `fava-router-outbox` reads kind `0` from the author's own write relays once resolved (not from indexers).

### Key Entities

- **`RouterContext`** (`fava`): `Clone` lower-layer context passed to `PreparedRouter::new` exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, `pool() -> FavaRelayPools`, `session() -> Live<Option<Session>>`, and `subscribe(...) -> SubscribeBuilder` (with `routing: None`).
- **`AuthContext`** (`fava`): `Clone` lower-layer context passed to `PreparedAuthPolicy::new` exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, and `session() -> Live<Option<Session>>`.
- **`RoutePins`** (`fava-router-outbox`): Drop guard held by `OutboxWork` that increments per-entry `active_routes` on route open and decrements via `entries.peek_mut` on drop.
- **`IndexerAnswer`** (`fava-router-outbox`): Per-indexer lookup settlement outcome (`Eose` vs `Closed`) tracked inside `Searches` alongside `concluded: bool`.

## Success Criteria

- **SC-001**: Dropping `Fava` after opening and dropping routed reads/publications with `OutboxRouter` and `AcceptUserRelays` installed immediately drops `fava::Inner`, `FavaPublications`, `FavaRouting`, and `OutboxRouter::Shared`, aborts all held outbox tasks, and releases `EventCache` and worker threads cleanly — with zero `WeakFava`, zero `Weak<Inner>` in `AcceptUserRelays`, and no `FavaRelayPools::install_auth_policies`.
- **SC-002**: Publishing a `kind:3` or `kind:10000..=19999` event with `p` tags (or a `kind:1` with `>= 5` distinct `p` tags) produces zero recipient lookups in `fava-router-outbox` and zero recipient fallback destinations in `fava-router-fallback`, while a `kind:1` with 4 distinct `p` tags routes to all 4 and a nested `kind:1111` reply (with `< 5` combined distinct `"P"` + `"p"` recipients) routes to both `"P"` and `"p"` recipients.
- **SC-003**: Cold-start routes for already-cached relay lists fire 0 indexer `REQ`s; LRU eviction never strands an open route under same-route or concurrent-route overflow; live kind-10002 replacement adds newly declared relays on open routes; duplicate `r` tags never consume `author_max_write_relays` slots; and indexer `CLOSED` finishes the active route without poisoning later retries.
- **SC-004**: `#p`-only reads hand off coverage cleanly between `fava-router-outbox`, `fava-router-app`, and `fava-router-fallback`, and limited filters narrow `authors`/`#p` in both `fava-router-outbox` and `fava-router-fallback`.
- **SC-005**: All affected crate test and doctest suites (`fava`, `fava-relay-pools`, `fava-subscriptions`, `fava-routing`, `fava-router-outbox`, `fava-router-fallback`, `fava-profile`) pass cleanly under both `tools/bazelw test` and `cargo test`, and `docs/specs/{routing,fava,subscriptions,relays,authentication}.md` are reconciled.
