# Feature Specification: `#p`-Only Read Handoff and Limited-Filter Narrowing

- **Feature Branch**: `019-read-narrowing-and-fallback`
- **Created**: 2026-12-03
- **Status**: Draft
- **Audit Reference**: [NMP vs `fava2` Architectural Audit](../../docs/notes/nmp-audit/README.md) (Part 4 verification log — extracted from `006-outbox-router-correctness` Slice 4)
- **Specs Affected**: [`docs/specs/routing.md`](../../docs/specs/routing.md)

## Problem & Goal

`fava-router-outbox` and `fava-router-fallback` currently diverge on `#p`-only read coverage and skip per-relay pubkey narrowing whenever a read filter carries a `limit`:

1. **Broken `#p`-only read handoff to `fava-router-fallback`**: `fava-router-outbox` narrows `#p`-only reads per relay while emitting `covers: BTreeSet::new()`. Because `fava-router-fallback` falls through to its authorless branch (`!earlier.iter().any(|d| d.filters.contains(filter))`), a multi-pubkey `#p` read fully covered across disjoint relays unconditionally triggers `fava-router-fallback` — while installing `fava-router-app` ahead of them emits the whole unnarrowed filter with empty `covers`, suppressing `fava-router-fallback` even for completely uncovered `#p` pubkeys.
2. **Limited filters skip `authors`/`#p` narrowing**: `if filter.limit.is_none()` skips narrowing in both `fava-router-outbox` and `fava-router-fallback`. Because paginated feeds (such as `fava-feed`) attach `.limit(...)` to multi-author filters, every picked relay receives all ~1,000 authors (~67 KB per `REQ`) and unrelated authors on a relay crowd out the assigned authors' `limit` slots.

This feature aligns `#p`-only read coverage handoff over `Destination.covers` between `fava-router-outbox` and `fava-router-fallback` (including composition with `fava-router-app`) and narrows `authors` and `#p` pubkey sets on every read filter regardless of `filter.limit`.

### Out of Scope

- **Strict bottom-up runtime DAG (`RouterContext`, `AuthContext`)**: Landed in [`016-router-context-dag`](../016-router-context-dag/spec.md).
- **Publication recipient inbox gating (`kind:3`, `10_000..=19_999`, `< 5` distinct recipients, NIP-22 `"P"`)**: Tracked separately in [`018-recipient-inbox-routing`](../018-recipient-inbox-routing/spec.md).
- **`fava-router-outbox` cache backfill, LRU active-route pinning, live kind-10002 replacement, `RelayList::parse` dedup, and indexer `CLOSED` vs `EOSE`**: Tracked separately in [`006-outbox-router-correctness`](../006-outbox-router-correctness/spec.md).
- **`fava-profile` documentation accuracy**: Verified already accurate on `master` (`crates/fava-profile/src/lib.rs:21-22` and `crates/fava-profile/README.md:92-93` already state that `fava-router-outbox` uses indexers to resolve the author's relay list and reads kind `0` from the author's own write relays); no changes required.

## User Scenarios & Testing

### User Story 1 — Symmetric `#p`-Only Read Coverage Handoff Across `OutboxRouter`, `AppRouter`, and `FallbackRouter` (Priority: P1)

When an application runs an authorless read naming pubkeys in `#p`, `fava-router-outbox` populates `Destination.covers` with the `#p` pubkeys each picked relay serves, and `fava-router-fallback` subtracts covered pubkeys and narrows `#p` to only the uncovered pubkeys — behaving identically whether or not `fava-router-app` is installed ahead of them.

**Why this priority**: Eliminates redundant fallback traffic when all `#p` pubkeys are covered on disjoint relays and fixes silent omission of uncovered `#p` pubkeys when `fava-router-app` is installed alongside `fava-router-outbox` and `fava-router-fallback`.

**Independent Test**: Router composition tests pairing `fava-router-outbox`, `fava-router-app`, and `fava-router-fallback` on multi-pubkey `#p` reads (fully covered on disjoint relays, partially covered with `AppRouter` present, and malformed/empty `#p`).

**Acceptance Scenarios**:

1. **Given** `OutboxRouter` + `FallbackRouter` and a `#p:[alice, bob]` read where Alice and Bob have disjoint read relays, **When** both relay lists are resolved, **Then** `OutboxRouter` populates `Destination.covers` with `{alice}` on Alice's relay(s) and `{bob}` on Bob's relay(s), and `FallbackRouter` emits no destination.
2. **Given** `AppRouter` + `OutboxRouter` + `FallbackRouter` and a `#p:[alice, bob]` read where only Alice has a relay list, **When** routed, **Then** `FallbackRouter` emits `#p:[bob]` with `covers: {bob}` even though `AppRouter` emitted the full original filter with empty `covers`.
3. **Given** an authorless read with no `#p` tag (or `#p` containing no valid hex `PublicKey`), **When** routed through `FallbackRouter`, **Then** `FallbackRouter` preserves its existing exact-filter containment check (`!earlier.iter().any(|d| d.filters.contains(filter))`).

---

### User Story 2 — Narrow `authors` and `#p` Read Filters Even When `filter.limit` Is Set (Priority: P1)

When an application runs a read filter with `.limit(N)` and multiple `authors` or `#p` pubkeys, both `fava-router-outbox` and `fava-router-fallback` narrow the filter sent to each relay to the pubkeys that relay serves while preserving `.limit(N)`.

**Why this priority**: Prevents sending ~1,000-author filters to every relay on paginated `fava-feed` requests and prevents unrelated authors from crowding out assigned authors' `limit` slots.

**Independent Test**: Unit and router composition tests in `fava-router-outbox` and `fava-router-fallback` routing `.limit(20)` / `.limit(5)` filters with `authors:[alice, bob]` and `#p:[alice, bob]`.

**Acceptance Scenarios**:

1. **Given** a read filter carrying `.limit(20)` and `authors:[alice, bob]` where `OutboxRouter` assigns `alice` to `r1` and leaves `bob` uncovered, **When** routed through `OutboxRouter` and `FallbackRouter`, **Then** `r1` receives `authors:[alice], limit:20` and `FallbackRouter` receives `authors:[bob], limit:20`.
2. **Given** a read filter carrying `.limit(20)` and `#p:[alice, bob]` where `OutboxRouter` assigns `alice` to `r1` and leaves `bob` uncovered, **When** routed through `OutboxRouter` and `FallbackRouter`, **Then** `r1` receives `#p:[alice], limit:20` and `FallbackRouter` receives `#p:[bob], limit:20`.

---

### Edge Cases

- **Invalid or malformed `#p` filter values**: An authorless filter whose `#p` tag contains no valid hex `PublicKey` values falls through to `FallbackRouter`'s authorless exact-filter check (`!earlier.iter().any(|d| d.filters.contains(filter))`).
- **Mixed valid and invalid `#p` values**: Valid hex pubkeys are parsed and routed/covered normally; once uncovered valid pubkeys remain, `#p` is narrowed to those uncovered hex keys.
- **Filter with both `authors` and `#p`**: `authors` takes precedence in both `fava-router-outbox` and `fava-router-fallback`, matching `docs/specs/routing.md` A13 (`#p` applies only when `filter.authors.is_none()`).

## Requirements

### Functional Requirements

- **FR-001**: `fava-router-outbox` MUST populate `Destination.covers` with the served pubkeys for both `Basis::Authors` and `Basis::Tagged` (`#p`-only) reads.
- **FR-002**: `fava-router-fallback` MUST handle authorless read filters containing at least one valid hex `#p` pubkey symmetrically to `authors` filters: subtract `earlier` `covers`, narrow `#p` to the remaining uncovered pubkeys, and emit `covers: remaining`.
- **FR-003**: `fava-router-fallback` MUST preserve its exact-filter containment check (`!earlier.iter().any(|d| d.filters.contains(filter))`) only for filters with neither `authors` nor valid `#p` pubkeys.
- **FR-004**: Both `fava-router-outbox` and `fava-router-fallback` MUST narrow `authors` and `#p` pubkey sets on read filters regardless of whether `filter.limit` is `Some(_)` or `None`, preserving `filter.limit`.

### Key Entities

- **`Destination.covers`** (`crates/fava-routing/src/lib.rs`): Doc comment updated to reflect that read destinations cover `authors` or `#p` pubkeys (no structural or type changes).

## Success Criteria

- **SC-001**: A `#p:[alice, bob]` read covered across disjoint relays by `fava-router-outbox` produces zero destinations from `fava-router-fallback`.
- **SC-002**: With `AppRouter` + `OutboxRouter` + `FallbackRouter`, a `#p:[alice, bob]` read with only Alice resolved sends `#p:[bob]` (covering `{bob}`) to `FallbackRouter`.
- **SC-003**: Limited read filters (`.limit(N)`) narrow `authors` and `#p` per relay in both `fava-router-outbox` and `fava-router-fallback` while preserving `.limit(N)`.
- **SC-004**: `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` and `tools/bazelw test //crates/fava-routing/... //crates/routers/outbox/... //crates/routers/fallback/...` pass cleanly, and `docs/specs/routing.md` plus crate READMEs are reconciled.
