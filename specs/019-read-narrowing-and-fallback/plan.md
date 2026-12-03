# Implementation Plan: `#p`-Only Read Handoff and Limited-Filter Narrowing

- **Branch**: `019-read-narrowing-and-fallback`
- **Date**: 2026-12-03
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Align `#p`-only read coverage handoff and limited-filter narrowing across `fava-router-outbox` and `fava-router-fallback` (Slice 4 extracted from `006-outbox-router-correctness`): populate `Destination.covers` for `#p` reads in `fava-router-outbox`, subtract covered `#p` pubkeys and narrow `#p` in `fava-router-fallback` (so `AppRouter` no longer suppresses uncovered `#p` fallback and covered disjoint `#p` reads stay off fallback), and remove the `if filter.limit.is_none()` guards in both routers so paginated filters narrow `authors` and `#p` per relay. (`fava-profile` documentation was verified already accurate on `master` and requires no change.)

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava-routing` (doc comment only), `fava-router-outbox`, `fava-router-fallback` |
| Dependencies added | None |
| Public API changes | None (behavioral fixes over existing `Destination.covers` and read-filter narrowing contracts) |
| Validation | `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` and `tools/bazelw test //crates/fava-routing/... //crates/routers/outbox/... //crates/routers/fallback/...` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Replaces two unreviewed agent choices explicitly flagged as agent choices in `docs/specs/routing.md` A13 and A18 (leaving `#p` `covers` empty and keeping limited filters whole). |
| II. One Owner per Concern | Each router stays scoped to its own job: `fava-router-outbox` declares which `#p` pubkeys its relays serve via `Destination.covers`; `fava-router-fallback` reacts solely to `earlier` destinations without knowing which routers exist. |
| III. One Way to Do a Thing | Both `authors` reads and `#p`-only reads use the exact same `Destination.covers` handoff and per-relay filter narrowing across `fava-router-outbox` and `fava-router-fallback`. |
| IV. Build the Smallest Sound Design | Zero new crates, zero new types, zero `fava-routing` struct or trait changes. |
| V. Prefer Clean Breaks to Technical Debt | Deletes both `if filter.limit.is_none()` guards and updates the old fallback test directly with zero compatibility flags. |

All five constitution principles pass.

## Planned Code Changes

### 1. `crates/fava-routing/src/lib.rs` & `README.md` — Doc Alignment

- Update the doc comment on `Destination.covers` (`crates/fava-routing/src/lib.rs`) and `crates/fava-routing/README.md` to state that read destinations cover the authors or `#p` pubkeys each relay serves.

### 2. `crates/routers/outbox/src/lib.rs` & `README.md`

- In `OutboxWork::routes` (`RouteRequest::Read`): emit `covers: served.clone()` for both `Basis::Authors` and `Basis::Tagged`.
- In `narrow`: remove the `if filter.limit.is_none()` guard so both `Basis::Authors` and `Basis::Tagged` narrow to `served` even when `filter.limit` is `Some(_)`.
- Add unit tests verifying `#p` `Destination.covers` population and limited `authors`/`#p` filter narrowing.
- Update `crates/routers/outbox/README.md` to reflect `#p` `covers` and limited-filter narrowing.

### 3. `crates/routers/fallback/src/lib.rs`, `tests.rs`, & `README.md`

- In `FallbackWork::routes` (`RouteRequest::Read`):
  - Remove `if filter.limit.is_none()` on `authors` narrowing so `narrowed.authors = Some(remaining.clone())` always runs (preserving `filter.limit`).
  - When `filter.authors` is `None`, extract valid hex pubkeys from `SingleLetterTag::LOWERCASE_P`:
    - If non-empty: compute `remaining = tagged.difference(&covered)`; if non-empty, narrow `SingleLetterTag::LOWERCASE_P` to `remaining` hex keys (preserving `filter.limit`) and emit `covers: remaining`.
    - If empty (no valid `#p` pubkeys): preserve `!earlier.iter().any(|d| d.filters.contains(filter))`.
- In `crates/routers/fallback/src/tests.rs`:
  - Update `limited_reads_stay_whole_when_only_some_authors_are_covered` to assert limited reads narrow `authors` to uncovered authors while preserving `.limit(5)`.
  - Add tests for `#p` full coverage across disjoint relays, partial `#p` coverage with `AppRouter`-style empty-`covers` whole-filter earlier destination, limited `#p` narrowing, and invalid/empty `#p` falling back to exact-filter containment.
- Update `crates/routers/fallback/README.md` to reflect `#p` coverage subtraction and limited-filter narrowing.

### 4. Spec Reconciliation (`docs/specs/routing.md`)

- Update `docs/specs/routing.md` A13, A18, and the built-in routers table to reflect `#p` `Destination.covers` handoff and limited-filter narrowing.
