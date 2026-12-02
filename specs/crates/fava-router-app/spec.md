# Feature Specification: `fava-router-app`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-router-app` (`AppRouter`), recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-router-app` provides `AppRouter`, the built-in `fava-routing::Router` that holds an app's configured relays and includes them in every routed read and every routed publication.

- **Owns**:
  - Holding the app's configured relay set (`AppRouter::build(relays)` as the starting list, `relays()`, `add`, `remove`, `set` on a shared `Clone` handle).
  - Returning every configured app relay on every routed read (carrying all of the read's filters unnarrowed) and every routed publication (with no read filters), immediately (`finished: true`), with `covers` left empty.
  - Waking open routes when its relay list changes (`RouterWork::changes`) so added relays reach open routes while removed relays affect only routes opened later.
- **Does NOT own**:
  - Relay discovery, NIP-65 relay-list lookups, or pubkey coverage (`fava-router-outbox` owns NIP-65; `fava-router-hints` owns tag/cache relay hints; `fava-router-fallback` owns covering uncovered pubkeys).
  - Fallback behavior (superseded after May 2026: `fava-router-fallback` is its own last router).
  - Explicit-relay vs routed operation selection (`fava-scope` owns `on_relays` and `only_on_relays` / exclusive bypass; `fava-subscriptions` and `fava-publications` consume `Route`).
  - Route accumulation, router ordering, or handle lookup (`fava-routing` and `fava` own `FavaRouting`, `Routers`, `PreparedRouter`, and `Fava::router::<R>()`).
  - Relay connections, blacklists, relay scoring/ranking, or local-address filtering.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns in `digdig`:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-05-18 09:07 | `digdig` `7897/transcript^9` | `nmp` | Early NMP framing: app relays as configurable app-level relays acting as fallback when a user has no relay list. **Fallback role superseded** 2026-08-17 / 2026-09-03 / 2026-09-10 (app relays are always included; `fava-router-fallback` is a separate last router). |
| 2026-05-18 14:31–15:34 | `digdig` `10391/transcript^7`, `^16` | `nmp` | Reads and plain publications include app relays alongside outbox relays; an empty app relay set simply adds nothing (`"if app relays is empty fuck it"`). |
| 2026-08-17 21:28–21:34 | `digdig` `6937/transcript^88`, `^95` | `nmp` | App relays are always read from and published to when routing is active (`"app relays ALWAYS FUCKING READ AND FUCKING WRITE IN THEM"`). Explicit-relay bypass refined 2026-09-17 and 2026-10-07 in `fava-scope` (`on_relays` additive; exclusive skips routing). |
| 2026-09-03 20:47–21:31 | `digdig` `1153/transcript^208`, `^616` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | App relay router accepts relays always included by default, contributing immediately alongside `fava-router-outbox` in staged routing. |
| 2026-09-10 11:01 | Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c` (`docs/specs/routing.md`) | `fava-new` | Deterministic routers like the app relay router need no relay-selection/intersection algorithm; routers receive filters and events as-is. |
| 2026-09-10 11:26 | `digdig` `794/transcript^995` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | A route only grows while held (`"route only grows, yes, that's fine"`). |
| 2026-09-10 12:11 | `digdig` `794/transcript^1431` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | **Exact `covers` ruling**: routing entries carry `covers` (pubkeys) or empty; app relay router leaves `covers` empty so its relay is included additively without claiming coverage of any pubkey (so `fava-router-fallback` still covers uncovered pubkeys). |
| 2026-11-02 19:13 | `digdig` `48994/transcript^550` | `fava-new` | **No app-wide relay defaults**: app-configured relays live solely in `fava-router-app`, which always returns the configured relays. |
| 2026-11-03 09:27–11:04 | `digdig` `48994/transcript^1038`, `^1061`, `^1093`, `^1197`, `^1272`, `^1283`, `^1410`, `^1429` | `fava-new` | **Supersedes 2026-11-02 fixed-for-lifetime list**: runtime `relays()`, `add`, `remove`, `set`; installed handle retrieved via `Fava::router::<AppRouter>()`; crate lives at `crates/routers/app`, type renamed `AppRelays` → `AppRouter`, no `fava` re-export for now. |
| 2026-11-04 16:14–16:25 | `digdig` `50706/transcript^1467`, `^1501`, `^1543` | `fava-new` | `AppRouter::build(relays)` prepares the router with its starting relay list for `Fava::new`'s required router list; `fava.router::<AppRouter>()` hands back `Option<AppRouter>`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/routers/app/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Always include configured app relays on reads and publications (Priority: P1)

An app configures `AppRouter::build(relays)` in `FavaBuilder::routers` so every routed read queries all configured app relays with every filter unnarrowed, every routed publication delivers to all configured app relays with no read filters, and an empty starting relay set adds nothing while finishing immediately.

**Why this priority**: Always including the app's configured relays on every routed read and publication — replacing any separate "app-wide relay default" — is the core purpose of `fava-router-app`.

**Independent Test**: Build `Fava` with `AppRouter::build(relays)`, retrieve the installed handle via `fava.router::<AppRouter>()`, route a multi-filter read and a publication, and verify destinations, filters, and immediate completion; repeat with an empty starting list.

**Acceptance Scenarios** (`crates/routers/app/tests/features/routing.feature`):

1. **Given** an `AppRouter` built with `wss://app-a.example` and `wss://app-b.example`, **When** a read is routed with filters `kind 1 by alice` and `kind 0 with limit 3`, **Then** the route finishes immediately, targets `wss://app-a.example` and `wss://app-b.example`, and each relay receives both filters unnarrowed. *(Maps to `FR-001`, `FR-004`)*
2. **Given** an `AppRouter` built with `wss://app-a.example` and `wss://app-b.example`, **When** a publication by `alice` tagging `bob` is routed, **Then** the route finishes immediately, targets `wss://app-a.example` and `wss://app-b.example`, and no destination carries read filters. *(Maps to `FR-002`, `FR-004`)*
3. **Given** an `AppRouter` built with no starting relays, **When** a read for `kind 1 by alice` is routed and a publication by `alice` is routed, **Then** both routes finish immediately with no destinations. *(Maps to `FR-004`)*

---

### User Story 2 - Contribute additively without claiming `covers` (Priority: P1)

An app installs `AppRouter` alongside other routers (such as `fava-router-fallback` listed after it). `AppRouter` includes its relays without claiming to cover any specific pubkey (`covers` is empty), so later routers still see uncovered pubkeys on both reads and publications and add their own relays additively.

**Why this priority**: Pablo explicitly ruled on 2026-09-10 that `AppRouter` leaves `covers` empty (`"this relay x doesnt cover anyone specific but its to be included anyway"`) so fallback remains an ordinary last router and is never suppressed by app relays.

**Independent Test**: Place `AppRouter` ahead of a coverage-checking fallback router in `FavaRouting`, route both an authored read and a publication, inspect `AppRouter`'s emitted `covers`, and confirm both the app relay and the fallback relay are selected.

**Acceptance Scenarios** (`crates/routers/app/tests/features/routing.feature`):

1. **Given** an `AppRouter` built with `wss://app.example` installed before a fallback router on `wss://fallback.example`, **When** a read for `kind 1 by alice` is routed, **Then** `AppRouter` leaves `covers` empty on its destination, the fallback router sees `alice` as uncovered, and the route includes both `wss://app.example` and `wss://fallback.example`. *(Maps to `FR-003`)*
2. **Given** an `AppRouter` built with `wss://app.example` installed before a fallback router on `wss://fallback.example`, **When** a publication by `alice` tagging `bob` is routed, **Then** `AppRouter` leaves `covers` empty on its destination, the fallback router sees `alice` and `bob` as uncovered, and the route includes both `wss://app.example` and `wss://fallback.example`. *(Maps to `FR-003`)*

---

### User Story 3 - Inspect and update app relays at runtime through the installed handle (Priority: P1)

An app retrieves its installed `AppRouter` handle from `fava.router::<AppRouter>()` without storing a separate reference, reads the live relay list via `relays()`, and updates it at runtime via `add`, `remove`, and `set`. Newly added relays reach already-open routes as well as future routes; removed or dropped relays stay on already-open routes (routes only grow) and are omitted from routes opened afterwards.

**Why this priority**: Pablo explicitly requested runtime `relays()`, `add`, `remove`, `set`, and `fava.router::<AppRouter>()` on 2026-11-03 so apps and the REPL can reconfigure app relays after constructing `Fava`.

**Independent Test**: Construct `Fava` with `AppRouter::build(...)`, retrieve cloned handles via `fava.router::<AppRouter>()`, open a live route, exercise `add`, `remove`, and `set`, and verify `relays()`, the already-open route, and routes opened afterwards.

**Acceptance Scenarios** (`crates/routers/app/tests/features/runtime_relays.feature`):

1. **Given** a `Fava` instance constructed with `AppRouter::build(["wss://app-a.example"])`, **When** the installed `AppRouter` handle is retrieved twice from `Fava` and `wss://app-b.example` is added through the first handle, **Then** both handles report `wss://app-a.example` and `wss://app-b.example` from `relays()`. *(Maps to `FR-004`, `FR-005`)*
2. **Given** an `AppRouter` built with `wss://app-a.example` and an open read route, **When** `wss://app-b.example` is added at runtime, **Then** the open route grows to include `wss://app-a.example` and `wss://app-b.example`, and a newly opened route also includes both. *(Maps to `FR-005`, `FR-006`)*
3. **Given** an `AppRouter` built with `wss://app-a.example` and `wss://app-b.example`, and an open read route, **When** `wss://app-a.example` is removed at runtime, **Then** `relays()` contains only `wss://app-b.example`, the open route keeps both `wss://app-a.example` and `wss://app-b.example`, and a route opened afterwards contains only `wss://app-b.example`. *(Maps to `FR-005`, `FR-006`)*
4. **Given** an `AppRouter` built with `wss://app-a.example` and an open read route, **When** the relay list is replaced via `set` with `wss://app-b.example` and `wss://app-c.example`, **Then** `relays()` contains `wss://app-b.example` and `wss://app-c.example`, the open route grows to include `wss://app-a.example`, `wss://app-b.example`, and `wss://app-c.example`, and a route opened afterwards contains only `wss://app-b.example` and `wss://app-c.example`. *(Maps to `FR-005`, `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Routed reads include all configured app relays with every filter unnarrowed)**: `AppRouter` MUST include every configured app relay in every routed read, carrying all filters of the read request as-is and reporting `finished: true` immediately without network lookups or relay caps.
  - Verbatim quotes:
    > "by default: publish per outbox
    > app relays ALWAYS FUCKING READ AND FUCKING WRITE IN THEM
    > indexers: always publish kind:0, kind:3, kind:1xxxx events in them"
    *(2026-08-17 21:28 UTC, `digdig` `6937/transcript^88`, `docs/specs/routing.md` L173–175)*
    > "app relay routers accepts relays that are always used (i.e. always included by default)"
    *(2026-09-03 20:47 UTC, `digdig` `1153/transcript^208`, `docs/specs/routing.md` L275)*
    > "but other routers that are more deterministic (like app relay router) don't need any of this; this logic/algorithms/design are a router-specific thing."
    *(2026-09-10 11:01 UTC, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`, `docs/specs/routing.md` L497)*
    > "huh? I dont undetstand; there should be no \"app-wide\" relay defaults; that's the job of routers, particularly of app router that always returns the configured relays as the router to be used"
    *(2026-11-02 19:13 UTC, `digdig` `48994/transcript^550`, `docs/EXPLICIT_REQUIREMENTS.md` L3011)*

- **FR-002 (Routed publications include all configured app relays)**: `AppRouter` MUST include every configured app relay in every routed publication, immediately (`finished: true`), with no read filters attached.
  - Verbatim quotes:
    > "app relays ALWAYS FUCKING READ AND FUCKING WRITE IN THEM"
    *(2026-08-17 21:28 UTC, `digdig` `6937/transcript^88`)*
    > "app-relay router says \"publish it to r1\"
    > outbox relay says \"publish it to the author's relay r2\"
    > ...
    > all this happens basically immediately since its all reading from local sources"
    *(2026-09-03 21:31 UTC, `digdig` `1153/transcript^616`, `docs/specs/routing.md` L297–300)*

- **FR-003 (Additive contribution with empty `covers`)**: `AppRouter` MUST leave `covers` empty on every destination it returns so its relays are included additively without claiming coverage of any pubkey, allowing later routers (such as `fava-router-fallback`) to still cover uncovered pubkeys.
  - Verbatim quotes:
    > "1. `people` is retarded. this are not poeple, these are pubkeys, you fucking moron. routing entries could have like a \"covers\" that can be set to a bunch of pubkeys or to empty (which means it doesn't cover anyone specific), for example app relay routers could say \"this query you asked for, this relay x doesnt cover anyone specific but its to be included anyway\"."
    *(2026-09-10 12:11 UTC, `digdig` `794/transcript^1431`, `docs/specs/routing.md` L560)*
    > "add as a note: \"Fallback\" is not a special exception; it's just he last router."
    *(2026-09-10 10:50 UTC, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`, `docs/specs/routing.md` L473)*

- **FR-004 (Prepared via `AppRouter::build(relays)` for `FavaBuilder::routers` and retrieved via `Fava::router::<AppRouter>()`)**: `AppRouter::build(relays)` MUST accept the starting relay list (including an empty list, which routes nothing) and return a `PreparedRouter` for `FavaBuilder::routers`; `fava.router::<AppRouter>()` MUST hand back the installed `AppRouter` handle so the app needs no separate reference.
  - Verbatim quotes:
    > "3. that's ok, if app relays is empty fuck it."
    *(2026-05-18 15:34 UTC, `digdig` `10391/transcript^16`)*
    > "but then the app needs to keep track of the app relays router? can't fava just give it the handle in some way?"
    *(2026-11-03 09:38 UTC, `digdig` `48994/transcript^1093`, `docs/specs/routing.md` L733–734)*
    > "why cant I just fucking do let outbox = OutboxRouter::build([ \"wss://relay1\", \"wss://relay2\" ])
    > let app_relays = AppRelaysRouter::build([ .. ])
    >
    > let fava = Fava::builder(...).routers([ app_relays, outbox ])."
    *(2026-11-04 16:14 UTC, `digdig` `50706/transcript^1467`, confirmed `^1543`: `"sounds good to me"`, `docs/EXPLICIT_REQUIREMENTS.md` L3158–3178)*

- **FR-005 (Runtime relay inspection and mutation: `relays`, `add`, `remove`, `set`)**: `AppRouter` MUST let callers read the current relay list (`relays()`) and mutate it at runtime via `add`, `remove`, and `set`, with cloned handles sharing one relay list.
  - Verbatim quotes:
    > "can't we just add to AppRelays something like
    >
    > let app_relays = $fava.routers().get('app_relay') // not this; I don't know what would be the rust idiomatic way of doing this
    > app_relays.relays() // read relays
    > app_relays.add_relay(\"wss://....\") // adds a relay
    > app_relays.remove_relay(\"....\") // removes one relay
    > app_relays.set_relays(relay_list) // replaces the relay list"
    *(2026-11-03 09:36 UTC, `digdig` `48994/transcript^1061`, approved `^1197`: `"/goal looks good -- implement, document, update readme(s) accordingly"`, `docs/specs/routing.md` L725–738)*

- **FR-006 (Open routes gain runtime additions and keep removed relays)**: Adding relays via `add` or introducing new relays via `set` MUST wake already-open routes so they include the new relays; removing a relay via `remove` or dropping relays via `set` MUST leave already-open routes unchanged (routes only grow) and take effect on routes opened afterwards.
  - Verbatim quotes:
    > "route only grows, yes, that's fine."
    *(2026-09-10 11:26 UTC, `digdig` `794/transcript^995`, `docs/specs/routing.md` L516)*
    > "I don't care about how this behaves; i.e. if it takes effect retroactively (i.e. existing subscriptions use the added relays) or not (only affects followup subscriptions).
    >
    > ideally it does affect existing subscriptions; at least add_relay() would, removing relays from existing subscriptions I don't know if it's supported. But if retroactively affecting is complex in any way, then it doesnt matter"
    *(2026-11-03 09:36 UTC, `digdig` `48994/transcript^1061`, approved `^1197`)*

### Key Entities

- **`AppRouter`**: Cloneable handle wrapping a shared live set of `RelayUrl`s (`Arc<Value<BTreeSet<RelayUrl>>>`). Implements `fava_routing::Router` and is prepared for `FavaBuilder::routers` via `AppRouter::build(relays) -> PreparedRouter`.
- **`Destination`** (`fava-routing`): `{ relay, filters, covers }` emitted by `AppRouter` for each configured relay with all read filters (or none for publications) and empty `covers`.
- **`PreparedRouter`** (`fava`): Concrete cloneable recipe returned by `AppRouter::build(relays)` so heterogeneous routers can be listed together in `FavaBuilder::routers`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-router-app` or encoded in its BDD suite:

- **Fallback role inside `fava-router-app`**: Early May 2026 framing (`7897/transcript^9`) described app relays as fallback for users without relay lists; superseded 2026-08-17 (`6937/transcript^88`) and 2026-09-10 (`794/transcript^1431`, Pi `01a08ae6`). `fava-router-app` always includes its relays and covers no one; `fava-router-fallback` owns fallback behavior.
- **App-wide relay defaults outside routers (`Fava::apply` / default relay settings)**: Rejected 2026-11-02 (`48994/transcript^550`). App relays live in `fava-router-app`.
- **Fixed-for-lifetime `AppRelays::new(relays)`**: Restored fixed on 2026-11-02, superseded on 2026-11-03 (`48994/transcript^1061`, `^1197`) by runtime `relays()`, `add`, `remove`, `set`, and on 2026-11-04 (`50706/transcript^1467`, `^1543`) by `AppRouter::build(relays)` (making `new` private).
- **Removing relays from already-open routes**: Ruled out by `"route only grows, yes, that's fine"` (`794/transcript^995`, 2026-09-10) and accepted in `48994/transcript^1061`, `^1197` (2026-11-03).
- **`fava::AppRouter` or `fava::routers::AppRouter` re-export**: Parked on 2026-11-03 (`48994/transcript^1410`, `^1429`: option `b`) due to the `fava-router-outbox` → `fava` cycle; apps import `fava_router_app::AppRouter` directly.
- **Local/private relay URL filtering (`127.0.0.1`, `localhost`, `192.168.*`)**: Explicitly deferred on 2026-09-24 (`docs/specs/routing.md` L642, A25).
- **Relay scoring/ranking, blacklists, or explicit-relay bypass logic**: Relay scoring is deferred (2026-09-10 `794/transcript^995`); explicit-relay bypass (`only_on_relays`) and additive `on_relays` belong to `fava-scope` and `fava-subscriptions`/`fava-publications`, not `fava-router-app`.

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following details exist in `crates/routers/app/src/` or `docs/specs/routing.md` as agent choices rather than explicit user specifications, so they are **not** encoded as user-authored BDD scenarios:

1. **Authorless read filters when `AppRouter` precedes `FallbackRouter` (`docs/specs/routing.md` A18)**:
   - *Current behavior*: `AppRouter` always emits every filter on its relays with empty `covers`. `FallbackRouter` treats an authorless read filter as already carried if any earlier destination includes that exact filter — so when `AppRouter` has at least one relay, `FallbackRouter` does not duplicate an authorless filter on its fallback relays, whereas for authored reads and publications `FallbackRouter` checks `covers` and still covers every uncovered pubkey.
   - *Provenance*: Agent-chosen in `fava-router-fallback` (`docs/specs/routing.md` A18), not a rule inside `fava-router-app`.
2. **`Live<BTreeSet<RelayUrl>>` representation and duplicate/no-op suppression (`docs/specs/routing.md` A31)**:
   - *Current code*: `relays()` returns `Live<BTreeSet<RelayUrl>>` (deduplicated, sorted by URL); calling `add` for an already-present relay, `remove` for an absent relay, or `set` with an identical set does not emit a `Value` change notification.
   - *Provenance*: Agent-chosen in `docs/specs/routing.md` A29/A31 (`fava_live::Value` + `BTreeSet`); Pablo asked for `relays()`, `add`, `remove`, `set` without specifying collection ordering or no-op wake semantics.
3. **Reusable `Clone` `PreparedRouter` and Swift `appRouter(relays:)` binding (`crates/routers/app/src/uniffi.rs`, `docs/specs/swift-bindings.md` A13)**:
   - *Current code*: `AppRouter::build(relays)` returns a `Clone` `PreparedRouter` so one value can be passed to multiple `Fava::new` calls, and with the `uniffi` feature exports `appRouter(relays: Vec<RelayUrl>) -> Arc<PreparedRouter>`.
   - *Provenance*: Agent-chosen for Swift/UniFFI ownership constraints (`docs/specs/routing.md` A34, `docs/specs/swift-bindings.md` A13).
4. **Runtime "why a relay was picked" inspection view (`docs/specs/routing.md` A10)**:
   - *Status*: Hedged user request on 2026-09-10 (`15/transcript^219`: `"very cherry-on-top and shouldn't add much complexity"`). Not built on `master`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/routers/app/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, internal synchronization details, or responsibilities owned by `fava-router-fallback`, `fava-router-outbox`, `fava-scope`, or `fava-routing`.
- **SC-003**: `fava-router-app` performs no network lookups, connects to no relays, claims no pubkey coverage (`covers` empty), and reports `finished: true` immediately.
- **SC-004**: `cargo test -p fava-router-app --test bdd`, `rustfmt --edition 2024 --check crates/routers/app/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-router-app --test bdd -- -D warnings` pass cleanly, and `crates/routers/app/BUILD.bazel` defines the matching `rust_test(name = "bdd", ...)` target.
