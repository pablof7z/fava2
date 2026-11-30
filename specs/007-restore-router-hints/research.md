# Research & Design Decisions: Restore `fava-router-hints`

## 1. Historical Baseline & Current `fava2` Contracts

- **Historical implementation**: `git show fd9e4d1c:crates/fava-router-hints/src/lib.rs` (2026-10-09, *"Make relay hints a fixed event-cache lookup"*) implemented `RelayHints` in ~95 lines of production Rust before `c11cde96` (2026-10-13) deleted all four router crates. `fava-router-app`, `fava-router-outbox`, and `fava-router-fallback` were subsequently restored under `crates/routers/`; `fava-router-hints` was left behind even though `docs/specs/routing.md`, `docs/specs/boundaries.md`, `docs/specs/product.md`, and `docs/specs/fava.md` still specify it.
- **What improved in `fava2` since `fd9e4d1c`**:
  1. `fava-primitives` replaced the external `nostr` crate (`EventId`, `FilterSnapshot`, `RelayUrl`, `SingleLetterTag`, `KIND_COMMENT`).
  2. `fava_event_store::EventCache::query(&self, filters: &[FilterSnapshot], admitted_relays: Option<&BTreeSet<RelayUrl>>) -> Vec<EventWithRelays>` (`crates/fava-event-store/src/lib.rs:60-64`) is now **infallible** (no `.expect(...)` panic on storage error needed).
  3. `EventWithRelays::relays` (`crates/fava-event-model/src/lib.rs:10-16`) already holds strictly confirmed relays (*"the relays that accepted it (answered `OK` true) or showed it (returned it on a REQ). A relay an event is merely intended for is not in `relays`."*), so no `Source::Local` filtering is needed.
  4. `EventCache::query` explicitly guarantees (`crates/fava-event-store/src/lib.rs:51-54`) that an `ids` filter uses the ID count as limit (not capped at `DEFAULT_QUERY_LIMIT`), returns the exact stored version even if superseded by a newer replaceable event, and excludes removed/expired events.
  5. `Fava::new` (`crates/fava/src/lib.rs:178-183`) now takes `event_cache: Arc<dyn EventCache>` and `routers: impl IntoIterator<Item = PreparedRouter>` (per `docs/specs/routing.md` A34).

## 2. Constructor Signature & Zero-Cycle Ownership

- **Decision**: Expose `RelayHints::build(event_cache: Arc<dyn EventCache>) -> PreparedRouter` (and keep `RelayHints::new(event_cache: Arc<dyn EventCache>) -> Self` private, matching `AppRouter`, `OutboxRouter`, and `FallbackRouter` per `docs/specs/routing.md:1003-1007` A34). Derive `Clone` on `RelayHints` so `fava.router::<RelayHints>()` works consistently with the other routers.
- **Rationale**:
  - Callers already construct `cache: Arc<dyn EventCache>` before calling `Fava::new(store, Arc::clone(&cache), pool, [...])`. Passing `Arc::clone(&cache)` into `RelayHints::build(Arc::clone(&cache))` fits directly into the homogeneous `PreparedRouter` array without closures, boxing, or adding a cache getter to `Fava`.
  - `PreparedRouter::new(move |_| Self::new(Arc::clone(&event_cache)))` ignores `&_fava`, creating **zero ownership cycle** between `Fava`/`FavaRouting` and `RelayHints`.
  - Taking `Arc<dyn EventCache>` directly (instead of a generic `impl EventCache`) avoids double-`Arc` boxing (`Arc<Arc<EventStore<B>>>`) and matches `Fava::new`'s exact `Arc<dyn EventCache>` parameter type.
- **Alternatives considered**:
  - Reading `event_cache` from `&Fava` inside `PreparedRouter::new`: would require adding a new `Fava::event_cache()` public accessor solely for one router, violating `docs/specs/boundaries.md:1478-1479` (*"It adds no new owner or special facade lookup interface"*).
  - Making `RelayHints::new` public in addition to `build`: rejected per `docs/specs/routing.md` A34 (*"Each crate's `new` is private"*) and Constitution Principle III (one door for one job).

## 3. Tag Extraction Rules & NIP-22 Alignment

- **Reads (`RouteRequest::Read(read)`)**:
  - Extract `EventId`s from:
    - `filter.ids`
    - `filter.generic_tags.get(&SingleLetterTag::LOWERCASE_E)`
    - `filter.generic_tags.get(&SingleLetterTag::from_char('q').expect("ascii letter"))` (avoids adding a new constant to `fava-primitives` unless desired, keeping `007`'s diff minimal)
    - `filter.generic_tags.get(&SingleLetterTag::UPPERCASE_E)` (supports NIP-22 root-comment thread reads `Filter::new().kinds(1111).tag(UPPERCASE_E, root_id)`)
  - Parse tag values with `EventId::from_hex(value).ok()`.
- **Publications (`RouteRequest::Publication(event)`)**:
  - For every tag in `event.tags`:
    - Tag name `"e"` or `"a"`, plus `"E"` or `"A"` when `event.kind == KIND_COMMENT` (`1111`): if `values.get(2)` parses via `RelayUrl::parse`, insert into `hints`.
    - Tag name `"e"`, plus `"E"` when `event.kind == KIND_COMMENT` (`1111`): if `values.get(1)` parses via `EventId::from_hex`, insert into `ids` for cache provenance lookup.
- **Rationale**:
  - Matches NIP-01 / NIP-10 / NIP-22 tag layout (`["e", <id>, <relay-hint>, ...]`, `["a", <coord>, <relay-hint>, ...]`, `["E", <id>, <relay-hint>, ...]`, `["A", <coord>, <relay-hint>, ...]`) verified in `crates/fava-event-builder/src/lib.rs:459-476` and `fd9e4d1c:crates/fava-router-hints/src/lib.rs:38-48`.
  - Scoping uppercase `"E"` / `"A"` on publications strictly to `KIND_COMMENT` (`1111`) mirrors Plan `006`'s scoping of uppercase `"P"` in `fava-routing::recipients` so unrelated kinds are unaffected.

## 4. Interaction with `fava-routing` and Other Built-in Routers

- **Zero `fava-routing` changes**: `ReadRouteRequest` has no `event_references` (removed 2026-10-26 per `docs/specs/routing.md:812-814` A6). NIP-19 `nevent`/`naddr`/`nprofile` read hints remain a separate follow-up (`docs/specs/routing.md:1160-1167`).
- **`covers` is always empty (`BTreeSet::new()`)**:
  - On reads with `authors` or `#p`, `OutboxRouter` and `FallbackRouter` still cover the pubkeys because `RelayHints` covers no pubkeys.
  - On `ids` / `#e` / `#q` / `#E` reads (which have neither `authors` nor `#p`), `RelayHints` emits `read.filters().to_vec()`; when `RelayHints` finds a seen relay, `FallbackRouter` sees the whole filter already carried (`earlier.iter().any(|d| d.filters.contains(filter))`) and avoids redundant fallback traffic; when `RelayHints` finds nothing, `FallbackRouter` covers it.
  - On publications, `RelayHints` emits empty `filters` and empty `covers`, adding hint and provenance relays without suppressing `OutboxRouter` or `FallbackRouter`.
- **Completion (`finished: true`, `changes() -> None`)**: Matches `docs/specs/routing.md` A12 and A27; never delays `RouteState::finished()` or publication terminality.

## 5. UniFFI Feature Parity

- **Decision**: Include a minimal 15-line `src/uniffi.rs` gated behind `#[cfg(feature = "uniffi")]` exporting `relayHints(eventCache: Arc<dyn AnyEventCache>) -> Arc<PreparedRouter>`, matching `crates/routers/{app,outbox,fallback}/src/uniffi.rs` and `crates/fava/src/uniffi.rs:91-96`.
- **Rationale**: `fava-event-store` already exports `AnyEventCache` under its `uniffi` feature (`crates/fava-event-store/src/uniffi.rs:11`), and `tools/uniffi.bzl` already supports the exact same `BUILD.bazel` pattern across all router crates. Keeping it behind the optional `uniffi` feature adds zero cost to Rust-only builds.
