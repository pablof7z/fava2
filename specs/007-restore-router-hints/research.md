# Research & Design Decisions: Restore `fava-router-hints`

## 1. Historical Baseline & Current `fava2` Contracts

- **Historical implementation**: `git show fd9e4d1c:crates/fava-router-hints/src/lib.rs` (2026-10-09, *"Make relay hints a fixed event-cache lookup"*) implemented `RelayHints` in ~95 lines of production Rust before `c11cde96` (2026-10-13) deleted all four router crates. `fava-router-app`, `fava-router-outbox`, and `fava-router-fallback` were subsequently restored under `crates/routers/`; `fava-router-hints` was left behind even though `docs/specs/routing.md`, `docs/specs/boundaries.md`, `docs/specs/product.md`, and `docs/specs/fava.md` still specify it.
- **What improved in `fava2` since `fd9e4d1c`**:
  1. `fava-primitives` replaced the external `nostr` crate (`EventId`, `FilterSnapshot`, `RelayUrl`, `SingleLetterTag`, `KIND_COMMENT`).
  2. `fava_events::FavaEvents::query(&self, filters: &[FilterSnapshot], admitted_relays: Option<&BTreeSet<RelayUrl>>) -> Vec<EventWithRelays>` (`crates/fava-events/src/lib.rs:164-178`) delegates directly to infallible `EventCache::query`, schedules NIP-40 expirations for returned records, and interns the returned `Arc<Event>` copies.
  3. `EventWithRelays::relays` (`crates/fava-event-model/src/lib.rs:10-16`) already holds strictly confirmed relays (*"the relays that accepted it (answered `OK` true) or showed it (returned it on a REQ). A relay an event is merely intended for is not in `relays`."*), so no `Source::Local` filtering is needed.
  4. `EventCache::query` explicitly guarantees (`crates/fava-event-store/src/lib.rs:51-54`) that an `ids` filter uses the ID count as limit (not capped at `DEFAULT_QUERY_LIMIT`), returns the exact stored version even if superseded by a newer replaceable event, and excludes removed/expired events.
  5. `Fava::builder(store, cache, pool).routers([...]).build()?` (`docs/specs/fava.md` A56, A58) passes `&RouterContext` (exposing `ctx.events() -> FavaEvents`) to `PreparedRouter::new` in the strict bottom-up runtime DAG (`docs/specs/routing.md` A39).

## 2. Constructor Signature & Zero-Cycle Ownership

- **Decision**: Expose zero-argument `RelayHints::build() -> PreparedRouter` (and keep `RelayHints::new(events: FavaEvents) -> Self` private, matching `AppRouter`, `OutboxRouter`, and `FallbackRouter` per `docs/specs/routing.md` A34, A39). Derive `Clone` on `RelayHints` so `fava.router::<RelayHints>()` works consistently with the other routers.
- **Rationale**:
  - `PreparedRouter::new(|ctx| Self::new(ctx.events()))` reads `FavaEvents` directly from `RouterContext::events()` (`docs/specs/routing.md` A39, `docs/specs/fava.md` A58) with **zero ownership cycle** (`FavaRouting -> RelayHints -> FavaEvents -> EventCache` points strictly downward in the DAG).
  - Eliminates passing `Arc::clone(&cache)` a second time at `Fava::builder(...)` call sites and eliminates `AnyEventCache` plumbing in Swift/UniFFI.
  - Using `FavaEvents::query` instead of raw `EventCache::query` also reuses `FavaEvents`'s event interning and expiration scheduling without adding any cache getter to `Fava`.
- **Alternatives considered**:
  - Taking `event_cache: Arc<dyn EventCache>` as an argument to `RelayHints::build(event_cache)`: previously needed when `PreparedRouter::new` received `&Fava` (which intentionally exposes no cache/events getter); superseded by Option B's `RouterContext::events()` (`2026-12-03`, `docs/specs/routing.md` A39).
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
  - Scoping uppercase `"E"` / `"A"` on publications strictly to `KIND_COMMENT` (`1111`) mirrors [`018-recipient-inbox-routing`](../018-recipient-inbox-routing/spec.md)'s scoping of uppercase `"P"` in `fava-routing::recipients` so unrelated kinds are unaffected.

## 4. Interaction with `fava-routing` and Other Built-in Routers

- **Zero `fava-routing` changes**: `ReadRouteRequest` has no `event_references` (removed 2026-10-26 per `docs/specs/routing.md:812-814` A6). NIP-19 `nevent`/`naddr`/`nprofile` read hints remain a separate follow-up (`docs/specs/routing.md:1160-1167`).
- **`covers` is always empty (`BTreeSet::new()`)**:
  - On reads with `authors` or `#p`, `OutboxRouter` and `FallbackRouter` still cover the pubkeys because `RelayHints` covers no pubkeys.
  - On `ids` / `#e` / `#q` / `#E` reads (which have neither `authors` nor `#p`), `RelayHints` emits `read.filters().to_vec()`; when `RelayHints` finds a seen relay, `FallbackRouter` sees the whole filter already carried (`earlier.iter().any(|d| d.filters.contains(filter))`) and avoids redundant fallback traffic; when `RelayHints` finds nothing, `FallbackRouter` covers it.
  - On publications, `RelayHints` emits empty `filters` and empty `covers`, adding hint and provenance relays without suppressing `OutboxRouter` or `FallbackRouter`.
- **Completion (`finished: true`, `changes() -> None`)**: Matches `docs/specs/routing.md` A12 and A27; never delays `RouteState::finished()` or publication terminality.

## 5. UniFFI Feature Parity

- **Decision**: Include a minimal `src/uniffi.rs` gated behind `#[cfg(feature = "uniffi")]` exporting zero-argument `relayHints() -> Arc<PreparedRouter>`, matching `crates/routers/{app,outbox,fallback}/src/uniffi.rs`.
- **Rationale**: Because `RelayHints::build()` reads `FavaEvents` from `RouterContext::events()`, Swift callers need no `AnyEventCache` parameter at all, and `tools/uniffi.bzl` already supports the exact same `BUILD.bazel` pattern across all router crates. Keeping it behind the optional `uniffi` feature adds zero cost to Rust-only builds.
