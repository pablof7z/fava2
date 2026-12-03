# Research & Design Decisions: Outbox Router Cache & Relay-List State Machine Correctness

*(Note: Slice 1 — `RouterContext` DAG — landed in [`specs/016-router-context-dag/research.md`](../016-router-context-dag/research.md); Slice 2 — `fava-routing::recipients` — was extracted to [`specs/018-recipient-inbox-routing/research.md`](../018-recipient-inbox-routing/research.md); Slice 4 — `#p` coverage handoff and limited-filter narrowing — was extracted to [`specs/019-read-narrowing-and-fallback/research.md`](../019-read-narrowing-and-fallback/research.md).)*

## 1. Coordinating Cache-Before-Indexer Backfill with Active-Route LRU Pinning

- **Evidence**:
  - `crates/routers/outbox/src/lib.rs` currently calls `lookup.search(...)` **before** draining local cache backfill, violating `docs/specs/routing.md` A15 and holding the `entries` lock across `.start()` calls.
  - `evict_unused` relies solely on `entry.lookup.strong_count() == 0` to decide evictability. Once a prior route's `Arc<Lookup>` drops, a cached entry has `strong_count() == 0` and can be evicted either by the same route (naming `{cached} ∪ {capacity unknown}`) or by any concurrent route (naming `>= capacity` keys), stranding `entries.peek(&key) == None` and `finished == false` forever.
  - Fixing cache-before-indexer without pinning would make every cold-start cache hit carry `lookup: Weak::new()` (`strong_count() == 0`), exposing cache hits to immediate eviction.
- **Decision**:
  1. Add `active_routes: usize` to `Entry` and hold a `RoutePins { shared: Arc<Shared>, keys: BTreeSet<PublicKey> }` guard in `OutboxWork`. `evict_unused` only considers entries with `entry.active_routes == 0 && entry.lookup.strong_count() == 0`. `RoutePins::drop` uses `entries.peek_mut(key)` so dropping a route does not perturb LRU recency.
  2. In `open_for`: release the `entries` mutex before calling `ctx.subscribe(...).use_relays(false)...start()` for unknown keys; re-acquire `entries` to insert/merge entries (handling any concurrent `open_for` race cleanly) and drain synchronous `changes.try_recv()` backfill; build a `Lookup` **only** for `still_unknown` keys remaining `State::Pending`; snapshot `indexers` under the `entries` lock; release the `entries` lock; abort evicted tasks; then call `lookup.search(...)` for each snapshotted indexer outside the `entries` lock (with relay deduplication in `Lookup::search` so a concurrent `OutboxRouter::add` cannot double-subscribe the same relay).
- **Alternatives considered**: Keeping `Lookup` alive for cache hits just to pin them (rejected: couples cache pinning to indexer lookup lifetimes and still fails once an earlier route drops).

## 2. Live Kind-10002 Replacement in `pick_relays` & `RelayList::parse` Deduplication

- **Live replacement (`pick_relays`)**:
  - Current code checks `picked.values().filter(|authors| authors.contains(author)).count() >= RELAYS_PER_AUTHOR`. Retired relays remain in `picked` because routes are grow-only (`docs/specs/routing.md` A7), so after a full or partial replacement the author already has 2 retired entries in `picked` and new relays are skipped.
  - **Fix**: Count only relays still present in the author's current candidate list: `picked.iter().filter(|(relay, authors)| authors.contains(author) && relays.contains(relay)).count() >= RELAYS_PER_AUTHOR`. Stability for unchanged lists and grow-only route behavior are both preserved.
- **`RelayList::parse` deduplication**:
  - Current code pushes duplicate `r` tags (including trailing-slash/case variants normalized by `RelayUrl`) into `list.read` and `list.write`, consuming `author_max_write_relays` slots before `BTreeMap` collapses them.
  - **Fix**: Deduplicate in first-seen order (`if !list.read.contains(&relay)` / `if !list.write.contains(&relay)`), preserving `docs/specs/routing.md` A13 (*"in the selected relay-list order"*).

## 3. Indexer `CLOSED` Without Persisting `State::NoList`

- **Evidence**:
  - `docs/specs/routing.md` (A15): *"An indexer's EOSE records NoList for pubkeys still unfound. ... A failed lookup leaves the pubkeys unresolved for a later route to retry."*
  - `docs/specs/routing.md` (A27): *"OutboxRouter is finished when each pubkey of the request has a list or a recorded NoList, or no lookup is still asking for it (a failed subscribe; with no indexers the pubkey stays pending, A29)"*.
  - Existing tests `an_indexer_closing_the_request_finishes_the_lookup_without_a_list` and `removing_the_indexer_still_unanswered_concludes_the_lookup` both require `route.snapshot().finished()` to become `true` on `CLOSED`.
- **Decision**: Track per-indexer answers in `Searches` as `BTreeMap<RelayUrl, IndexerAnswer>` (`Eose` vs `Closed`, where `Eose` overrides `Closed` if a relay reconnects and later sends `EOSE`) plus `concluded: bool`.
  - When every current indexer (non-empty, preserving A29) is in `answers`: set `concluded = true`.
  - Only if **every** current indexer answered `IndexerAnswer::Eose` does `Lookup` call `self.shared.no_list(*key)`.
  - If any current indexer answered `IndexerAnswer::Closed`, `State::NoList` is **not** written; `self.shared.changed()` wakes open routes, and `OutboxWork::routes` treats a `Pending` key as finished for that route if the route holds a `Lookup` covering that key whose `concluded == true`.
  - In `open_for`: if an existing `State::Pending` entry's attached `Lookup` is already `concluded` (failed via `CLOSED`), start a fresh `Lookup` so a new route retries even while the earlier route is still open.
  - In `Lookup::drop`: pop a `State::Pending` entry only when `entry.active_routes == 0` and `entry.lookup` no longer points to another live `Lookup`.

## 4. Ruling-Respected Exclusions

- **Empty indexers (`OutboxRouter::builder([]).build()`)**: Intentionally specified in `docs/specs/routing.md` A27/A29/A31 and tested in `crates/routers/outbox/src/lib.rs`. Left untouched pending an explicit owner ruling.
- **No indexer read routing for kinds `0`, `3`, `10000..=19999`**: Governed by `docs/specs/routing.md` (`## Design`, Built-in routers) and the user's 2026-11-06 ruling (`docs/EXPLICIT_REQUIREMENTS.md`).
