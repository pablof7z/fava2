# Research & Design Decisions: `#p`-Only Read Handoff and Limited-Filter Narrowing

## 1. `#p`-Only Read Handoff via `Destination.covers`

- **Evidence**:
  - `docs/specs/routing.md` A13 explicitly notes that leaving a `#p` read's `Destination.covers` empty is an unreviewed agent choice (*"a `#p` read's destination covering no one (so `FallbackRouter` still takes it unless an earlier destination carries the filter whole) are agent choices"*).
  - Because `fava-router-outbox` narrows each `#p` filter per relay (`narrow(filter, Basis::Tagged, served)`), the narrowed filter never equals the original multi-pubkey `filter`. Consequently:
    - With `OutboxRouter` + `FallbackRouter`, a `#p:[alice, bob]` read where Alice and Bob are covered on disjoint relays still triggers `FallbackRouter` for the whole filter.
    - With `AppRouter` + `OutboxRouter` + `FallbackRouter`, `AppRouter` emits the whole unnarrowed filter (with `covers: []`), causing `FallbackRouter`'s `earlier.iter().any(|d| d.filters.contains(filter))` check to suppress fallback even when `bob` has zero outbox relays.
- **Decision**: Populate `covers: served.clone()` for both `Basis::Authors` and `Basis::Tagged` in `fava-router-outbox`, and in `fava-router-fallback` treat authorless filters with at least one valid `#p` hex pubkey symmetrically to `authors` filters: subtract `covered`, narrow `#p` to `remaining`, and emit `covers: remaining`.
- **Rationale**:
  - Reuses the existing `Destination.covers` contract with zero changes to `fava-routing` types or traits (Constitution Principle III & IV).
  - Truly authorless and `#p`-less filters (e.g., `ids`, `#e`, `#q`, `#E`, or kind-only reads) continue using `!earlier.iter().any(|d| d.filters.contains(filter))`, preserving `fava-router-hints` and `fava-router-app` behavior.

## 2. Keeping Per-Relay `authors`/`#p` Narrowing When `filter.limit` Is Set

- **Evidence**:
  - `docs/specs/routing.md` A13 and A18 explicitly mark keeping limited filters whole as an agent choice.
  - Paginated feeds (`crates/fava-feed/src/lib.rs`) attach `.limit(...)` to multi-author filters. Skipping narrowing sends all ~1,000 authors (~67 KB) to every selected relay, wasting bandwidth and allowing events from authors assigned to *other* relays to consume the relay's `limit` slots and crowd out the relay's assigned authors.
- **Decision**: Remove `if filter.limit.is_none()` in both `fava-router-outbox::narrow` and `fava-router-fallback`, narrowing `authors` and `#p` to the relay's served/remaining pubkeys while keeping `filter.limit` unchanged.
- **Rationale**: Each relay is asked only for the pubkeys it was chosen to serve, and `fava-subscriptions` / `fava-observations` already merge and sort results across relays.

## 3. Verified Baseline: `fava-profile` Documentation Already Accurate

- Inspected on `master` on 2026-12-03:
  - `crates/fava-profile/src/lib.rs:21-22`: `"(with fava-router-outbox, indexers resolve the author's relay list and kind 0 is read from the author's own write relays)."`
  - `crates/fava-profile/README.md:92-93`: `"Under fava's routers, fava-router-outbox uses indexers to resolve the author's relay list and reads kind 0 from the author's own write relays."`
- Both files already match `fava-router-outbox` and the user's 2026-11-06 ruling, so the earlier audit item for `fava-profile` docs is dropped as already resolved.
