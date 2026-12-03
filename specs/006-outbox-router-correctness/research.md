# Research & Design Decisions: Outbox Router Correctness and Routing Hygiene

## 1. Breaking the `OutboxRouter::Shared.fava` Strong `Arc` Cycle Independently of Plan `009`

- **Observed cycle**:
  `Fava` (`crates/fava/src/lib.rs:152-157`) -> `Arc<fava::Inner>` (`:50-60`) -> `FavaRouting` (`crates/fava-routing/src/lib.rs:461-463`) -> `Arc<Owner>` -> `Routers` (`:124-127, 488`) -> `Arc<OutboxRouter>` (`crates/routers/outbox/src/lib.rs:25-27`) -> `Arc<outbox::Shared>` (`:247-254`) -> `Fava` (`:58`).
- **Why passing `FavaEvents` + `FavaSubscriptions` directly to `OutboxRouter` does NOT work**:
  1. `FavaSubscriptions` itself holds a strong `FavaRouting` (`crates/fava-subscriptions/src/lib.rs:495`), so holding `FavaSubscriptions` inside `OutboxRouter::Shared` would reproduce the exact same strong cycle (`FavaRouting -> OutboxRouter -> Shared -> FavaSubscriptions -> FavaRouting -> ... -> FavaRelayPools -> FavaEvents -> EventStore`).
  2. `fava` intentionally exposes no `observations()` or `subscriptions()` getter; `docs/specs/routing.md:1064` and Constitution Principle III mandate that routers use the exact same public `fava.subscribe(...)` operation as apps rather than a router-only lookup interface.
- **Decision**: Move `subscriptions: Mutex<FavaSubscriptions>`, `publications: FavaPublications`, and `encryption_store: Mutex<Option<Arc<dyn EncryptionStore>>>` inside `fava::Inner` so `Fava` is a single `Arc<Inner>`, add `Fava::downgrade(&self) -> WeakFava` and `WeakFava::upgrade(&self) -> Option<Fava>` (matching `fava_routing::Route::downgrade` / `WeakRoute`), and store `fava: WeakFava` in `OutboxRouter::Shared`. Also guard `FavaSubscriptions::subscribe` (`crates/fava-subscriptions/src/lib.rs:633`) with `scope.uses_routers().then(|| self.routing.clone())` so unrouted `.only_on_relays(...)` subscriptions never retain `FavaRouting` in their refilter task.
- **Rationale**:
  - Total diff in `crates/fava/src/lib.rs` is ~25 lines across 11 existing field-access sites, with zero breaking public API changes (`with_recent_check_capacity` and `with_encryption_store` keep their exact signatures).
  - Completely self-contained: Plan `006` lands independently of Plan `009` (and satisfies Audit Plan `009` item 4 as a clean byproduct without expanding `006` into `009`'s other items).
  - Preserves Constitution Principle III: `OutboxRouter` keeps calling `fava.subscribe(...)`.
- **Drop trace**: When all external `Fava` handles and active routes/subscriptions drop, `Arc<fava::Inner>` reaches strong count 0 -> `Inner.routing` drops -> `FavaRouting` drops -> `OutboxRouter::Shared::drop` aborts all held `run_held` tasks -> held cache-only `Subscription`s drop (their `FavaSubscriptions` task is `None` because `use_relays(false)`) -> `FavaEvents` worker thread and `EventStore` writer thread exit.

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
  2. In `open_for`: release the `entries` mutex before calling `fava.subscribe(...).use_relays(false)...start()` for unknown keys; re-acquire `entries` to insert/merge entries (handling any concurrent `open_for` race cleanly) and drain synchronous `changes.try_recv()` backfill; build a `Lookup` **only** for `still_unknown` keys remaining `State::Pending`; snapshot `indexers` under the `entries` lock; release the `entries` lock; abort evicted tasks; then call `lookup.search(...)` for each snapshotted indexer outside the `entries` lock (with relay deduplication in `Lookup::search` so a concurrent `OutboxRouter::add` cannot double-subscribe the same relay).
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
- **Empty indexers (`OutboxRouter::build([])`)**: Intentionally specified in `docs/specs/routing.md` A27/A29/A31 and tested at `crates/routers/outbox/src/lib.rs:909-929`. Left untouched pending an explicit owner ruling.
