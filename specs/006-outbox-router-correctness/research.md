# Research & Design Decisions: Outbox Router Correctness and Routing Hygiene

## 1. Eliminating the `OutboxRouter` Ownership Cycle via Option B (Strict Bottom-Up Runtime DAG)

- **Observed cycle (and related workaround)**:
  1. `Fava` (`crates/fava/src/lib.rs:288-290`) -> `Arc<fava::Inner>` (`:58-71`) -> `FavaRouting` (`crates/fava-routing/src/lib.rs:461-463`) -> `Arc<Owner>` -> `Routers` -> `Arc<OutboxRouter>` (`crates/routers/outbox/src/lib.rs:25-27`) -> `Arc<outbox::Shared>` (`:275-282`) -> `Fava` (`:276`).
  2. `FavaSubscriptions` (`crates/fava-subscriptions/src/lib.rs:495-500`) stores `routing: FavaRouting`, so passing `FavaSubscriptions` into a router would recreate the cycle through `FavaRouting`.
  3. `FavaRelayPools` (`crates/fava-relay-pools/src/lib.rs:26, 108-114`) mutates `auth_policies` post-build via `install_auth_policies`, and `AcceptUserRelays` (`crates/fava/src/auth.rs:64-75`) relies on `Weak<Inner>` to avoid forming a second cycle back into `Fava`.
- **Note on commit `7d420545` (2026-12-02)**: `Fava` was already consolidated into a single `Arc<Inner>` with `Fava::builder(...).build()?` (`subscriptions`, `publications`, and immutable `encryption_store` are already inside `fava::Inner`; `with_recent_check_capacity` and `with_encryption_store` were already deleted).
- **User clarification & Option B selection (2026-12-03, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`)**:
  - At 09:50 UTC, the user clarified: *"yeah, I think routers shouldnt need to ever use other routes; what I wanted was for routers to not need to reimplement access to cache, live subscriptions, talking to relays; all the underlying machinery that comes from fava-events,observations,subscriptions,cache etc etc"*.
  - At 10:06 UTC, the user selected **Option B**: keep `RouterContext` and `PreparedRouter` in `fava` (zero new crates) and assemble owners in a strict bottom-up runtime DAG instead of adding `WeakFava`.
- **Decision (Option B)**:
  1. **`fava-subscriptions`**: Remove `routing: FavaRouting` from `FavaSubscriptions` and `FavaSubscriptionsBuilder` (`FavaSubscriptions::builder(relay_for, settled)`). Share one internal `subscribe_with(input, routing: Option<FavaRouting>)` between `subscribe(input, routing: &FavaRouting)` (passing `input.scope.uses_routers().then(|| routing.clone())`) and `subscribe_unrouted(input)` (passing `None`). Fixed-relay and unrouted refilter tasks never retain `FavaRouting`.
  2. **`fava-relay-pools`**: Add `FavaRelayPoolsBuilder::auth_policies(impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>) -> Self` (matching `RelayBuilder::auth_policies`), make `Inner::auth_policies` immutable (`Arc<[Arc<dyn AuthenticationPolicy>]>`), and delete `FavaRelayPools::install_auth_policies` and its `Mutex`.
  3. **`fava` (`AuthContext` + `PreparedAuthPolicy` + `AcceptUserRelays`)**: Introduce `AuthContext` (`#[derive(Clone)]`, exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, and read-only `session() -> Live<Option<Session>>`), change `PreparedAuthPolicy::new` to `Fn(&AuthContext) -> P`, and store `observations` + `session` directly in `AcceptUserRelays` (deleting `Weak<Inner>`).
  4. **`fava` (`RouterContext` + `PreparedRouter` + `SubscribeOps`)**: Introduce `RouterContext` (`#[derive(Clone)]`, exposing `events() -> FavaEvents`, `observations() -> FavaObservations`, `pool() -> FavaRelayPools`, read-only `session() -> Live<Option<Session>>`, and `subscribe(...) -> SubscribeBuilder`), change `PreparedRouter::new` to `Fn(&RouterContext) -> R`, and split `Ops` into `SubscribeOps { subscriptions, observations, routing: Option<FavaRouting>, session: Live<Option<Session>> }` and `PublishOps { publications, session: Live<Option<Session>> }`. `Fava::subscribe` passes `routing: Some(...)`; `RouterContext::subscribe` passes `routing: None`.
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
- **Why Option B beats `WeakFava`**:
  - Eliminates the cycle structurally in the type graph instead of hiding a cycle behind runtime `Weak::upgrade()` checks; also eliminates `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>`.
  - Enforces the user's 2026-12-03 ruling at compile time: routers reuse `SubscribeBuilder`, `FavaEvents`, `FavaObservations`, and `FavaRelayPools`, and can never invoke routing (even accidentally) or look up other routers during construction.
  - Gives `fava-router-hints` (Plan `007`) `ctx.events()` for free, allowing zero-arg `RelayHints::build()`.
  - Zero new crates and zero new dependencies.
- **Drop trace**:
  1. When all external `Fava` handles (and any active `Route` / `OutboxRouter` handle) drop, `Arc<fava::Inner>` reaches strong count 0 **synchronously**.
  2. `Inner::publications` drops (dropping its `FavaRouting` clone and stopping delivery), then `Inner::routing` drops -> `Routers` drops -> `OutboxRouter::Shared` reaches strong count 0 **synchronously** (`run_held` tasks hold only `Weak<Shared>`).
  3. `OutboxRouter::Shared::drop` aborts every `Entry::held` `AbortHandle`.
  4. As the Tokio runtime polls the aborted `run_held` tasks, their held `Subscription`s (`Observation` + unrouted `RelayRequests`) drop; `Inner::subscriptions`, `Inner::relays` (`FavaRelayPools` + `Relay`s + `AcceptUserRelays`), and `Inner::observations` drop; every `mpsc::Sender` to `FavaEvents`'s worker closes, so the `FavaEvents` OS worker thread exits, drops `Arc<dyn EventCache>`, and `EventStore`'s writer thread exits.

## 2. Gating `kind:3` / `10000..=19999` / `>= 5` `p`-Tag Fan-Out and NIP-22 Uppercase `"P"`

- **Evidence**:
  - User ruling `11277/transcript^2` (2026-06-19): kind `3` and any kind `1xxxx` must not publish to `p`-tagged users' inbox relays.
  - User ruling `11725/transcript^27` (2026-07-11; `docs/notes/wanted-capabilities.md:827`): *"if an event has more than 10 p-tags or if the event is a kind:3 or kind:1xxxx we don't publish in their inbox relays"*.
  - User ruling `11725/transcript^28` (2026-07-11): *"3. 10 publishes; sure -- but only for kinds not 3 or 1xxxx"*.
  - **Superseding user ruling** (2026-12-03 09:08 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`; recorded in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md` A36–A38): *"when there are many p-tags in an event it shouldn't be delivered to their p-tagged recipients; and kind:3 nor any kind of list (10xxx) should either regardless of the number of p-tags. For non-list we should have a limit of maybe 5 p-tags -- if >= 5 p-tags we dont route to the p-tagged people."*
  - `crates/fava-event-builder/src/lib.rs:442-477` and `reply_comment.feature:61-81`: nested `KIND_COMMENT` (`1111`) replies place the root author exclusively in uppercase `"P"`.
- **Decision**: Place all recipient filtering inside `fava_routing::recipients(event)` (`crates/fava-routing/src/lib.rs:62-75`):
  1. Return an empty `BTreeSet` when `matches!(event.kind, KIND_CONTACT_LIST | 10_000..=19_999)` (`docs/specs/routing.md` A36).
  2. Accept uppercase `"P"` tags **only** when `event.kind == KIND_COMMENT` (`1111`), combined with lowercase `"p"` in the same deduplicated set (`docs/specs/routing.md` A38) — never universally, because other kinds such as NIP-57 kind `9735` zap receipts use `"P"` for the zap sender.
  3. Return an empty `BTreeSet` when the deduplicated set of valid recipient pubkeys has 5 or more entries (`len() >= 5`, i.e. `MAX_INBOX_RECIPIENTS = 4`, allowing at most 4; `docs/specs/routing.md` A37).
- **Rationale**:
  - Both `fava-router-outbox` (`crates/routers/outbox/src/lib.rs:550, 603`) and `fava-router-fallback` (`crates/routers/fallback/src/lib.rs:134`) call `fava_routing::recipients`. Placing the gate in `fava-routing` guarantees `fava-router-fallback` never fans out 500 uncovered `p` tags either (Constitution Principle II: one owner per rule).
  - Counting distinct valid pubkeys prevents duplicate or malformed `p` tags from falsely triggering the `>= 5` threshold (A37).
  - Skip-all when `>= 5` is explicitly settled by the 2026-12-03 ruling (*"if >= 5 p-tags we dont route to the p-tagged people"*), superseding the earlier `> 10` threshold and removing any ambiguity between skip-all and partial truncation.

## 3. Coordinating Cache-Before-Indexer Backfill with Active-Route LRU Pinning

- **Evidence**:
  - `crates/routers/outbox/src/lib.rs:162-229` currently calls `lookup.search(...)` at `:184-186` **before** `:187-211` drains local cache backfill, violating `docs/specs/routing.md:878-880` (A15) and holding the `entries` lock across `.start()` calls.
  - `crates/routers/outbox/src/lib.rs:166-174, 259-272, 501-505` relies solely on `entry.lookup.strong_count() == 0` to decide evictability. Once a prior route's `Arc<Lookup>` drops, a cached entry has `strong_count() == 0` and can be evicted either by the same route (naming `{cached} ∪ {capacity unknown}`) or by any concurrent route (naming `>= capacity` keys), stranding `entries.peek(&key) == None` and `finished == false` forever.
  - Fixing cache-before-indexer without pinning would make every cold-start cache hit carry `lookup: Weak::new()` (`strong_count() == 0`), exposing cache hits to immediate eviction.
- **Decision**:
  1. Add `active_routes: usize` to `Entry` and hold a `RoutePins { shared: Arc<Shared>, keys: BTreeSet<PublicKey> }` guard in `OutboxWork`. `evict_unused` only considers entries with `entry.active_routes == 0 && entry.lookup.strong_count() == 0`. `RoutePins::drop` uses `entries.peek_mut(key)` so dropping a route does not perturb LRU recency.
  2. In `open_for`: release the `entries` mutex before calling `ctx.subscribe(...).use_relays(false)...start()` for unknown keys; re-acquire `entries` to insert/merge entries (handling any concurrent `open_for` race cleanly) and drain synchronous `changes.try_recv()` backfill; build a `Lookup` **only** for `still_unknown` keys remaining `State::Pending`; snapshot `indexers` under the `entries` lock; release the `entries` lock; abort evicted tasks; then call `lookup.search(...)` for each snapshotted indexer outside the `entries` lock (with relay deduplication in `Lookup::search` so a concurrent `OutboxRouter::add` cannot double-subscribe the same relay).
- **Alternatives considered**: Keeping `Lookup` alive for cache hits just to pin them (rejected: couples cache pinning to indexer lookup lifetimes and still fails once an earlier route drops).

## 4. Live Kind-10002 Replacement in `pick_relays` & `RelayList::parse` Deduplication

- **Live replacement (`crates/routers/outbox/src/lib.rs:648-680`)**:
  - Current code checks `picked.values().filter(|authors| authors.contains(author)).count() >= RELAYS_PER_AUTHOR`. Retired relays remain in `picked` because routes are grow-only (`docs/specs/routing.md:516`), so after a full or partial replacement the author already has 2 retired entries in `picked` and new relays are skipped.
  - **Fix**: Count only relays still present in the author's current candidate list: `picked.iter().filter(|(relay, authors)| authors.contains(author) && relays.contains(relay)).count() >= RELAYS_PER_AUTHOR`. Stability for unchanged lists and grow-only route behavior are both preserved.
- **`RelayList::parse` deduplication (`crates/routers/outbox/src/lib.rs:691-707`)**:
  - Current code pushes duplicate `r` tags (including trailing-slash/case variants normalized by `RelayUrl`) into `list.read` and `list.write`, consuming `author_max_write_relays` slots before `BTreeMap` collapses them.
  - **Fix**: Deduplicate in first-seen order (`if !list.read.contains(&relay)` / `if !list.write.contains(&relay)`), preserving `docs/specs/routing.md:863-864` (*"in the selected relay-list order"*).

## 5. Indexer `CLOSED` Without Persisting `State::NoList`

- **Evidence**:
  - `docs/specs/routing.md:881, 888-889` (A15): *"An indexer's EOSE records NoList for pubkeys still unfound. ... A failed lookup leaves the pubkeys unresolved for a later route to retry."*
  - `docs/specs/routing.md:920-921` (A27): *"OutboxRouter is finished when each pubkey of the request has a list or a recorded NoList, or no lookup is still asking for it (a failed subscribe; with no indexers the pubkey stays pending, A29)"*.
  - Existing tests `an_indexer_closing_the_request_finishes_the_lookup_without_a_list` (`:942-964`) and `removing_the_indexer_still_unanswered_concludes_the_lookup` (`:1125-1170`) both require `route.snapshot().finished()` to become `true` on `CLOSED`.
- **Decision**: Track per-indexer answers in `Searches` as `BTreeMap<RelayUrl, IndexerAnswer>` (`Eose` vs `Closed`, where `Eose` overrides `Closed` if a relay reconnects and later sends `EOSE`) plus `concluded: bool`.
  - When every current indexer (non-empty, preserving A29) is in `answers`: set `concluded = true`.
  - Only if **every** current indexer answered `IndexerAnswer::Eose` does `Lookup` call `self.shared.no_list(*key)`.
  - If any current indexer answered `IndexerAnswer::Closed`, `State::NoList` is **not** written; `self.shared.changed()` wakes open routes, and `OutboxWork::routes` treats a `Pending` key as finished for that route if the route holds a `Lookup` covering that key whose `concluded == true`.
  - In `open_for`: if an existing `State::Pending` entry's attached `Lookup` is already `concluded` (failed via `CLOSED`), start a fresh `Lookup` so a new route retries even while the earlier route is still open.
  - In `Lookup::drop`: pop a `State::Pending` entry only when `entry.active_routes == 0` and `entry.lookup` no longer points to another live `Lookup`.

## 6. `#p`-Only Read Handoff and Limited-Filter Narrowing

- **`#p`-only read handoff (`crates/routers/outbox/src/lib.rs:527-535`, `crates/routers/fallback/src/lib.rs:106-132`)**:
  - `docs/specs/routing.md:867-870` (A13) explicitly marks leaving `#p` reads with `covers: []` as an unreviewed agent choice.
  - **Fix**: Populate `covers: served.clone()` for both `Basis::Authors` and `Basis::Tagged` in `fava-router-outbox`, and in `fava-router-fallback` handle authorless filters with valid `#p` pubkeys symmetrically to `authors` filters (subtracting `covered` and narrowing `#p` to `remaining`, emitting `covers: remaining`). Truly authorless and `#p`-less filters keep the existing `!earlier.iter().any(|d| d.filters.contains(filter))` rule. No change to `fava-routing::Destination` fields is needed; only its doc comment updates.
- **Limited-filter narrowing (`crates/routers/outbox/src/lib.rs:632-646`, `crates/routers/fallback/src/lib.rs:116-120`)**:
  - `docs/specs/routing.md:860, 866-867, 896` (A13/A18) explicitly records keeping limited filters whole as an agent choice.
  - Because `fava-feed` attaches `.limit(limit)` to paginated follow feeds (`crates/fava-feed/src/lib.rs:384, 439`), skipping narrowing sends all ~1,000 authors (~67 KB) to every relay and lets unrelated authors on a relay crowd out the assigned authors' `limit` slots.
  - **Fix**: Remove the `if filter.limit.is_none()` guard in both `fava-router-outbox::narrow` and `fava-router-fallback`, and update `crates/routers/fallback/src/tests.rs:140-154` and `docs/specs/routing.md` A13/A18.

## 7. Ruling-Respected Exclusions

- **`fava-profile` docs only (no indexer read routing for kind 0/3/1xxxx)**: `docs/specs/routing.md` (`## Design`, Built-in routers) and the user's 2026-11-06 ruling (`docs/EXPLICIT_REQUIREMENTS.md`: *"no, it's ok to read the 1xxxx for now from the normal relays"*) govern current behavior. Only `crates/fava-profile/src/lib.rs:23-24` and `crates/fava-profile/README.md:92` are corrected.
- **Empty indexers (`OutboxRouter::builder([]).build()`)**: Intentionally specified in `docs/specs/routing.md` A27/A29/A31 and tested at `crates/routers/outbox/src/lib.rs`. Left untouched pending an explicit owner ruling.
