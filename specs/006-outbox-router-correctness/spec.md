# Feature Specification: Outbox Router Cache & Relay-List State Machine Correctness

- **Feature Branch**: `006-outbox-router-correctness`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Reference**: [NMP vs `fava2` Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `006-outbox-router-correctness` and Part 4 verification log; Slice 1 extracted to [`016-router-context-dag`](../016-router-context-dag/spec.md), Slice 2 extracted to [`018-recipient-inbox-routing`](../018-recipient-inbox-routing/spec.md), Slice 4 extracted to [`019-read-narrowing-and-fallback`](../019-read-narrowing-and-fallback/spec.md))
- **Specs Affected**: [`docs/specs/routing.md`](../../docs/specs/routing.md)

## Problem & Goal

`fava-router-outbox` currently contains five verified cache-lifecycle, relay-list, and indexer state-machine bugs:

1. **Cold-start indexer queries fire before local cache backfill**: `OutboxRouter::open_for` starts network indexer `REQ`s before draining local cache backfill, wasting indexer traffic on every restart (contravening `docs/specs/routing.md` A15) while holding the `entries` mutex across `.start()` calls.
2. **LRU eviction strands active routes**: `evict_unused` checks only `entry.lookup.strong_count() == 0`. Once an earlier route's `Arc<Lookup>` drops, a cached entry can be evicted out from under a newly opened or concurrent live route, leaving `entries.peek(&key) == None` and `finished == false` forever with zero outbox relays for that key.
3. **Live kind-10002 replacement ignored on open routes**: `pick_relays` counts retired relays still present in `picked` against `RELAYS_PER_AUTHOR`, so when an author replaces `[r1, r2]` with `[r3, r4]` (or `[r1, r3]`) while a route is open, the newly declared relays are never added.
4. **Duplicate `r` tags consume `author_max_write_relays` slots**: `RelayList::parse` pushes duplicate `r` tags (including trailing-slash variants normalized by `RelayUrl`) without deduplication before `writes()` applies `.take(maximum)`, silently dropping later write relays.
5. **Indexer `CLOSED` permanently poisons the LRU with `State::NoList`**: `on_closed` calls the same `answered()` path as `on_eose`, writing `State::NoList` permanently into the LRU so later routes and newly added indexers never retry (contravening `docs/specs/routing.md` A15 and A27).

This feature fixes all five `fava-router-outbox` defects, building on [`016-router-context-dag`](../016-router-context-dag/spec.md)'s `RouterContext`.

### Out of Scope

- **Strict bottom-up runtime DAG (`RouterContext`, `AuthContext`, unrouted `FavaSubscriptions`, build-time `FavaRelayPools` auth policies, and `OutboxRouter` ownership-cycle break)**: Landed in [`016-router-context-dag`](../016-router-context-dag/spec.md).
- **Publication recipient inbox gating (`kind:3`, `10_000..=19_999`, `< 5` distinct recipients, NIP-22 `"P"`)**: Extracted to [`018-recipient-inbox-routing`](../018-recipient-inbox-routing/spec.md).
- **`#p`-only read `Destination.covers` handoff and limited-filter narrowing**: Extracted to [`019-read-narrowing-and-fallback`](../019-read-narrowing-and-fallback/spec.md).
- **Reading kinds `0`, `3`, or `10000..=19999` from indexers**: Explicitly deferred by the user's 2026-11-06 ruling (`docs/EXPLICIT_REQUIREMENTS.md`) and `docs/specs/routing.md` (`## Design`, Built-in routers).
- **Empty-indexer `routing_finished` behavior (`OutboxRouter::builder([]).build()`)**: Intentionally specified in `docs/specs/routing.md` A27/A29/A31 so `outbox.add(indexer)` works after startup; changing it requires an owner product decision.
- **Collapsing per-pubkey held kind-10002 cache watches into a single shared watch**: Deferred performance optimization tracked separately in Audit Part 2C.
- **Restoring `fava-router-hints`**: Tracked separately in [`007-restore-router-hints`](../007-restore-router-hints/spec.md).
- **App-facing kind-10002 read/edit API (`fava-relay-list`), passive connected-relay preference, and runtime pick reasons**: Tracked separately in Audit Part 2.

## User Scenarios & Testing

### User Story 1 — Cache-Before-Indexer Backfill and Active-Route LRU Pinning (Priority: P1)

`fava-router-outbox` serves already-cached kind-10002 relay lists synchronously without firing cold-start indexer `REQ`s or holding the `entries` mutex across subscription startup, and pins every pubkey referenced by an open route so LRU eviction never strands an active route.

**Why this priority**: Cold-start indexer queries waste relay traffic on every restart, holding `entries` across `.start()` risks lock-order stalls, and evicting an entry out from under an open route strands `finished == false` with zero outbox relays forever.

**Independent Test**: Targeted async unit tests in `crates/routers/outbox/src/lib.rs` over `MockTransport` covering preloaded cache hits with zero indexer `REQ`s and same-route / concurrent-route LRU overflow with `with_capacity(ctx, 2, None)`.

**Acceptance Scenarios**:

1. **Given** an author's kind-10002 relay list already stored in the local event cache before `OutboxRouter` has seen that pubkey, **When** a route opens for that author, **Then** `fava-router-outbox` resolves the relays synchronously from cache, fires zero indexer `REQ`s for that author, and pins the entry against LRU eviction while the route is open.
2. **Given** an `OutboxRouter` with capacity `N` holding a cached entry `key_a` whose earlier `Lookup` has dropped, **When** a new route opens naming `{key_a}` plus `N` unknown keys — OR a live route holds `key_a` while a concurrent route opens `N` other keys — **Then** `key_a` is never evicted while any open route names it, its relays remain emitted, and `finished` transitions normally.
3. **Given** a route that pinned keys beyond capacity `N`, **When** every open route referencing those keys drops and a new route opens, **Then** unpinned LRU entries beyond capacity `N` are evicted and their held subscriptions are aborted.

---

### User Story 2 — Live Kind-10002 Replacement and `RelayList::parse` Deduplication (Priority: P1)

When an author publishes a replacement kind-10002 list while a route is open, `fava-router-outbox` adds the newly declared relays (keeping previously picked relays per grow-only routing); and when a kind-10002 list repeats normalized `r` tags, `RelayList::parse` deduplicates them in first-seen order before `author_max_write_relays` truncation is applied.

**Why this priority**: Open routes silently miss newly announced relays after a live relay-list update, and duplicate `r` tags silently drop valid later write relays when `author_max_write_relays` is set.

**Independent Test**: Targeted unit tests in `crates/routers/outbox/src/lib.rs` testing full replacement (`[r1, r2] -> [r3, r4]`), partial replacement (`[r1, r2] -> [r1, r3]`), and duplicate/trailing-slash `r` tags under `author_max_write_relays(Some(2))`.

**Acceptance Scenarios**:

1. **Given** an open route where Alice's kind-10002 list initially declares `[r1, r2]`, **When** Alice publishes a newer kind-10002 declaring `[r3, r4]` (full replacement) or `[r1, r3]` (partial replacement), **Then** the open route keeps earlier relays (grow-only) and adds `r3` and `r4` (or `r3`).
2. **Given** an author's kind-10002 containing `["r", "wss://a.example"]`, `["r", "wss://a.example/", "write"]`, and `["r", "wss://b.example", "write"]` with `author_max_write_relays(Some(2))`, **When** a publication by that author is routed, **Then** both `wss://a.example` and `wss://b.example` are selected.

---

### User Story 3 — Indexer `CLOSED` Finishes Active Route Without Poisoning `State::NoList` (Priority: P1)

When an indexer refuses a kind-10002 lookup with `CLOSED`, the active route still concludes (`finished == true`) once every current indexer has answered, but `State::NoList` is not cached in the LRU so later routes or newly added indexers retry and resolve the author's relay list.

**Why this priority**: A transient indexer `CLOSED` (e.g., auth challenge, rate limit, or maintenance) currently permanently poisons the LRU with `State::NoList` for that author until cache eviction or process restart.

**Independent Test**: Targeted async unit tests in `crates/routers/outbox/src/lib.rs` over `MockTransport` exercising `transport.refuse(true)` -> retry after refusal ends, `EOSE` still caching `State::NoList`, partial `CLOSED` + `EOSE` across multiple indexers, and concurrent new route retry while a `CLOSED`-concluded route remains open.

**Acceptance Scenarios**:

1. **Given** an indexer that answers a kind-10002 lookup with `CLOSED`, **When** the open route observes that settlement, **Then** the open route transitions to `finished == true` with empty destinations, **And** `State::NoList` is not persisted in the LRU so a later route (after the indexer stops refusing) retries the indexer and resolves the list.
2. **Given** an indexer that answers a kind-10002 lookup with `EOSE` and no kind-10002 event, **When** the lookup concludes, **Then** `State::NoList` is persisted in the LRU and a subsequent route does not re-query the indexer.
3. **Given** indexers A and B where A answers `EOSE` (no list) and B answers `CLOSED`, **When** both have answered, **Then** the open route finishes without caching `State::NoList`; if indexer B is then removed, the remaining indexer A (`EOSE`) concludes `State::NoList`.

---

### Edge Cases

- **Concurrent `open_for` on the same unknown pubkey**: Because the `entries` lock is released while starting cache-only subscriptions, a second concurrent `open_for` re-checks `entries` after re-acquiring the lock so it does not overwrite an entry inserted in the meantime or leak a duplicate held task.
- **Concurrent `OutboxRouter::add(indexer)` during `open_for`**: Snapshotting `indexers` under the `entries` lock after installing `entry.lookup` and deduplicating relay URLs inside `Lookup::search` ensures an indexer added concurrently is asked at most once and never missed.
- **Partial `CLOSED` + `EOSE` across multiple indexers**: If indexer A answers `EOSE` (no list) and indexer B answers `CLOSED`, the combined lookup did not achieve full `EOSE`; the open route finishes (`finished: true`), `State::NoList` is not cached, and removing indexer B leaves only indexer A (`EOSE`) which concludes `State::NoList`.
- **A new route opens while a prior `CLOSED`-concluded route is still open**: If `entry.state` is `State::Pending` and its attached `Lookup` has already concluded via `CLOSED`, a newly opened route starts a fresh `Lookup` rather than inheriting the concluded failed lookup, and dropping the older `Lookup` does not pop `Pending` if `entry.lookup` now points to the newer lookup.

## Requirements

### Functional Requirements

- **FR-001**: `fava-router-outbox` MUST drain synchronous local cache backfill for unknown pubkeys before opening network indexer subscriptions, querying indexers only for keys that remain `State::Pending` after cache backfill, and MUST NOT hold the `entries` mutex across `ctx.subscribe(...).start()` calls.
- **FR-002**: `fava-router-outbox` MUST pin every pubkey referenced by any open `OutboxWork` (via an active-route pin count released on `OutboxWork` drop) so `evict_unused` never evicts an entry named by an open route, whether resolved from cache, resolved earlier, or pending.
- **FR-003**: `fava-router-outbox`'s `pick_relays` MUST count only still-valid relays (`authors.contains(author) && relays.contains(relay)`) against `RELAYS_PER_AUTHOR`, adding newly declared relays on full or partial kind-10002 replacement while retaining previously picked relays (grow-only).
- **FR-004**: `fava-router-outbox`'s `RelayList::parse` MUST deduplicate `read` and `write` relay lists in first-seen order using `RelayUrl` equality before `author_max_write_relays` truncation is applied.
- **FR-005**: `fava-router-outbox` MUST distinguish indexer `EOSE` from `CLOSED`: the active route MUST still become `finished == true` once every current indexer has answered (by `EOSE` or `CLOSED`), `State::NoList` MUST be recorded only when every current indexer answered with `EOSE`, and a `CLOSED`-settled lookup MUST leave still-pending pubkeys unresolved so a later route or added indexer retries.

### Key Entities

- **`RoutePins`** (`fava-router-outbox`): Drop guard held by `OutboxWork` that increments per-entry `active_routes` on route open and decrements via `entries.peek_mut` on drop.
- **`IndexerAnswer`** (`fava-router-outbox`): Per-indexer lookup settlement outcome (`Eose` vs `Closed`) tracked inside `Searches` alongside `concluded: bool`.

## Success Criteria

- **SC-001**: Cold-start routes for already-cached relay lists fire 0 indexer `REQ`s and hold zero `entries` locks across `.start()`.
- **SC-002**: LRU eviction never strands an open route under same-route or concurrent-route overflow, and unpinned entries still evict once routes drop.
- **SC-003**: Live full and partial kind-10002 replacement adds newly declared relays on open routes while keeping earlier picks; duplicate/normalized `r` tags never consume `author_max_write_relays` slots.
- **SC-004**: Indexer `CLOSED` finishes the active route without poisoning later retries, while indexer `EOSE` still caches `State::NoList`.
- **SC-005**: `cargo test -p fava-router-outbox` and `tools/bazelw test //crates/routers/outbox/...` pass cleanly, and `docs/specs/routing.md` and `crates/routers/outbox/README.md` are reconciled.
