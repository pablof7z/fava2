# Feature Specification: `fava-router-fallback`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-router-fallback`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/specs/routing.md` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-router-fallback` provides `FallbackRouter`, an ordinary `fava_routing::Router` listed last in `FavaBuilder::routers` so that reads and publications left uncovered by earlier routers (such as `fava-router-outbox` or `fava-router-hints`) still reach configured fallback relays.

- **Owns**:
  - Last-router fallback selection for reads and publications based purely on the destinations emitted by earlier routers in the same pass (`earlier: &[Destination]`) and its own relay set.
  - Subtracting pubkeys already covered by earlier destinations' `covers` (authors on reads; author and `p`-tagged recipients on publications), leaving earlier empty-`covers` destinations (such as `fava-router-app`) from suppressing fallback.
  - Covering authorless read filters when no earlier destination already carries that exact filter.
  - Runtime relay management (`relays() -> Live<BTreeSet<RelayUrl>>`, `add`, `remove`, `set`) over shared `Clone` handles retrieved through `Fava::router::<FallbackRouter>()`, waking open routes on additions through `RouterWork::changes()`.
- **Does NOT own**:
  - Special fallback role, completion barrier, or engine routing loop (`fava-routing` owns ordered pass execution, grow-only route accumulation, `RouteState::finished()`, and `fava_routing::recipients`).
  - Kind `10002` discovery, indexer queries, LRU caching, or relay selection intersections (`fava-router-outbox`).
  - Always-included app relays (`fava-router-app`) or event/tag relay hints (`fava-router-hints`).
  - Connection management, REQ lifecycle, or explicit/exclusive scope bypass (`fava-scope`, `fava-subscriptions`, `fava-publications`, `fava-relay`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-09-03 20:57 | `digdig` `1153/transcript^313` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | The initial three-router list (`outbox`, `hints`, `app`) was illustrative, not exhaustive; fallback remains a valid optional router. |
| 2026-09-09 19:37 | `digdig` `986/transcript^983` (`01a084f9-a50f-7081-bf8f-e82609065468`) | `fava-new` | Described partial routing where `alice` has a kind `10002` and `bob` does not after indexer EOSE; floated hooking fallback after other routers run (special slot shapes superseded 2026-09-10). |
| 2026-09-09 20:00 | `digdig` `986/transcript^1151` (`01a084f9-a50f-7081-bf8f-e82609065468`) | `fava-new` | When a fallback relay is used for an uncovered author and a kind `10002` arrives later, do NOT close the fallback relay's REQ; open the new relay's REQ alongside it until the subscription ends. |
| 2026-09-10 10:18 | `digdig` `794/transcript^617` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | **Supersedes 2026-09-09 special fallback-slot ideas**: ordered synchronous router passes receiving earlier routes; fallback is not a special case, just the last router in the array; no read/write engine split. |
| 2026-09-10 10:50 | `digdig` `1184/transcript^36` (`01a08ae6-9a2e-7672-bf25-4124eca0da8c`) | `fava-new` | Reaffirmed: `"Fallback" is not a special exception; it's just he last router.` |
| 2026-09-10 11:26 | `digdig` `794/transcript^995` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Confirmed grow-only routes: `"route only grows, yes, that's fine."` |
| 2026-09-10 12:11 | `digdig` `794/transcript^1431` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Rejected `people` naming in favor of `covers` pubkeys (or empty when a router like `fava-router-app` covers no one specific yet is included anyway). |
| 2026-10-28 09:01–09:19 | `digdig` `48790/transcript^473`, `^537` | `fava-new` | Requested runtime relay configuration on indexer and fallback routers starting empty and adding relays via `.add(<relay>)`. |
| 2026-11-03 09:36–11:08 | `digdig` `48994/transcript^1061`, `^1197`, `^1219`, `^1260`, `^1272`, `^1283`, `^1410`, `^1429`, `^1444` | `fava-new` | Approved uniform runtime `relays()`, `add`, `remove`, `set` (replace) and `Fava::router::<R>()` across all routers; moved crate to `crates/routers/fallback`, renamed type to `FallbackRouter`, imported directly from `fava-router-fallback` (option `b`). |
| 2026-11-04 16:14 | `digdig` `50706/transcript^1467` | `fava-new` | Requested building routers with `::build(...)` and passing them as one list into `Fava` construction (`FallbackRouter::build` returns `PreparedRouter`). |
| 2026-12-02 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava`, "Builder consistency") | `fava-new` | `FallbackRouter::build(relays)` takes initial relays in Rust, matching `AppRouter::build(relays)` and UniFFI `fallbackRouter(relays:)`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors grounded in Pablo's verified requirements and `fava-router-fallback`'s currently built contract are encoded in the executable BDD suite (`crates/routers/fallback/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Cover uncovered read authors and uncarried authorless filters as the last router (Priority: P1)

An app installs `FallbackRouter::build(relays)` last in `FavaBuilder::routers`. When a read filter names `authors`, `FallbackRouter` routes only the authors not already covered by earlier destinations' `covers` (ignoring empty-`covers` destinations such as `AppRouter`), stays silent when all authors are covered, and routes authorless filters only when no earlier destination already carries that exact filter.

**Why this priority**: Falling back cleanly for uncovered read authors and unrouted filters without special engine code is the primary purpose of `fava-router-fallback`.

**Independent Test**: Install an earlier router and `FallbackRouter::build(relays)` via `Fava::builder`, retrieve the live handle with `fava.router::<FallbackRouter>()`, and open routed reads covering partial authors, fully covered authors, empty-`covers` earlier destinations, and authorless filters.

**Acceptance Scenarios** (`crates/routers/fallback/tests/features/read_fallback.feature`):

1. **Given** `Fava` with an earlier router covering `alice` on `"wss://alice.example"` for kind `1` and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed read opens for kind `1` by `alice, bob`, **Then** `"wss://alice.example"` receives kind `1` for `alice` and `"wss://fallback.example"` receives kind `1` narrowed to `bob`. *(Maps to `FR-001`, `FR-002`)*
2. **Given** `Fava` with an earlier router covering both `alice` and `bob` for kind `1` and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed read opens for kind `1` by `alice, bob`, **Then** `"wss://fallback.example"` is not selected. *(Maps to `FR-002`)*
3. **Given** `Fava` with an earlier router emitting `"wss://app.example"` with empty `covers` for kind `1` by `alice, bob` plus `"wss://alice.example"` covering `alice`, and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed read opens for kind `1` by `alice, bob`, **Then** `"wss://app.example"` receives kind `1` for `alice, bob` and `"wss://fallback.example"` receives kind `1` narrowed to `bob`. *(Maps to `FR-002`)*
4. **Given** `Fava` with an earlier router and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed read opens for authorless kind `1` with no earlier destination carrying it, **Then** `"wss://fallback.example"` receives authorless kind `1`; **When** the earlier router then carries authorless kind `1` on `"wss://app.example"` and a second read opens, **Then** `"wss://fallback.example"` is not selected and `"wss://app.example"` receives authorless kind `1`. *(Maps to `FR-003`)*
5. **Given** an open read for kind `1` by `alice, bob` where `"wss://fallback.example"` was opened for uncovered `bob`, **When** the earlier router later discovers coverage for `bob` on `"wss://bob.example"`, **Then** the open route adds `"wss://bob.example"` for `bob` while keeping `"wss://fallback.example"`, and a newly opened read for `alice, bob` does not select `"wss://fallback.example"`. *(Maps to `FR-005`)*

---

### User Story 2 - Cover uncovered publication authors and recipients without closing opened fallback destinations (Priority: P1)

When an app routes a publication, `FallbackRouter` emits its relays whenever the event's author or any `p`-tagged recipient is absent from earlier destinations' `covers` (regardless of empty-`covers` earlier destinations), stays silent once all of them are covered, and never causes an already-opened fallback destination to be dropped when late relay-list coverage arrives.

**Why this priority**: Publications follow the exact same last-router coverage model as reads (no engine read/write split).

**Independent Test**: Open routed publications with partial recipient/author coverage, full coverage, empty-`covers` earlier destinations, and late coverage arrival on an open publication route.

**Acceptance Scenarios** (`crates/routers/fallback/tests/features/publication_fallback.feature`):

1. **Given** `Fava` with an earlier router covering only `bob` on `"wss://bob.example"` and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed publication opens for a kind `1` event by `alice` tagging `bob`, **Then** the open route selects `"wss://bob.example"` and `"wss://fallback.example"`. *(Maps to `FR-004`)*
2. **Given** `Fava` with an earlier router covering both `alice` and `bob` on `"wss://known.example"` and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed publication opens for a kind `1` event by `alice` tagging `bob`, **Then** `"wss://fallback.example"` is not selected and the open route selects `"wss://known.example"`. *(Maps to `FR-004`)*
3. **Given** `Fava` with an earlier router emitting `"wss://app.example"` with empty `covers` and `FallbackRouter` installed last with `"wss://fallback.example"`, **When** a routed publication opens for a kind `1` event by `alice` tagging `bob`, **Then** the open route selects `"wss://app.example"` and `"wss://fallback.example"`. *(Maps to `FR-004`)*
4. **Given** an open publication route for a kind `1` event by `alice` tagging `bob` where `"wss://fallback.example"` was opened for uncovered `alice`, **When** the earlier router later discovers publication coverage for `alice` on `"wss://alice.example"`, **Then** the open route selects `"wss://alice.example"`, `"wss://bob.example"`, and `"wss://fallback.example"`, while a newly opened publication for that event selects only `"wss://alice.example"` and `"wss://bob.example"`. *(Maps to `FR-005`)*

---

### User Story 3 - Configure fallback relays at runtime via `add`, `remove`, `set`, and live `relays()` (Priority: P1)

An app constructs `Fava` with `FallbackRouter::build([])` (or initial relays), retrieves the shared live handle via `fava.router::<FallbackRouter>()`, inspects its relays through `relays()`, and updates them at runtime with `add`, `remove`, and `set`. Additions wake open routes; removals and replaced-away relays leave already-open routes growing and apply to routes opened later.

**Why this priority**: Runtime relay configuration was explicitly requested for the REPL and apps so routers can be installed empty at startup and reconfigured live without rebuilding `Fava`.

**Independent Test**: Install `FallbackRouter::build([])` into `Fava::builder`, read `relays()`, open routes before and after `add`, `remove`, and `set`, and verify both live `relays()` state and open-vs-later route behavior.

**Acceptance Scenarios** (`crates/routers/fallback/tests/features/runtime_relays.feature`):

1. **Given** `Fava` with `FallbackRouter::build([])` installed, **Then** `relays()` starts empty; **When** a routed read opens for kind `1` by `alice`, **Then** the route has no destinations; **When** `"wss://late.example"` is added to the fallback router, **Then** `relays()` contains `"wss://late.example"` and the open route gains `"wss://late.example"` with kind `1` for `alice`. *(Maps to `FR-001`, `FR-006`)*
2. **Given** `Fava` with `FallbackRouter` relays set to `"wss://a.example, wss://b.example"`, **When** a routed read opens for kind `1` by `alice`, `"wss://a.example"` is removed, and a second read opens for kind `1` by `alice`, **Then** `relays()` contains only `"wss://b.example"`, the first open route still keeps `"wss://a.example"`, and the second route selects only `"wss://b.example"`. *(Maps to `FR-006`)*
3. **Given** `Fava` with `FallbackRouter` having `"wss://a.example"`, **When** a routed read opens for kind `1` by `alice`, the fallback router relays are replaced with `"wss://b.example"` via `set`, and a second read opens for kind `1` by `alice`, **Then** `relays()` contains only `"wss://b.example"`, the first open route gains `"wss://b.example"` while keeping `"wss://a.example"`, and the second route selects only `"wss://b.example"`. *(Maps to `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Ordinary last router in `FavaBuilder::routers`, no special engine role)**: `FallbackRouter` MUST implement `fava_routing::Router` as an ordinary router listed last in `FavaBuilder::routers` via `FallbackRouter::build(relays) -> PreparedRouter`, retrievable through `Fava::router::<FallbackRouter>()`, without special fallback branches or hardcoded router names in `fava-routing`.
  - Verbatim quotes:
    > "my list of router list was not exhaustive; it was just an example"
    *(2026-09-03 20:57 UTC, `digdig` `1153/transcript^313`, `docs/specs/routing.md` L287)*
    > "Fava::Builder.routers([ router1, router2, router3, router4 ])
    > let allRoutes = []; for router in routers; do let routes = router.get_routes(allRoutes); allRoutes << routes; done
    > fallback wouldn't be a special case, it would just be the last router in the array."
    *(2026-09-10 10:18 UTC, `digdig` `794/transcript^617`, `docs/specs/routing.md` L447–451)*
    > "add as a note: \"Fallback\" is not a special exception; it's just he last router."
    *(2026-09-10 10:50 UTC, `digdig` `1184/transcript^36`, `docs/specs/routing.md` L473)*
    > "I wish the crates would be on crates/routers/{app,outbox,fallback} tbh"
    *(2026-11-03 10:01 UTC, `digdig` `48994/transcript^1283`, `docs/specs/routing.md` L746)*

- **FR-002 (Read coverage for uncovered authors using `covers`)**: For a read filter naming `authors`, `FallbackRouter` MUST emit its relays only for authors absent from earlier destinations' `covers`, narrowing `authors` to the uncovered pubkeys (when `limit` is absent) and setting `covers` to those uncovered pubkeys; earlier destinations with empty `covers` (such as `fava-router-app`) MUST NOT suppress fallback for uncovered authors.
  - Verbatim quotes:
    > "1. `people` is retarded. this are not poeple, these are pubkeys, you fucking moron. routing entries could have like a \"covers\" that can be set to a bunch of pubkeys or to empty (which means it doesn't cover anyone specific), for example app relay routers could say \"this query you asked for, this relay x doesnt cover anyone specific but its to be included anyway\"."
    *(2026-09-10 12:11 UTC, `digdig` `794/transcript^1431`, `docs/specs/routing.md` L560)*

- **FR-003 (Authorless read filter fallback when uncarried)**: For a read filter with no `authors`, `FallbackRouter` MUST emit that filter unchanged on its relays with empty `covers` only when no earlier destination already carries that exact filter.
  - Provenance: Follows from `FR-001` (last router taking what earlier routers leave unrouted) and `docs/specs/routing.md` A18. *(See Flagged Gap 2 below regarding `#p`-only authorless filters in Plan `006`.)*

- **FR-004 (Publication coverage for uncovered author and recipients)**: For a publication, `FallbackRouter` MUST apply the same coverage rule as reads — emitting its relays (with empty filters and `covers` set to the uncovered pubkeys) whenever the event's author or any pubkey returned by `fava_routing::recipients(event)` is absent from earlier destinations' `covers`, and staying silent when all are covered.
  - Verbatim quotes:
    > "ok, that's obviously wrong and bad -- there should be no difference AT ALL there."
    *(2026-09-10 10:18 UTC, `digdig` `794/transcript^617`, `docs/specs/routing.md` L443)*
    > "note: there's a \"for reads the engine takes at most ...\" -- no difference between read/write -- both need to exercise the same router-specific criteria on what routes are returned."
    *(2026-09-10 11:01 UTC, `digdig` `1184/transcript`, `docs/specs/routing.md` L477)*

- **FR-005 (Never closes an already-opened fallback REQ/destination when late coverage arrives)**: When an earlier router gains coverage for a pubkey in a later pass (such as a late kind `10002` arriving after fallback was already opened), `FallbackRouter` stops emitting that newly covered pubkey on the new pass, while the open route keeps the already-opened fallback destination alongside the newly added relay until the route is dropped.
  - Verbatim quotes:
    > "also, if a fallback relay is used because the outbox router replies with EOSE and we dont have a 10002 for an author, and we REQ from the fallback, and later on the author DOES publish a 10002 and we receive it because the outbox's router 10002 was still subscribed, we DO NOT need to close the fallback relay's REQ, we just open a new REQ for the relay we want, but no need to remove the one from the fallback relay; once the observed query is no longer needed it just gets cleaned as normal."
    *(2026-09-09 20:00 UTC, `digdig` `986/transcript^1151`, `docs/specs/routing.md` L384)*
    > "route only grows, yes, that's fine."
    *(2026-09-10 11:26 UTC, `digdig` `794/transcript^995`, `docs/specs/routing.md` L516)*

- **FR-006 (Runtime relay configuration via `relays()`, `add`, `remove`, `set`)**: `FallbackRouter` MUST accept initial relays in `FallbackRouter::build(relays)` (`[]` starting empty), share one live relay set across clones (including the handle returned by `Fava::router::<FallbackRouter>()`), expose `relays() -> Live<BTreeSet<RelayUrl>>`, and support `add(relay)`, `remove(&relay)`, and `set(relays)`. Adding relays wakes open routes via `RouterWork::changes()`; removing or replacing away relays leaves open routes untouched (routes only grow) and takes effect on routes opened later.
  - Verbatim quotes:
    > "would it be possible to configure the indexer and fallback routers at runtime?"
    *(2026-10-28 09:01 UTC, `digdig` `48790/transcript^473`)*
    > "why not simply make it outbox.add(<relay>) so the repl could create the fava instance with the routers installed and empty, so I could add them like that?"
    *(2026-10-28 09:19 UTC, `digdig` `48790/transcript^537`, `docs/specs/routing.md` L716)*
    > "can't we just add to AppRelays something like ... app_relays.relays() // read relays / app_relays.add_relay(\"wss://....\") // adds a relay / app_relays.remove_relay(\"....\") // removes one relay / app_relays.set_relays(relay_list) // replaces the relay list. I don't care about how this behaves; i.e. if it takes effect retroactively ... ideally it does affect existing subscriptions; at least add_relay() would, removing relays from existing subscriptions I don't know if it's supported. But if retroactively affecting is complex in any way, then it doesnt matter"
    *(2026-11-03 09:36 UTC, `digdig` `48994/transcript^1061`, `docs/specs/routing.md` L725–731)*
    > "the other routers should allow for runtime configuration too; do they?"
    > "set means replace, right?"
    *(2026-11-03 09:53 & 09:58 UTC, `digdig` `48994/transcript^1219`, `^1260`, `docs/specs/routing.md` L740)*
    > "for example: fava-repl --routers fallback --outbox-router-relay relay1 would install and define $outbox_router and configure it with relay1 and install and define $fallback_router with [] later I could do $fallback_router.add('relay2')"
    *(2026-11-03 11:08 UTC, `digdig` `48994/transcript^1444`, `docs/specs/routing.md` L768–771)*

### Key Entities

- **`FallbackRouter`**: `Clone` handle sharing `Arc<Value<BTreeSet<RelayUrl>>>` (live relay set) and implementing `fava_routing::Router`. Built via `FallbackRouter::build(relays) -> PreparedRouter` (and `fallbackRouter(relays:)` under the `uniffi` Swift projection).
- **`FallbackWork`**: Per-route `RouterWork` inspecting `earlier: &[Destination]`, reading the live relay snapshot, returning `RouterObservation { destinations, finished: true }`, and signaling relay-set changes via `changes()`.
- **`Destination::covers`**: The set of `PublicKey`s an earlier destination serves (authors on reads; author/recipients on publications). Empty `covers` means the destination does not claim coverage of specific pubkeys.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-router-fallback` or encoded in its BDD suite:

- **Special engine fallback slot or `.routers([...], FallbackRouter)` / `fallbackRelays: [...]` parameter**: Floated as ideas on 2026-09-09 (`986/transcript^983`), explicitly superseded on 2026-09-10 (`794/transcript^617`, `1184/transcript^36`: `"Fallback" is not a special exception; it's just he last router`).
- **Closing or withdrawing a fallback REQ when a late kind `10002` arrives**: Explicitly rejected on 2026-09-09 (`986/transcript^1151`) and confirmed by grow-only routes on 2026-09-10 (`794/transcript^995`). (Replaces NMP's fallback-withdrawal `CLOSE` pattern.)
- **`AppRouter` suppressing `FallbackRouter` for author/recipient coverage**: Explicitly rejected on 2026-09-10 (`794/transcript^1431`); `AppRouter` emits empty `covers` so `FallbackRouter` still covers uncovered pubkeys.
- **Fallback top-up to a relay count minimum (e.g. `< 2` relays per author)**: Rejected NMP pattern (`docs/notes/nmp-audit/domains/routing-and-outbox.md` L87); `FallbackRouter` only covers completely uncovered pubkeys, never tops up partially covered pubkeys.
- **Re-exporting `fava::FallbackRouter` or `fava::routers::FallbackRouter`**: Parked on 2026-11-03 (`48994/transcript^1410`, `^1429`: chose option `b`, direct import from `fava-router-fallback`) because `fava-router-outbox` depends on `fava`.
- **NIP-65 discovery, indexer lookups, local-address filtering, or `RouterId`/hardcoded router names**: Out of scope for `fava-router-fallback` (and local-address filtering was declined on 2026-09-24).

---

## Flagged Gaps & Underdefined / Agent-Chosen Details *(Not in BDD)*

The following gaps and agent-chosen behaviors are documented here so they are NOT accidentally locked in by the BDD suite:

1. **Gap — Waiting for earlier routers to settle (EOSE) before deciding fallback**:
   - *User words*: On 2026-09-09 (`986/transcript^983`, `^1151`), Pablo described fallback acting *after* `fava-router-outbox` receives `EOSE` from indexers with no kind `10002` for `bob` (*"It REQs for their 10002 and, when it EOSEs we only receive a 10002 for alice. We don't have a relay for bob. The fallback router can be hooked in some way so that it can now when other routers have ran"*; *"if a fallback relay is used because the outbox router replies with EOSE and we dont have a 10002 for an author..."*).
   - *Current code*: `RouterWork::routes(&self, earlier: &[Destination])` (`crates/fava-routing/src/lib.rs:110`) does not pass earlier routers' `finished` status, and `docs/specs/routing.md` A28 explicitly gives `FallbackRouter` no completion barrier. On pass 1 — while `fava-router-outbox` is still waiting on indexers (`finished: false`) — `FallbackRouter` immediately emits fallback relays for every not-yet-cached author/recipient (`docs/specs/routing.md` L1137–1147), and because routes only grow, that fallback REQ/publish stays open even if the indexer answers with a valid kind `10002` milliseconds later.
   - *Open question for Pablo*: Should `fava-routing` pass earlier routers' settlement state so `FallbackRouter` waits for earlier routers to finish (e.g. indexer EOSE) before firing, or keep immediate pass-1 fallback per A28?
2. **Gap — Broken `#p`-only read handoff (`specs/006-outbox-router-correctness`, FR-010)**:
   - *Current code*: `crates/routers/fallback/src/lib.rs:109-130` checks only `filter.authors`. Authorless `#p:[alice, bob]` filters fall into the `None` exact-filter branch while `fava-router-outbox` narrows `#p` per relay with empty `covers` (`docs/specs/routing.md` A13). As a result, a multi-pubkey `#p` read fully covered across disjoint relays in `fava-router-outbox` unconditionally triggers `FallbackRouter`, while `fava-router-app` emitting the unnarrowed filter suppresses `FallbackRouter` even when `#p` pubkeys have no relay list.
   - *Planned fix (`Plan 006`)*: Populate `covers` on `#p` reads in `fava-router-outbox`, and handle authorless filters with valid hex `#p` pubkeys symmetrically in `fava-router-fallback` (subtract `covered`, narrow `#p` to `remaining`, emit `covers: remaining`).
3. **Gap — Limited filters (`filter.limit.is_some()`) skip narrowing (`specs/006-outbox-router-correctness`, FR-011)**:
   - *Current code*: `crates/routers/fallback/src/lib.rs:117-119` skips narrowing `authors` whenever `filter.limit.is_some()` (an agent choice in `docs/specs/routing.md` A13/A18, currently covered only by unit test `limited_reads_stay_whole_when_only_some_authors_are_covered`). This sends ~1,000-author (~67 KB) paginated `fava-feed` filters unnarrowed to fallback relays and lets covered authors crowd out uncovered authors' `limit` slots.
   - *Planned fix (`Plan 006`)*: Remove `if filter.limit.is_none()` in both `fava-router-outbox` and `fava-router-fallback` so `authors` and `#p` always narrow while preserving `limit`. Intentionally omitted from BDD so BDD does not lock in the bug.
4. **Gap — Multi-filter author coverage leak (`guidelines-audit/connections-and-delivery/fallback-loses-filters.md`)**:
   - *Current code*: `crates/routers/fallback/src/lib.rs:91-94` flattens `earlier.iter().flat_map(|d| d.covers)` into one request-wide `covered` set. If an earlier router covers `alice` only for one filter (e.g., kind `1`) in a multi-filter read, `FallbackRouter` treats `alice` as covered across the whole read and drops a separate filter (e.g., kind `7`) for `alice`.
5. **Gap — High-fan-out `p`-tag publication fallback storms (`specs/006-outbox-router-correctness`, FR-003/FR-004, owned by `fava-routing`)**:
   - *Current code*: `FallbackRouter` reads recipients from `fava_routing::recipients(event)` (`crates/routers/fallback/src/lib.rs:134`), which currently returns all lowercase `p` tags on every kind — causing `kind:3`, `10000..=19999`, and `>10` `p`-tag publications to trigger fallback for every uncovered `p` tag, and omitting uppercase `"P"` root authors on nested NIP-22 `kind:1111` comments. Plan `006` fixes this centrally in `fava-routing::recipients`.
6. **Resolved constructor alignment (2026-12-02, `015-builder-and-lazy-api-consistency` Slice A)**:
   - `FallbackRouter::build(relays)` now accepts initial relays in Rust as well, matching `AppRouter::build(relays)` and the UniFFI projection `fallbackRouter(relays:)`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/routers/fallback/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios lock in Plan `006` bugs (`limit.is_some()` non-narrowing, `#p` handoff mismatch), multi-filter coverage leaks, or out-of-crate responsibilities.
- **SC-003**: `fava-router-fallback` retains zero knowledge of NIP-65, indexers, or engine-level fallback special cases, and its `Cargo.toml` / `BUILD.bazel` require no new dependencies.
- **SC-004**: `cargo test -p fava-router-fallback --test bdd`, `rustfmt --edition 2024 --check crates/routers/fallback/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-router-fallback --test bdd -- -D warnings` pass cleanly.
