# Implementation Plan: Outbox Router Correctness and Routing Hygiene

- **Branch**: `006-outbox-router-correctness`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land eleven focused, verified correctness fixes across `fava`, `fava-subscriptions`, `fava-routing`, `fava-router-outbox`, `fava-router-fallback`, and `fava-profile` documentation: break the `OutboxRouter::Shared.fava` strong `Arc` cycle via `WeakFava`, gate `kind:3` / `10000..=19999` / `>= 5` `p`-tag inbox fan-out and NIP-22 `"P"` recipients in `fava-routing::recipients`, backfill local cache before indexer queries with active-route LRU pinning, fix live kind-10002 replacement in `pick_relays`, deduplicate `RelayList::parse`, stop caching indexer `CLOSED` as `State::NoList`, align `#p`-only read handoff and limited-filter narrowing between `fava-router-outbox` and `fava-router-fallback`, and correct `fava-profile`'s stale documentation.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava`, `fava-subscriptions`, `fava-routing`, `fava-router-outbox`, `fava-router-fallback`, `fava-profile` (docs only) |
| Dependencies added | None |
| Public API additions | `Fava::downgrade(&self) -> WeakFava`, `WeakFava::upgrade(&self) -> Option<Fava>` in `fava` (zero breaking changes) |
| Independence from other plans | Completely self-contained; does not require Plan `007` or Plan `009` to land first |
| Validation | Unit & integration tests + doctests across all six crates under `tools/bazelw test` and `cargo test` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly enforces verbatim user rulings: kind `3` / `10xxx`–`1xxxx` / `>= 5` `p`-tag inbox exclusion (`2026-12-03` Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`, superseding `2026-07-11` `11725/transcript^27,^28`; recorded in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md` A36–A38), cache-before-indexer (`docs/specs/routing.md` A15, `794/transcript^10829`), `CLOSED` retryability (A15/A27), and the 2026-11-06 deferral of indexer reads (`docs/EXPLICIT_REQUIREMENTS.md`). Leaves empty-indexer `routing_finished` (A27/A29/A31) untouched for an owner decision. Records the `10_000..=19_999` range, distinct valid pubkey counting, and combined `"p"`+`"P"` `kind:1111` counting as explicit assumptions A36–A38 in `docs/specs/routing.md`. |
| II. One Owner per Concern | Places publication recipient selection once in `fava-routing::recipients` so `fava-router-outbox` and `fava-router-fallback` stay consistent. Keeps eviction pinning, cache backfill, and indexer settlement strictly inside `fava-router-outbox`. Keeps `Fava` ownership teardown inside `fava` via `WeakFava`. |
| III. One Way to Do a Thing | `fava-router-outbox` continues calling the ordinary public `fava.subscribe(...)` operation (through `WeakFava::upgrade`) with zero router-only lookup interface. |
| IV. Build the Smallest Sound Design | ~150–200 net LOC across six surgical edits; zero new crates, zero new dependencies, zero `fava-routing` trait changes, and no speculative refactors (shared kind-10002 watch and `fava-relay-list` remain out of scope). |
| V. Prefer Clean Breaks to Technical Debt | Removes `if filter.limit.is_none()` guards, removes retired-relay overcounting, removes permanent `NoList` caching on `CLOSED`, and removes the sibling-field split in `Fava` with zero compatibility shims. |

All five constitution principles pass.

## Planned Code Changes

### 1. `crates/fava/src/lib.rs` & `crates/fava-subscriptions/src/lib.rs` — Break Strong `Arc` Cycle

- **`crates/fava/src/lib.rs:50-60, 152-157, 201-237, 265-267, 307-314, 377-395, 444, 468-473`**:
  - Move `subscriptions: Mutex<FavaSubscriptions>`, `publications: FavaPublications`, and `encryption_store: Mutex<Option<Arc<dyn EncryptionStore>>>` into `Inner`.
  - Reduce `Fava` to `pub struct Fava { inner: Arc<Inner> }`.
  - Add `#[derive(Clone)] pub struct WeakFava(Weak<Inner>);` with `Fava::downgrade(&self) -> WeakFava` and `WeakFava::upgrade(&self) -> Option<Fava>`.
  - Update `with_recent_check_capacity` and `with_encryption_store` to mutate the fields inside `self.inner` in place (preserving exact public signatures).
  - Re-export `WeakFava` at crate root.
- **`crates/fava-subscriptions/src/lib.rs:633-649`**:
  - Capture `let routing = scope.uses_routers().then(|| self.routing.clone());` so unrouted subscriptions (`.only_on_relays(...)`) never hold a strong `FavaRouting` in their refilter task.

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

- **Weak `Fava` (`:55-66, 189-197, 247-254, 353-360`)**:
  - Change `Shared.fava` from `Fava` to `WeakFava` (`fava.downgrade()`).
  - Gracefully no-op in `open_for` / `Lookup::search` if `self.shared.fava.upgrade()` returns `None`.
- **Active-route LRU pinning (`:162-229, 259-272, 425-429, 491-496`)**:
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
- **Tests (`crates/routers/outbox/src/lib.rs:742+`)**:
  - Add regression tests for: `Fava` teardown cycle break, kind-3/`1xxxx` zero recipient lookups, cold-start cache hit with zero indexer `REQ`s, same-route and concurrent-route LRU pinning, live full and partial kind-10002 replacement on open routes, duplicate `r` tags with `author_max_write_relays`, indexer `CLOSED` finishing without caching `NoList` vs `EOSE` caching `NoList`, `#p` coverage, and limited-filter narrowing.

### 4. `crates/routers/fallback/src/lib.rs` & `tests.rs` — Symmetric `#p` Handoff & Limited Narrowing

- **`crates/routers/fallback/src/lib.rs:107-131`**:
  - Remove `if filter.limit.is_none()` guard on `authors` narrowing.
  - Add `#p` branch when `filter.authors.is_none()` and `#p` contains valid hex pubkeys: subtract `covered`, narrow `#p` to `remaining` (preserving `limit`), and emit `covers: remaining`.
  - Fall back to exact-filter containment check only when a filter has neither `authors` nor valid `#p` pubkeys.
- **`crates/routers/fallback/src/tests.rs`**:
  - Update `limited_reads_stay_whole_when_only_some_authors_are_covered` (`:140-154`) to assert limited reads narrow `authors` to uncovered authors while preserving `.limit(5)`.
  - Add tests for `#p` full coverage, partial `#p` coverage with `AppRouter` present, limited `#p` narrowing, and kind-3/`1xxxx`/`>= 5` `p`-tag publications staying silent once the author is covered.

### 5. Documentation & Spec Reconciliation

- **`crates/fava-profile/src/lib.rs:23-24`** & **`crates/fava-profile/README.md:92`**: Fix inaccurate indexer-read claim for `fava.profile(key)`.
- **`crates/routers/outbox/README.md`** & **`crates/routers/fallback/README.md`**: Update limited-filter, `#p` `covers`, `CLOSED` retry, and `WeakFava` descriptions.
- **`crates/fava/README.md:47`**: Remove stale note claiming routers holding a `Fava` clone miss `with_recent_check_capacity`.
- **`docs/specs/routing.md`**: Reconcile A13 (limited-filter narrowing, `#p` `covers`, `RelayList` dedup, live replacement), A15 (`CLOSED` retryability, cache-before-indexer), A18 (`FallbackRouter` `#p` and limited-filter narrowing), and mark A36–A38 (`recipients` kind-3/`10_000..=19_999`/`>= 5` gate and `KIND_COMMENT` `"P"`) built, removing its `Requested, not met by master` bullet.
- **`docs/specs/fava.md:870-871, 1475`**: Update `WeakFava` cycle break and `Arc<Inner>` consolidation notes.
