# Feature Specification: Restore `fava-router-hints`

- **Feature Branch**: `007-restore-router-hints`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Reference**: [NMP vs `fava2` Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `007-restore-router-hints`)
- **Specs Affected**: [`docs/specs/routing.md`](../../docs/specs/routing.md), [`docs/specs/boundaries.md`](../../docs/specs/boundaries.md)

## Problem & Goal

`fava-router-hints` (`RelayHints`) was simplified to a single open-time event-cache lookup in `fd9e4d1c` (2026-10-09), deleted along with the other routers in `c11cde96` (2026-10-13), and never restored under `crates/routers/` alongside `fava-router-app`, `fava-router-outbox`, and `fava-router-fallback`. Yet it remains specified as one of the four built-in routers in `docs/specs/routing.md` (A1, A12, A26, A27, Design), `docs/specs/product.md:1260, 1273`, `docs/specs/boundaries.md:1439, 1477`, and `docs/specs/fava.md:1563`, backed by verbatim user rulings:

- *"Not publishing a reply to the relay where the parent event was read is a bug"* (`17539/transcript^3190`, `docs/EXPLICIT_REQUIREMENTS.md:2652`).
- *"for example REQ `#e`:[\<some-id\>] would mean: 1. load event some-id from the event-store; if not found: no route added by hints router 2. if some-id event is found in the event-store: return route hints of the relays where we've seen that event coming from. if we receive on the router a 'publish event x' and the event payload has a `["e", <event-id>, <marker>, <route-hint>]` the router returns `<route-hint>` as a target of where we should publish the event."* (`18915/transcript^857`, `docs/EXPLICIT_REQUIREMENTS.md:2693`, `docs/specs/routing.md:700`).

Without `fava-router-hints`, replies, comments, and reactions are never routed to the relays where the parent event was seen or hinted in `e`/`a` tags, and reads naming `ids`, `#e`, `#q`, or `#E` ignore confirmed provenance already held in `fava-event-store`.

This feature restores `crates/routers/hints` (`fava-router-hints`, type `RelayHints`) reading `FavaEvents` from `RouterContext::events()` via zero-argument `RelayHints::build() -> PreparedRouter` (`docs/specs/routing.md` A12, A39) — introducing zero `Fava` ownership cycles, zero redundant `Arc::clone(&cache)` plumbing, and zero changes to `fava-routing`.

### Out of Scope

- **NIP-19 `nevent` / `naddr` / `nprofile` read hints**: `ReadRouteRequest::event_references` was removed on 2026-10-26 (`docs/specs/routing.md:812-814` A6) and remains a separate follow-up (`docs/specs/routing.md:1160-1167`). `fava-routing`'s `RouteRequest` and `Router` traits are untouched in this plan.
- **Coordinate (`a`-tag) cache provenance lookup**: Following A12 (`docs/specs/routing.md:845-848`), `a`/`A` tags contribute their explicit relay hint cell (`values[2]`) while cache provenance queries run on event IDs (`ids`, `#e`, `#q`, `#E`, and publication `e`/`E` tags).
- **Live re-evaluation on later arrivals**: Per A12 (2026-10-09 user clarification), `RelayHints` performs one literal cache lookup in `open()` and retains that snapshot; it never watches live arrivals or wakes `RouterWork::changes()`.

## User Scenarios & Testing

### User Story 1 — Route Publications to Tag Relay Hints and Parent Provenance Relays (Priority: P1)

An application publishes a reply, NIP-22 comment, or reaction whose tags reference a parent event (via `e`/`a` tags, or `E`/`A` tags on `kind:1111`) that either carries an explicit relay hint URL or was previously seen on one or more relays in the local event cache. `RelayHints` routes the publication to those relays without covering any pubkey so `OutboxRouter` and `FallbackRouter` continue operating normally.

**Why this priority**: Directly fulfills the user's explicit bug ruling (*"Not publishing a reply to the relay where the parent event was read is a bug"*).

**Independent Test**: Seed an `EventStore` with a parent event seen on `wss://parent.example`, publish a reply referencing it (with and without explicit `e`/`a` relay hints), and assert `RelayHints` emits both explicit tag hints and `wss://parent.example` with empty `filters`, empty `covers`, and `finished: true`.

**Acceptance Scenarios**:

1. **Given** a cached event `E1` confirmed on `wss://parent.example` (via `EventWithRelays::relays`), **When** a reply publication carrying `["e", E1.id]` is routed through `RelayHints`, **Then** `RelayHints` emits `wss://parent.example` with `filters: []`, `covers: {}`, and `finished: true`.
2. **Given** a publication carrying `["e", id, "wss://hint-e.example", "reply"]` and `["a", "30023:<pk>:slug", "wss://hint-a.example"]`, **When** routed through `RelayHints`, **Then** `RelayHints` emits both `wss://hint-e.example` and `wss://hint-a.example` even if the referenced events are absent from the local cache.
3. **Given** a `kind:1111` (`KIND_COMMENT`) publication carrying `["E", root_id, "wss://root-hint.example", root_pk]` and `["A", "30023:<pk>:slug", "wss://addr-hint.example"]` where `root_id` was seen on `wss://root-seen.example`, **When** routed through `RelayHints`, **Then** `RelayHints` emits `wss://root-hint.example`, `wss://addr-hint.example`, and `wss://root-seen.example`.
4. **Given** a cached event `E1` that has only pending local `intended_relays` (`EventCache::set_intended_relays`) and zero confirmed `EventWithRelays::relays`, **When** a reply to `E1` is routed through `RelayHints`, **Then** `RelayHints` emits no destination for `E1` (pending intentions never masquerade as confirmed provenance).
5. **Given** `RelayHints` installed ahead of `FallbackRouter`, **When** a reply publication is routed, **Then** `RelayHints`'s empty `covers` does not suppress `FallbackRouter` from covering uncovered authors or recipients.

---

### User Story 2 — Route Event-Referencing Reads to Cached Event Provenance Relays (Priority: P1)

An application subscribes to a specific event by `ids`, replies by `#e` (or NIP-22 `#E`), or quotes by `#q`. `RelayHints` queries `FavaEvents` (`ctx.events().query(...)`) once at route open and routes the read's filters to every relay where any referenced event was previously seen.

**Why this priority**: Directly fulfills `18915/transcript^857` and `docs/specs/routing.md` A12/A21 for thread, quote, and event-ID reads.

**Independent Test**: Store events seen on distinct relays in `EventStore`, open `RouteRequest::read` filters with `ids`, `#e`, `#q`, and `#E`, and assert exact destination relays, full read filters, empty `covers`, and `finished: true`.

**Acceptance Scenarios**:

1. **Given** cached events `E1` (seen on `wss://r1.example`) and `E2` (seen on `wss://r2.example`), **When** a read filter names `ids: [E1.id]`, `#e: [E1.id]`, `#q: [E2.id]`, or `#E: [E1.id]`, **Then** `RelayHints` emits `wss://r1.example` / `wss://r2.example` carrying the read's filters, with `covers: {}` and `finished: true`.
2. **Given** a read filter naming an event ID not present in the local cache, **When** routed through `RelayHints`, **Then** `RelayHints` returns `destinations: []` and `finished: true` without querying any relay.
3. **Given** an already-open read route whose referenced event later arrives from a new relay `wss://later.example`, **When** `routes()` is called again on the open work, **Then** the open route retains its original open-time snapshot (`changes()` is `None`), while a new route opened afterward includes `wss://later.example`.
4. **Given** a replaceable event `V1` seen on `wss://old.example` that has since been superseded locally by a newer version `V2` on the same coordinate, **When** a read or reply references `V1.id` specifically, **Then** `FavaEvents::query` by `ids` still returns `V1` and `RelayHints` still emits `wss://old.example`.

---

### User Story 3 — Seamless Installation in `Fava::builder` via `RouterContext` with Zero Cycles (Priority: P2)

An application installs `RelayHints::build()` (zero arguments) in `Fava::builder(...).routers([...]).build()?` alongside `AppRouter`, `OutboxRouter`, and `FallbackRouter` (and Swift callers can construct it via zero-argument `relayHints()` when compiled with the `uniffi` feature), reading `FavaEvents` from `RouterContext::events()` with no `Fava` ownership cycle and no changes to `fava-routing`.

**Why this priority**: Matches the `PreparedRouter` assembly contract of all built-in routers (`docs/specs/routing.md` A34, A39) while avoiding redundant `Arc::clone(&cache)` / `AnyEventCache` plumbing and guaranteeing clean teardown in the strict bottom-up runtime DAG.

**Independent Test**: Assemble `Fava::builder(store, cache, pool).routers([RelayHints::build(), FallbackRouter::build([])]).build()?`, run a routed read and publication end-to-end over `MockTransport`, and verify `fava.router::<RelayHints>()` returns `Some(...)` and dropping `Fava` releases all resources cleanly.

**Acceptance Scenarios**:

1. **Given** `RelayHints::build()` listed in `Fava::builder(...).routers([...]).build()?`, **When** a subscription or publication runs through `Fava`, **Then** `RelayHints` reads `FavaEvents` from `RouterContext::events()` and participates in the router chain without retaining `Fava` or `FavaRouting`.
2. **Given** a `Fava` instance with an exclusive-relay or non-default session scope on other subscriptions, **When** `RelayHints` opens a route, **Then** its literal `FavaEvents::query(..., None)` lookup uses `admitted_relays = None` and is completely unaffected by any `Fava` scope.

---

### Edge Cases

- **Malformed or empty tag values**: `["e", "not-hex", "not-a-url"]`, `["e", id, ""]`, `["a", coord, "http://not-ws"]`, or short 1-element tags (`["e"]`) are silently skipped without panicking or dropping valid sibling tags.
- **Duplicate relay hints across tags and cache provenance**: Normalized and deduplicated in deterministic sorted order (`BTreeSet<RelayUrl>`).
- **Non-`KIND_COMMENT` events with uppercase `"E"` / `"A"` tags**: Ignored; uppercase `"E"` / `"A"` tag extraction applies strictly to `KIND_COMMENT` (`1111`).
- **Multiple filters in one `RouteRequest::Read`**: Event IDs are collected across all filters in `read.filters()`; each emitted `Destination` carries `read.filters().to_vec()`, matching `fd9e4d1c` and `AppRouter`.
- **Empty `ids` set**: When a request names no valid event IDs (e.g., author-only read or tag-only publication with no `e` tags), `RelayHints` skips calling `events.query(...)` altogether.
- **Expired or deleted cached events**: `FavaEvents::query` delegates to `EventCache::query` (which already filters out removed and expired events) and schedules expirations, so `RelayHints` automatically avoids routing from deleted/expired cache rows without duplicating expiry logic.

## Requirements

### Functional Requirements

- **FR-001**: Add crate `crates/routers/hints` (package `fava-router-hints`, library `fava_router_hints`) exporting `#[derive(Clone)] pub struct RelayHints` implementing `fava_routing::Router`.
- **FR-002**: Expose `RelayHints::build() -> PreparedRouter` (zero arguments, calling `PreparedRouter::new(|ctx| Self::new(ctx.events()))`, matching `docs/specs/routing.md` A12, A34, A39), retaining only `FavaEvents` with zero reference to `Fava` or `FavaRouting`.
- **FR-003**: For `RouteRequest::Read(read)`, collect valid `EventId`s from every filter's `ids`, `#e`, `#q`, and `#E` values; when non-empty, run one `events.query(&[FilterSnapshot::new().ids(ids)], None)` call and emit one `Destination { relay, filters: read.filters().to_vec(), covers: BTreeSet::new() }` per unique confirmed relay in `EventWithRelays::relays`.
- **FR-004**: For `RouteRequest::Publication(event)`, extract valid `RelayUrl` hints from index `2` of every `e` and `a` tag (and `E` and `A` tags when `event.kind == KIND_COMMENT`), extract valid `EventId`s from index `1` of every `e` tag (and `E` tags when `event.kind == KIND_COMMENT`), run one `events.query(&[FilterSnapshot::new().ids(ids)], None)` call when `ids` is non-empty, union confirmed `EventWithRelays::relays` with explicit tag hints, and emit one `Destination { relay, filters: Vec::new(), covers: BTreeSet::new() }` per unique relay.
- **FR-005**: Retain the open-time destination list in `HintsWork`, returning `RouterObservation { destinations, finished: true }` from `routes()` and `None` from `changes()`.
- **FR-006**: Make zero breaking or additive changes to `fava-routing`.
- **FR-007**: Provide an optional `uniffi` feature (`relayHints() -> Arc<PreparedRouter>`) matching the Swift projection pattern of `fava-router-app`, `fava-router-outbox`, and `fava-router-fallback`.
- **FR-008**: Wire `crates/routers/hints` into workspace `Cargo.toml`, `Cargo.lock`, and Bazel `BUILD.bazel`, and reconcile `docs/specs/routing.md` and `docs/specs/boundaries.md`.

### Key Entities

- **`RelayHints`** (`fava-router-hints`): `Clone` `Router` holding `events: FavaEvents`.
- **`HintsWork`** (`fava-router-hints`, private): `RouterWork` holding an immutable open-time `Vec<Destination>`.

## Success Criteria

- **SC-001**: `fava-router-hints` builds and passes all unit, integration, and rustdoc tests under both `tools/bazelw test //crates/routers/hints:...` and `cargo test -p fava-router-hints` with zero warnings.
- **SC-002**: Replies and NIP-22 comments route to both explicit `e`/`a`/`E`/`A` relay hints and confirmed cache provenance relays of their referenced parent events, while ignoring pending local `intended_relays` and never suppressing `fava-router-fallback`.
- **SC-003**: Reads on `ids`, `#e`, `#q`, and `#E` route to confirmed cache provenance relays, return empty destinations with `finished: true` on cache miss, preserve open-time snapshot behavior across later arrivals, and retrieve superseded replaceable IDs accurately.
- **SC-004**: `fava-router-hints` holds zero references to `Fava` or `FavaRouting` (zero cycle), makes zero changes to `fava-routing`, and `tools/bazelw build //...` passes cleanly.
- **SC-005**: `docs/specs/routing.md` (A12, A32, A34, A39, Design table) and `docs/specs/boundaries.md` (Owner Map) accurately reflect `crates/routers/hints` and `RelayHints::build()`.
