# Feature Specification: `fava-routing`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-routing`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-routing` is the shared routing orchestration engine that turns an app's ordered list of routers into one retained, grow-only set of relay destinations per read or publication.

- **Owns**:
  - Ordered router pipeline orchestration (`FavaRouting`, `Routers`, `Router`, `RouterWork`, `RouteRequest`, `Destination`, `RouterObservation`) applying the exact same orchestration rules to reads and publications.
  - Passing each request (`RouteRequest::Read`, `RouteRequest::Publication`) untouched to every installed router in app-defined order, and handing each router the destinations (`relay`, `filters`, `covers`) selected by earlier routers in the same pass.
  - Immediate first-pass evaluation plus incremental, additive, grow-only accumulation of destinations and per-relay filters (`Route`, `RouteState`, `SelectedDestination`, `RouteRevision`) as routers report live changes (`RouterWork::changes()` -> `Route::live()`), without waiting for every router to finish.
  - Combined discovery completion (`RouteState::finished()`) across all installed routers, and clean teardown of router work when the last retaining handle drops (`WeakRoute` does not retain).
  - Typed lookup of an installed router handle (`FavaRouting::router::<R>()`) so callers can configure shared-state routers at runtime without tracking separate handles.
  - Publication recipient extraction (`recipients(&Event)`) from event tags (with known gaps tracked in `specs/006-outbox-router-correctness`).
- **Does NOT own**:
  - Any Nostr protocol, event-kind, or relay-selection policy (no NIP-65 / kind `10002`, no indexers, no author-relay intersections, no per-author relay caps, no fallback role/branch, no NIP-19/NIP-10 hints, no app-relay defaults — those belong to `fava-router-outbox`, `fava-router-app`, `fava-router-fallback`, `fava-router-hints`, or app-defined routers).
  - Hardcoded router names, router IDs, or router-specific forks/branches.
  - Relay connections, REQ scheduling, publication sending, or scope selection (`on_relays` / `exclusive_relays` belong to `fava-scope`; execution belongs to `fava-subscriptions`, `fava-publications`, `fava-relay`, and `fava-relay-pools`).
  - Router-only query or cache APIs (routers use ordinary public `fava` / `EventStore` APIs directly).
  - Local/private relay address filtering (`localhost`, `127.0.0.1`, `192.168.*` route like any other relay URL).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-17 21:29–21:32 | `digdig` `6937/transcript^90`, `^92` (`1a41c8d1-2303-4932-9eb3-76e98c9f111d`) | `nmp` | Rejected invented routing categories (`Demand::outboxes`, `Demand::open`, `SourceAuthority::Public`, `AuthorOutboxes`). |
| 2026-08-18 19:02 | `digdig` `9060/transcript^80` (`7a5b9745-b2a1-4347-9890-ab3f9812f1c2`) | `nmp` | Routing concerns stay out of publishing (`author_route_needs` does not belong in publications). |
| 2026-08-23 19:07 | `digdig` `1665/transcript^293` (`01a02ff6-64ec-7b92-9e1d-d6188d6b440f`) | `fava-old` | Rejected special router-only query/observation vocabulary (`RouterQueries`, `RouterObservation` as a query wrapper). |
| 2026-09-03 20:47–21:31 | `digdig` `1153/transcript^208`, `^313`, `^616` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | Router list is open-ended (not exhaustive); routing results arrive in stages (immediate local picks first, slower discoveries later). |
| 2026-09-07 10:32 | `digdig` `1165/transcript^459` (`01a07702-4d7e-749b-8a2d-d4933d976e56`) | `fava-new` | A routed publication is not considered done until routers report a finished result. |
| 2026-09-09 20:00 | `digdig` `986/transcript^1151` (`01a084f9-a50f-7081-bf8f-e82609065468`) | `fava-new` | Later-discovered relays are added without removing earlier (e.g. fallback) relays; cleanup happens when the observed query is no longer needed. |
| 2026-09-10 09:20 | `digdig` `794/transcript^402` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Consumers (`fava-publications`, etc.) know nothing about router count, names, or whether fallback exists; they only receive routes. |
| 2026-09-10 09:40–10:31 | `digdig` `15/transcript^172`, `^219` (`13618b62-0315-46a3-8a57-7f49f568dedd`) | `fava-new` | No hardcoded router names, no `RouterId`, no legacy code, no special forks per router; runtime-only pick reason view hedged as optional "cherry-on-top". |
| 2026-09-10 10:18 | `digdig` `794/transcript^617` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | No difference between reads and writes; ordered router loop where each router synchronously reads what earlier routers picked and signals additions asynchronously; fallback is just the last router. |
| 2026-09-10 10:50–11:10 | `digdig` `1184/transcript^36`, `^66`, `^74` (`01a08ae6-9a2e-7672-bf25-4124eca0da8c`) | `fava-new` | Confirmed: fallback is not a special exception (just the last router); no engine-level read/write cap difference; routers receive filters and events untouched as-is. |
| 2026-09-10 11:26 | `digdig` `794/transcript^995` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Confirmed grow-only routes ("route only grows, yes, that's fine"); relay ranking deferred to the future. |
| 2026-09-10 12:11 | `digdig` `794/transcript^1431` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Rejected `people`; routing entries carry `covers` (a set of pubkeys, or empty when a relay covers no one specific yet must still be included). |
| 2026-09-24 08:05–08:17 | `digdig` `140/transcript^682` (`7ec41cf4-7041-455e-a0e3-c30728765bf5`) | `fava-new` | No individual-event routing exceptions; do not filter out `127.0.0.1` / local relays for now. |
| 2026-10-06 10:02 | `digdig` `5/transcript^2532`, `^2895` | `fava-new` | Incremental results must stream immediately without waiting for set completion for both reads and writes; authorized combining destinations and discovery completion in one `RouterObservation`. |
| 2026-11-03 09:38 | `digdig` `48994/transcript^1093`, `^1197` | `fava-new` | Callers should retrieve installed router handles directly (`router::<R>()`) rather than keeping separate references; approved implementation. |
| 2026-11-04 | `digdig` `50706/transcript^1467` | `fava-new` | Routers are constructed with their config and passed as a list at `Fava` construction (`Fava::new` calls `FavaRouting::install` once). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-routing/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Ordered router pipeline with `covers` handoff and additive merging (Priority: P1)

An application installs an ordered list of routers into `FavaRouting`. For both reads and publications, `FavaRouting` runs every router in order, passes each request untouched, hands each router the destinations (including `covers`) chosen by earlier routers in the same pass, merges picks additively per relay, and exposes only selected relays and filters to consumers with zero protocol, kind, or router-name knowledge.

**Why this priority**: Ordered composition with `covers` handoff and uniform read/publication orchestration is the entire purpose of `fava-routing` and lets `fava-router-app`, `fava-router-outbox`, `fava-router-fallback`, and custom routers compose without special cases.

**Independent Test**: Install ordered test routers (fixed-include, stateful/dynamic, and fallback-style cover-rest) on `FavaRouting`, open read and publication routes (including custom event kinds), and assert `earlier` handoff, `covers` semantics, per-relay filter merging, and `recipients()` extraction.

**Acceptance Scenarios** (`crates/fava-routing/tests/features/ordered_pipeline.feature`):

1. **Given** `FavaRouting` with an earlier router covering `alice` on `wss://alice.example` and a last router covering any uncovered read authors on `wss://fallback.example`, **When** a read route opens for authors `alice` and `bob`, **Then** the route selects `wss://alice.example` with the filter for `alice` and `wss://fallback.example` with the filter for `bob`. *(Maps to `FR-001`, `FR-002`)*
2. **Given** `FavaRouting` with an include router adding `wss://app.example` with empty `covers` followed by a last router covering uncovered authors on `wss://fallback.example`, **When** a read route opens for author `alice`, **Then** both `wss://app.example` (full filter) and `wss://fallback.example` (`alice`'s filter) are selected. *(Maps to `FR-002`)*
3. **Given** `FavaRouting` with two routers that both select `wss://shared.example` for different filters (`alice` and `bob`), **When** a read route opens for `alice` and `bob`, **Then** `wss://shared.example` appears once with both filters deduplicated. *(Maps to `FR-001`, `FR-004`)*
4. **Given** a publication event of kind `1` by `alice` tagging `bob`, `carol`, and an invalid `p` tag, and `FavaRouting` with an earlier router covering `alice` on `wss://author.example` and a last router covering uncovered author/recipients on `wss://fallback.example`, **When** a publication route opens for that event, **Then** `recipients()` returns `bob` and `carol`, both `wss://author.example` and `wss://fallback.example` are selected with empty read filters, and the routers receive the original event untouched. *(Maps to `FR-001`, `FR-002`, `FR-008`)*
5. **Given** `FavaRouting` with a router picking `wss://custom.example` for any request, **When** a publication route opens for an arbitrary custom event kind `12345`, **Then** `wss://custom.example` is selected identically with no kind-specific handling. *(Maps to `FR-001`)*

---

### User Story 2 - Immediate partial picks, live grow-only updates, and discovery completion (Priority: P1)

When a route opens, `FavaRouting` runs the first in-memory pass immediately so known destinations are usable right away while slower routers are still unfinished. As routers signal changes, `FavaRouting` reruns the ordered pass, grows the route's destination set without ever removing an already-selected relay, notifies live observers, and marks the route `finished` only once every installed router reports `finished: true`.

**Why this priority**: Non-blocking streaming routes that never drop an active relay mid-request and clearly report when discovery finishes are required by both `fava-subscriptions` and `fava-publications`.

**Independent Test**: Open routes with a fast router and a delayed/unfinished router, inspect the immediate snapshot before any async wake, push staged updates and completion through `changes()`, and verify grow-only accumulation, live wakeups, and `finished()` transitions.

**Acceptance Scenarios** (`crates/fava-routing/tests/features/live_updates_and_lifecycle.feature`):

1. **Given** `FavaRouting` with an immediate router picking `wss://app.example` (`finished: true`) and an async router starting unfinished with no relays, **When** a read route opens for `alice` and `bob`, **Then** the initial snapshot already contains `wss://app.example` while `finished` is `false`; **When** the async router adds `wss://alice.example` while remaining unfinished, **Then** `Route::live()` wakes with both `wss://app.example` and `wss://alice.example` and `finished` still `false`; **When** the async router adds `wss://bob.example` and reports `finished: true`, **Then** `Route::live()` wakes with all three relays and `finished` is `true`. *(Maps to `FR-003`, `FR-004`, `FR-005`)*
2. **Given** `FavaRouting` with an async router followed by a last router covering uncovered authors on `wss://fallback.example`, **When** a read route opens for `alice` and `bob` while the async router knows neither, **Then** `wss://fallback.example` is selected immediately; **When** the async router later covers `alice` on `wss://alice.example` and `bob` on `wss://bob.example` so the last router emits nothing, **Then** the route grows to keep `wss://fallback.example` alongside `wss://alice.example` and `wss://bob.example`. *(Maps to `FR-002`, `FR-004`)*
3. **Given** `FavaRouting` with an async router starting unfinished with no relays, **When** a read route opens and the router later reports `finished: true` still with no relays, **Then** `Route::live()` wakes, revision advances, destinations remain empty, and `finished` is `true`. *(Maps to `FR-005`)*
4. **Given** `FavaRouting` installed with an empty router list, **When** a read route opens, **Then** `finished` is `true` immediately and destinations are empty. *(Maps to `FR-005`)*

---

### User Story 3 - Retained route teardown and typed router handle lookup (Priority: P2)

Holding a `Route` (or its `Live<RouteState>`) keeps its router work alive; dropping the last retaining handle tears down only that route's work while leaving other active routes untouched, and `WeakRoute` does not keep a route alive. Separately, callers can retrieve a shared clone of an installed router by type via `FavaRouting::router::<R>()` to mutate it at runtime.

**Why this priority**: Clean per-route drop teardown prevents leaked router subscriptions/tasks when queries change or close, and `FavaRouting::router::<R>()` removes app boilerplate for runtime router configuration.

**Independent Test**: Open two routes against a drop-counting router, verify drop counts across `Route`, `Live`, and `WeakRoute` lifetimes; install typed shared-state routers and verify `router::<R>()` returns the first matching instance (driving live updates on an open route) and `None` when absent.

**Acceptance Scenarios** (`crates/fava-routing/tests/features/live_updates_and_lifecycle.feature`):

1. **Given** `FavaRouting` with a router that tracks open work handles, **When** two routes are opened and route 1 yields a `WeakRoute` and a `Live` view, **Then** dropping route 1 while its `Live` view is still held drops 0 works; dropping the `Live` view drops route 1's work (1 dropped, `WeakRoute::upgrade()` is `None`) while route 2 stays alive; dropping route 2 drops route 2's work (2 dropped). *(Maps to `FR-006`)*
2. **Given** `FavaRouting` installed with two instances of a stateful router type and one instance of a second router type, **When** `FavaRouting::router` looks up the stateful type, **Then** it returns a shared handle to the first installed instance whose live updates reach open routes, while looking up an uninstalled router type returns `None`. *(Maps to `FR-007`, `FR-003`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Ordered router pipeline with uniform read/publication rules and untouched requests)**: `FavaRouting` MUST run the app's ordered `Routers` list in order for both reads (`RouteRequest::read`) and publications (`RouteRequest::publication`), passing each request untouched and applying identical orchestration rules with no engine-level relay cap, kind/protocol logic, hardcoded router names, or router-specific forks.
  - Verbatim quotes:
    > "ok, that's obviously wrong and bad -- there should be no difference AT ALL there.
    > what if, routers have a sync method and an async method, like the router code does:
    > Fava::Builder.routers([ router1, router2, router3, router4 ])
    > let allRoutes = []; for router in routers; do let routes = router.get_routes(allRoutes); allRoutes << routes; done"
    *(2026-09-10 10:18 UTC, `digdig` `794/transcript^617`, `docs/specs/routing.md` L443–449)*
    > "note: there's a \"for reads the engine takes at most ...\" -- no difference between read/write -- both need to exercise the same router-specific criteria on what routes are returned."
    *(2026-09-10 11:01 UTC, `digdig` `1184/transcript^66`, `docs/specs/routing.md` L477)*
    > "routers should receive, as-is, whatever they need to route, the filter as is, the event as is, etc, etc."
    *(2026-09-10 11:10 UTC, `digdig` `1184/transcript^74`, `docs/specs/routing.md` L502)*
    > "* router names shouldn't be hardcoded anywhere
    > * no special forks should exist based on which router is active/inactive or providing results"
    *(2026-09-10 10:31 UTC, `digdig` `15/transcript^219`, `docs/specs/routing.md` L462–463)*
    > "to be clear, publications doesn't name ANY router, it just says that it needs routes for the event, it doesn't know, but there could be 3 or 5 or 1 routers sending it results. publications knows NOTHING about whether there is 1 router or 5, whther there are fallbacks or not. it's completely irrelevant to it."
    *(2026-09-10 09:20 UTC, `digdig` `794/transcript^402`, `docs/specs/routing.md` L421)*

- **FR-002 (Coverage handoff via `covers`, with fallback as an ordinary last router)**: Each `Destination` MUST carry a `covers` set of pubkeys (possibly empty) passed to later routers in the same pass via `earlier`. A destination with empty `covers` MUST still be included in the route without blocking later routers from covering uncovered pubkeys, and fallback MUST be treated as an ordinary router placed last rather than an engine special case.
  - Verbatim quotes:
    > "fallback wouldn't be a special case, it would just be the last router in the array."
    *(2026-09-10 10:18 UTC, `digdig` `794/transcript^617`, `docs/specs/routing.md` L451)*
    > "add as a note: \"Fallback\" is not a special exception; it's just he last router."
    *(2026-09-10 10:50 UTC, `digdig` `1184/transcript^36`, `docs/specs/routing.md` L473)*
    > "1. `people` is retarded. this are not poeple, these are pubkeys, you fucking moron. routing entries could have like a \"covers\" that can be set to a bunch of pubkeys or to empty (which means it doesn't cover anyone specific), for example app relay routers could say \"this query you asked for, this relay x doesnt cover anyone specific but its to be included anyway\"."
    *(2026-09-10 12:11 UTC, `digdig` `794/transcript^1431`, `docs/specs/routing.md` L560)*

- **FR-003 (Immediate first pass and incremental live streaming without waiting for completion)**: Opening a route MUST run the first synchronous in-memory pass immediately so known destinations are usable at once; when any router's `changes()` signals, `FavaRouting` MUST rerun the ordered pass and notify `Route::live()` observers as new destinations arrive without waiting for all routers to complete.
  - Verbatim quotes:
    > "not sure if it's captured, but routing results can come at different stages ... all this happens basically immediately since its all reading from local sources ... when the indexer relay becomes reachavble later ... the event is published to the new known relay."
    *(2026-09-03 21:31 UTC, `digdig` `1153/transcript^616`, `docs/specs/routing.md` L293–303)*
    > "routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion -- both for read/writes ... Just because receiving the 10002 of bob is slow doesn't mean we need to hold up the publishing to my write relays or the selected alice's read relays"
    *(2026-10-06 10:02 UTC, `digdig` `5/transcript^2532`, `docs/specs/routing.md` L673–677)*

- **FR-004 (Additive accumulation — routes only grow)**: Across routers in a pass and across later live passes, `FavaRouting` MUST merge picks additively per relay (deduplicating filters per relay) and MUST NOT remove an already-selected relay or filter while the route is held, even if a router stops returning it on a later pass.
  - Verbatim quotes:
    > "also, if a fallback relay is used because the outbox router replies with EOSE and we dont have a 10002 for an author, and we REQ from the fallback, and later on the author DOES publish a 10002 and we receive it because the outbox's router 10002 was still subscribed, we DO NOT need to close the fallback relay's REQ, we just open a new REQ for the relay we want, but no need to remove the one from the fallback relay; once the observed query is no longer needed it just gets cleaned as normal."
    *(2026-09-09 20:00 UTC, `digdig` `986/transcript^1151`, `docs/specs/routing.md` L384)*
    > "route only grows, yes, that's fine."
    *(2026-09-10 11:26 UTC, `digdig` `794/transcript^995`, `docs/specs/routing.md` L516)*

- **FR-005 (Combined discovery completion across all routers)**: Each router MUST report destinations and discovery completion together in `RouterObservation`, and `RouteState::finished()` MUST be `true` only once routers are installed and every installed router reports `finished: true` (an installed empty router list finishes immediately). A change in `finished` MUST publish a new `RouteRevision` and notify observers even if no new destination was added.
  - Verbatim quotes:
    > "2. yes, we don't say \"its done publishing\" until we have a finished result from the routers, for example, in the case of outbox router it would be once we have an EOSE for the 10002 of the people we wanted to deliver to"
    *(2026-09-07 10:32 UTC, `digdig` `1165/transcript^459`, `docs/specs/routing.md` L357)*
    > "do it"
    *(2026-10-06, `digdig` `5/transcript^2895`, authorizing single-observation destinations + completion, `docs/specs/routing.md` L684)*

- **FR-006 (Retained route lifecycle and drop teardown)**: Retaining a `Route` (or a `Live<RouteState>` obtained from it) MUST keep that route's `RouterWork` instances and wake tasks alive; dropping the last retaining handle MUST drop only that route's `RouterWork` and abort its wake tasks without affecting other routes, while `WeakRoute` MUST NOT retain the route.
  - Verbatim quotes:
    > "once the observed query is no longer needed it just gets cleaned as normal."
    *(2026-09-09 20:00 UTC, `digdig` `986/transcript^1151`, `docs/specs/routing.md` L384)*

- **FR-007 (Typed lookup of installed router handles)**: `FavaRouting::router::<R>()` MUST return `Some(R)` cloned from the first installed router of type `R` in routing order so callers can access shared-state routers at runtime without storing their own handles, and `None` when no router of type `R` is installed (including before installation).
  - Verbatim quotes:
    > "but then the app needs to keep track of the app relays router? can't fava just give it the handle in some way?"
    *(2026-11-03 09:38 UTC, `digdig` `48994/transcript^1093`, `docs/specs/routing.md` L733–734)*
    > "/goal looks good -- implement, document, update readme(s) accordingly"
    *(2026-11-03, `digdig` `48994/transcript^1197`, `docs/specs/routing.md` L737–738)*

- **FR-008 (Publication recipient extraction from `p` tags)**: `fava_routing::recipients(&Event)` MUST extract valid hex pubkeys from lowercase `p` tags for publication routing while deduplicating repeats and ignoring malformed or incomplete `p` tags. *(See [Flagged Gaps](#flagged-gaps-tracked-outside-current-bdd) for kind-3 / `10000..=19999` / `>10` `p`-tag storm guards and NIP-22 uppercase `"P"` support planned in `specs/006-outbox-router-correctness`.)*
  - Verbatim quotes:
    > "for example I might publish an event p-tagging 3 pubkeys"
    *(2026-09-03 21:31 UTC, `digdig` `1153/transcript^616`, `docs/specs/routing.md` L295)*
    > "for example, if I publish an event p-tagging alice and bob it would need to be published to a subset of my write relays and alice and bob's read relays"
    *(2026-10-06 10:02 UTC, `digdig` `5/transcript^2532`, `docs/specs/routing.md` L675)*

### Key Entities

- **`FavaRouting`**: Shared routing engine (`Clone`) holding the once-installed ordered `Routers` list and weak references to open routes.
- **`Routers`**: Ordered list of installed routers (`Routers::new().with(router)`), each retained both as `Arc<dyn Router>` and `Arc<dyn Any + Send + Sync>` for typed lookup.
- **`Router` / `RouterWork`**: The two-trait plugin contract. `Router::open(&RouteRequest)` starts request work; `RouterWork::routes(earlier)` returns `RouterObservation { destinations, finished }` synchronously from memory; `RouterWork::changes()` optionally returns a `fava_live::Changes` wake signal.
- **`RouteRequest`**: Immutable request passed untouched to every router: `RouteRequest::Read(ReadRouteRequest)` (filters) or `RouteRequest::Publication(Arc<Event>)` (retained event snapshot).
- **`Destination` / `SelectedDestination`**: Router-internal pick `{ relay, filters, covers }` vs consumer-visible `{ relay, filters }` (hiding `covers`, router identity, and order).
- **`Route` / `WeakRoute` / `RouteState` / `RouteRevision`**: Retained route handle (`snapshot()`, `live()`, `downgrade()`), non-retaining reference (`upgrade()`), and consumer-visible state `{ revision, destinations, finished }`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-routing` or encoded in its BDD suite:

- **Built-in protocol/router logic inside `fava-routing`** (NIP-65 / kind `10002`, indexers, author-relay intersection math, relay caps, fallback branches, NIP-19/NIP-10 hints, app-relay defaults): Belong in `fava-router-outbox`, `fava-router-app`, `fava-router-fallback`, `fava-router-hints`, or custom app routers (`794/transcript^402`, `^617`; `1184/transcript^36`, `^66`; `15/transcript^219`).
- **Hardcoded router names, `DestinationReason` enum, `RouterId`, or legacy reason decoders**: Rejected 2026-09-10 (`15/transcript^172`, `^219`).
- **Invented routing categories** (`Demand::outboxes`, `Demand::open`, `SourceAuthority::Public`, `AuthorOutboxes`) and separate read/write routing engines: Rejected 2026-08-17 (`6937/transcript^90`, `^92`) and 2026-09-10 (`794/transcript^617`, `1184/transcript^66`).
- **Router-only query or lookup traits** (`RouterQueries`, `Lookups`, `Router::attach`): Rejected 2026-08-23 (`1665/transcript^293`) and 2026-09-10 (`1184/transcript^95`, `^128`, `794/transcript^1221`). Routers use ordinary public `fava` APIs.
- **Explicit/exclusive relay selection** (`on_relays`, `exclusive_relays`, `sources.routing`): Owned by `fava-scope`, `fava-subscriptions`, and `fava-publications`, not `fava-routing`.
- **Filtering local/private relay addresses (`127.0.0.1`, `localhost`, `192.168.*`)**: Explicitly deferred 2026-09-24 (`docs/specs/routing.md` L642, A25).
- **Relay ranking/scoring by connection or health**: Deferred to future router-side logic (`794/transcript^995`, `docs/specs/routing.md` A24).
- **Swapping out unreachable relays / shrinking an open route**: Whiteboarding idea from 2026-08-15 superseded by grow-only routes on 2026-09-09 and 2026-09-10 (`986/transcript^1151`, `794/transcript^995`).
- **`EventReference` / `nevent` carrier on `RouteRequest::Read`**: Removed 2026-10-26 (`docs/specs/routing.md` A6).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-routing/src/lib.rs` and are covered by unit tests (`crates/fava-routing/src/tests.rs`), **not** by BDD, because they are internal implementation or agent-chosen details rather than user-specified requirements:

1. **Pre-install route queueing (`docs/specs/routing.md` A3)**:
   - *Current code*: Routes opened before `FavaRouting::install` start empty with `finished == false` and are started when `install` runs.
   - *Provenance*: Agent design to support routers that open subscriptions during `Fava::new` construction (`docs/specs/routing.md` A3, explained to Pablo in `50706/transcript^1396` on 2026-11-04).
2. **Panic on installing routers twice (`docs/specs/routing.md` A2)**:
   - *Current code*: Calling `FavaRouting::install` a second time panics outside the owner lock with `"routers installed twice"`.
   - *Provenance*: Agent misuse guard; apps never call `FavaRouting::install` directly (`Fava::new` calls it once).
3. **Deterministic ordering of `RouteState::destinations()` by relay URL**:
   - *Current code*: `selected` is a `BTreeMap<RelayUrl, BTreeSet<FilterSnapshot>>`, so `destinations()` is sorted by `RelayUrl` and each relay's `filters()` is sorted in `FilterSnapshot` order.
   - *Provenance*: Agent data-structure choice (`docs/specs/routing.md` A7).
4. **Non-monotonic `finished()` regression**:
   - *Current code*: While `destinations` only grow, `finished` is recomputed on every pass, so it can transition from `true` back to `false` if a router's completeness regresses (for example after an LRU eviction in `fava-router-outbox`).
   - *Provenance*: Agent design (`crates/fava-routing/README.md` L231–235).
5. **Epoch-based stale pass discarding and lock-free notification reentry**:
   - *Current code*: Router calls run outside `RouteTransition` locks; passes overtaken by a newer `refresh_epoch` are discarded, and `set_notify_later` fires wakers outside the mutex so reentrant `snapshot()` reads do not deadlock.
   - *Provenance*: Agent concurrency mechanics (`crates/fava-routing/src/lib.rs` L323–384).

---

## Flagged Gaps *(Tracked Outside Current BDD)*

These gaps are verified against the current code and specs and are **not** asserted as passing in the current BDD suite:

1. **`recipients(&Event)` list & high-fan-out `p`-tag storms (`specs/006-outbox-router-correctness` `FR-003`)**:
   - *Current code* (`crates/fava-routing/src/lib.rs` L63–75): `recipients(&Event)` returns every valid lowercase `p` tag regardless of event kind or tag count.
   - *Impact*: Publishing a `kind:3` contact list, a `kind:10000..=19999` replaceable list, or an event with `> 10` distinct `p`-tagged pubkeys fans out to hundreds of recipient lookups in `fava-router-outbox` and triggers `fava-router-fallback` for every uncovered `p` tag.
   - *Planned fix*: `specs/006-outbox-router-correctness` `FR-003` specifies returning an empty `BTreeSet<PublicKey>` for `kind:3`, `kind:10000..=19999`, and events carrying `> 10` distinct valid recipient pubkeys.
2. **`recipients(&Event)` misses NIP-22 uppercase `"P"` root author (`specs/006-outbox-router-correctness` `FR-004`)**:
   - *Current code* (`crates/fava-routing/src/lib.rs` L69): Only matches `name == "p"` (explicitly ignoring `"P"` in `src/tests.rs` L300).
   - *Impact*: Nested NIP-22 comments (`kind:1111`, `KIND_COMMENT`) put the root author in uppercase `"P"`, so the root author's inbox relays are missed on publish.
   - *Planned fix*: `specs/006-outbox-router-correctness` `FR-004` specifies including valid hex pubkeys from uppercase `"P"` when and only when `event.kind == KIND_COMMENT` (`1111`), while continuing to ignore `"P"` for all other kinds.
3. **Runtime-only pick-reason inspection (`docs/specs/routing.md` A10, "Requested, not met by master")**:
   - *Provenance*: Hedged on 2026-09-10 10:31 UTC (`15/transcript^219`: *"ideally we would be able to have a very /simplify way of building in a way that allows us to see 'this query had this part of its filter executed in this relay because router X said the following' ... this stuff is very cherry-on-top and shouldn't add much complexity or code at all"*). Not built in `master`.
4. **Route preview (`docs/specs/routing.md` A23)**:
   - *Provenance*: Floated 2026-07-28 in NMP for a NIP-17 DM crate ("what will this compute to"). Not built in `master`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-008`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-routing/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, unit-test concurrency details, or out-of-crate router/protocol responsibilities.
- **SC-003**: `fava-routing` retains zero dependencies on any router crate (`fava-router-*`), `fava`, `fava-subscriptions`, or `fava-publications`, and contains zero hardcoded router names or protocol/kind logic.
- **SC-004**: `cargo test -p fava-routing --test bdd`, `rustfmt --edition 2024 --check crates/fava-routing/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-routing --test bdd -- -D warnings` pass cleanly, and `crates/fava-routing/BUILD.bazel` declares the matching `rust_test(name = "bdd", ...)` target.
