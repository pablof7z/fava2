# Feature Specification: `fava-router-outbox`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-router-outbox`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, Claude archive `9417d933-227f-4a70-a9e7-fac540112da7.jsonl`, plus `docs/specs/routing.md` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-router-outbox` provides `OutboxRouter`, an ordinary `fava_routing::Router` that routes reads and publications through authors' and recipients' selected NIP-65 (`kind:10002`) relay lists — the Nostr outbox model.

- **Owns**:
  - Discovering unknown pubkeys' `kind:10002` relay lists from configured indexer relays through ordinary `fava.subscribe(...)` calls (never via direct `fava-events` access or router-only query interfaces).
  - Parsing NIP-65 `r` tags (read, write, or both) from the event level's selected `kind:10002` events, without implementing generic event-replacement winner selection.
  - Bounded in-memory LRU caching (1,000 entries) mapping pubkeys to their selected relay lists or known-empty (`EOSE` with no list) results so resolved pubkeys do not trigger repeated lookups.
  - Overlap-minimizing relay selection (at most 2 relays per pubkey) and per-relay filter narrowing for author reads (authors' write relays), `#p`-only reads (tagged pubkeys' read relays), and publication recipients (recipients' read relays).
  - Author publication write-relay selection (all write relays by default, optionally capped by `author_max_write_relays` without capping reads) and routing `kind:0`, `kind:3`, and `kind:10000..=19999` publications to configured indexer relays.
  - Staged/incremental destination delivery (`RouterObservation { destinations, finished }`) so known pubkeys route immediately while slower indexer lookups remain pending, and runtime indexer configuration (`relays()`, `add`, `remove`, `set`) over shared `Clone` handles retrieved via `Fava::router::<OutboxRouter>()`.
- **Does NOT own**:
  - Generic event-replacement winner selection (`fava-router-outbox` consumes the event level's selected `kind:10002` events).
  - Engine routing passes, grow-only route accumulation, or `fava_routing::recipients` extraction (`fava-routing`).
  - Always-included app relays (`fava-router-app`), event/tag relay hints (`fava-router-hints`), or uncovered-pubkey fallback (`fava-router-fallback`).
  - Local/private relay address filtering (explicitly declined on 2026-09-24) or `kind:10006` relay blacklisting (belongs at the connection layer, not inside `fava-router-outbox`).
  - Reading `kind:0`, `kind:3`, or `kind:10000..=19999` from indexers (explicitly kept on normal relays per Pablo's 2026-11-06 ruling).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-05-19 12:19–12:25 | `digdig` `8210/transcript^2`, `^4` | `nmp` | All writes go to write relays; `kind:0`, `kind:3`, and `kind:1xxxx` publications also go to indexer relays. |
| 2026-06-19 | `digdig` `11277/transcript^2` | `nmp` | List events (`kind:3` and `kind:1xxxx`) must not publish to `p`-tagged users' inbox relays (only author write relays, indexers, and app relays). |
| 2026-07-11 | `digdig` `11725/transcript^27`, `^28` | `nmp` | Events with `>10` `p` tags, `kind:3`, or `kind:1xxxx` do not fan out to `p`-tagged recipients' inbox relays. |
| 2026-07-28 21:00–21:29 | `digdig` `11308/transcript^43`, `^44` (`e818c1a1-a463-4012-8173-16fb56289f5a`) | `nmp` | Outbox discovery can finish: indexer `EOSE` determines whether a pubkey has a `kind:10002`. Routing crates use the ordinary querying system, never a parallel one. |
| 2026-08-11 18:07 | `digdig` `17539/transcript^4554` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | Never publish to all relays in a recipient's `kind:10002` (DoS risk) — select max 2 per tagged pubkey; relay blacklists gate connections, not outbox resolution. |
| 2026-08-17 21:28 | `digdig` `6937/transcript^88` (`1a41c8d1-2303-4932-9eb3-76e98c9f111d`) | `nmp` | Publish per outbox by default; always publish `kind:0`, `kind:3`, and `kind:1xxxx` events to indexers. |
| 2026-08-19 11:53 | `digdig` `10794/transcript^35` (`cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`) | `nmp` | Never send a read `REQ` to all 500 relays of an author; compute intersections finding the fewest relays with ideally 2 overlapping relays per author. |
| 2026-08-23 19:07 | `digdig` `1665/transcript^293` (`01a02ff6-64ec-7b92-9e1d-d6188d6b440f`) | `fava-old` | Rejected router-only query/observation vocabulary (`RouterQueries`, `RouterObservation` as separate query APIs); use existing types. |
| 2026-09-03 08:50 & 20:47 | `digdig` `1284/transcript^2490`, `1153/transcript^208`, `^616` | `fava-new` | `OutboxRouter` takes indexer relays; routing results arrive in stages without blocking known relays on slow indexer lookups. |
| 2026-09-10 11:01–11:45 | `digdig` `1184/transcript^66`, `^95`, `794/transcript^995`, `^1068` | `fava-new` | Same router criteria for reads and writes; overlap-minimizing 2-relay selection; routers call `fava.subscribe(...)` as normal; routes only grow; LRU 1,000 entries. |
| 2026-09-12 & 2026-09-13 | `digdig` `794/transcript^9785`, `^10619` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | `fava-router-outbox` keeps an in-memory LRU of `pubkey -> relays` including known-empty results after indexer `EOSE`, avoiding repeated `kind:10002` lookups. |
| 2026-09-14 16:26 & 18:37 | `digdig` `164/transcript^3001`, `^3752` (`97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`) | `fava-new` | Routers must NOT talk directly to `fava-events`; they call `fava.subscribe(...)` like any other caller. |
| 2026-09-24 08:17 | `digdig` `140/transcript^830` (`7ec41cf4-7041-455e-a0e3-c30728765bf5`) | `fava-new` | Do not filter out `127.0.0.1` / local relays for now; tagged-read filter gap on outbox (`#p`) is real and must be addressed. |
| 2026-10-06 | `digdig` `5/transcript^1808`, `^2532` (`docs/specs/routing.md` L665–690) | `fava-new` | `fava-router-outbox` consumes selected events rather than doing replacement checks; incremental destinations stream without waiting for slower pubkeys on both reads and writes. |
| 2026-10-14 09:44 | `digdig` `2716/transcript^3178` (`docs/specs/routing.md` L708) | `fava-new` | Default publication routing uses all of the author's write relays; optional `author_max_write_relays` caps them when set; preferring connected relays deferred. |
| 2026-10-28 & 2026-11-03 | `digdig` `48790/transcript^473`, `^537`, `48994/transcript^1219`, `^1260`, `^1283`, `^1410`, `^1429` | `fava-new` | Runtime indexer configuration via `relays()`, `add`, `remove`, `set` and `Fava::router::<OutboxRouter>()`; crate lives at `crates/routers/outbox` with type `OutboxRouter`, imported directly (option `b`). |
| 2026-11-04 16:14 | `digdig` `50706/transcript^1467` | `fava-new` | Construct with `OutboxRouter::build([indexers...])` and pass directly in `Fava::new`'s router list. |
| 2026-11-06 14:23 | Claude archive `9417d933` line 1360 (`docs/EXPLICIT_REQUIREMENTS.md` L5271) | `fava-new` | Keep reading `kind:1xxxx` events from normal relays (not indexers) for now. |
| 2026-12-02 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava`, "Builder consistency") | `fava-new` | Replace `OutboxRouter::build(indexers)` with `OutboxRouter::builder(indexers).author_max_write_relays(...).build()` (and UniFFI `OutboxRouterBuilder`) so author write limits apply before installation and restored publication delivery. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors grounded in Pablo's verified requirements and unaffected by open bugs slated for fix in Plan `006-outbox-router-correctness` are encoded in the executable BDD suite (`crates/routers/outbox/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Route reads through NIP-65 relay lists with 2-relay overlap minimization (Priority: P1)

An app installs `OutboxRouter::builder([indexer]).build()` into `FavaBuilder::routers`. When a read filter names `authors`, `fava-router-outbox` queries the indexer via ordinary `fava.subscribe(...)` for those authors' `kind:10002` relay lists, routes the read to their write relays using overlap-minimizing selection (at most 2 relays per author), and narrows each picked relay's filter to the authors it serves. When a read filter has no `authors` and names `#p` pubkeys, `fava-router-outbox` routes to those tagged pubkeys' read relays and narrows `#p` per relay. Reads of `kind:10000` and `kind:0` route to normal author write relays rather than indexers.

**Why this priority**: Discovering `kind:10002` relay lists and minimizing relay fan-out while serving reads from authors' write relays (and `#p` reads from tagged pubkeys' read relays) is the core purpose of `fava-router-outbox`.

**Independent Test**: Install `OutboxRouter::builder([indexer]).build()` via `Fava::builder`, store signed `kind:10002` relay lists on the indexer, open routed reads for single authors, overlapping multi-author lists, `#p`-only filters, and `kind:10000`/`kind:0` filters, and verify indexer `REQ`s plus selected relays and narrowed filters.

**Acceptance Scenarios** (`crates/routers/outbox/tests/features/read_routing.feature`):

1. **Given** `OutboxRouter` with indexer `"wss://indexer.example"` holding `alice`'s `kind:10002` (`"wss://alice-read.example"` read, `"wss://alice-write.example"` write, `"wss://alice-both.example"` both), **When** a routed read opens for kind `1` by `alice`, **Then** `"wss://indexer.example"` receives a `kind:10002` `REQ` for `alice`, discovery finishes, and the route selects `"wss://alice-write.example"` and `"wss://alice-both.example"` (not `"wss://alice-read.example"` or the indexer). *(Maps to `FR-001`, `FR-002`)*
2. **Given** `OutboxRouter` with indexer `"wss://indexer.example"` and resolved write relays `alice: [r1, r2, r3, r4]`, `bob: [r1, r3, r5, r6]`, `carol: [r2, r3, r7]` in `OutboxRouter` memory, **When** a routed read opens for kind `1` by `alice, bob, carol`, **Then** discovery finishes selecting only `"wss://r1.example"`, `"wss://r2.example"`, and `"wss://r3.example"` (at most 2 relays per author), with `"wss://r3.example"` narrowed to `alice, bob, carol`, `"wss://r1.example"` narrowed to `alice, bob`, and `"wss://r2.example"` narrowed to `carol`. *(Maps to `FR-002`)*
3. **Given** `OutboxRouter` with indexer `"wss://indexer.example"` holding read and write-only relays for `alice` and `bob`, **When** an authorless routed read opens for kind `1` tagged `#p: alice, bob`, **Then** discovery finishes selecting `"wss://alice-read.example"` narrowed to `#p: alice` and `"wss://bob-read.example"` narrowed to `#p: bob`, excluding write-only relays. *(Maps to `FR-003`)*
4. **Given** `OutboxRouter` with indexer `"wss://indexer.example"` holding `alice`'s write relay `"wss://alice-write.example"`, **When** routed reads open for `kind:10000` by `alice` and `kind:0` by `alice`, **Then** both routes select only `"wss://alice-write.example"` and never select `"wss://indexer.example"`. *(Maps to `FR-005`)*

---

### User Story 2 - Route publications to author write relays, capped recipient read relays, and indexers for kinds `0`/`3`/`1xxxx` (Priority: P1)

When an app routes a publication, `fava-router-outbox` sends to every write relay of the author by default (or at most `author_max_write_relays` when configured at runtime, without affecting read routing), picks at most 2 read relays per `p`-tagged recipient using overlap minimization across recipients, and includes configured indexers for `kind:0`, `kind:3`, and `kind:10000..=19999` publications while keeping indexers out of ordinary `kind:1` publications.

**Why this priority**: Publications require both reliable fan-out to all of an author's write relays (with optional cap), DoS-bounded recipient inbox delivery, and indexer coverage for discovery kinds (`0`, `3`, `1xxxx`).

**Independent Test**: Open routed publications for `kind:1` (with single and multiple recipients, with and without `author_max_write_relays`) and for `kind:0`, `kind:3`, and `kind:10002`, and verify exact destination relay sets.

**Acceptance Scenarios** (`crates/routers/outbox/tests/features/publication_routing.feature`):

1. **Given** `alice` has 3 write relays (`w1, w2, w3`) and `bob` has 4 read relays (`b1, b2, b3, b4`) plus write-only `b-write`, **When** a routed `kind:1` publication by `alice` tagging `bob` opens, **Then** the route selects all 3 of `alice`'s write relays plus 2 of `bob`'s read relays (`b1, b2`), excluding `b-write` and the indexer. *(Maps to `FR-004`)*
2. **Given** `alice` has 3 write relays (`w1, w2, w3`), **When** `author_max_write_relays` is set to `2` and a `kind:1` publication by `alice` opens, **Then** the route selects `w1, w2`; **When** `author_max_write_relays` is cleared to `None`, **Then** the open publication route grows to include `w3`; **When** `author_max_write_relays` is set to `1` and a read for `alice` opens, **Then** the read still selects 2 write relays (`w1, w2`). *(Maps to `FR-004`)*
3. **Given** `alice` has write relay `w1` and indexer `"wss://indexer.example"`, **When** routed publications by `alice` open for `kind:0`, `kind:3`, `kind:10002`, and `kind:1`, **Then** kinds `0`, `3`, and `10002` each select both `w1` and `"wss://indexer.example"`, while `kind:1` selects only `w1`. *(Maps to `FR-005`)*
4. **Given** `alice` writes `w1`, `bob` reads `[s1, s2, b1]`, and `carol` reads `[s1, s2, c1]` resolved in `OutboxRouter` memory, **When** a routed `kind:1` publication by `alice` tagging `bob, carol` opens, **Then** the route selects `w1, s1, s2`, sharing the two overlapping read relays across both recipients. *(Maps to `FR-004`)*

---

### User Story 3 - Stream known destinations immediately and remember resolved and empty lookups in memory (Priority: P1)

`fava-router-outbox` never holds back destinations for pubkeys it already knows while waiting on slower indexer lookups for other pubkeys. Once every configured indexer answers `EOSE` with no `kind:10002` for a pubkey, discovery finishes and both found lists and known-empty results are remembered in the in-memory LRU so later routes do not re-query indexers.

**Why this priority**: Staged delivery prevents slow or unreachable indexers from blocking reads and publishes to known relays, and LRU memory of both hits and misses prevents constant `kind:10002` churn.

**Independent Test**: Warm-resolve `alice`, silence the indexer while opening a publication by `alice` tagging unknown `bob`, verify `alice`'s write relay appears immediately while `finished` is `false`, push `bob`'s `kind:10002` live and verify the route grows and finishes; separately verify `EOSE` with no list and cached hits produce zero additional indexer `REQ`s on subsequent routes.

**Acceptance Scenarios** (`crates/routers/outbox/tests/features/discovery_and_memory.feature`):

1. **Given** `alice`'s write relay `w1` is already known to `OutboxRouter` and `"wss://indexer.example"` is silent for unknown `bob`, **When** a routed `kind:1` publication by `alice` tagging `bob` opens, **Then** `w1` is selected immediately while discovery is still unfinished; **When** `"wss://indexer.example"` later delivers `bob`'s `kind:10002` (`b-read`), **Then** the open route adds `b-read`, keeps `w1`, and finishes discovery. *(Maps to `FR-006`)*
2. **Given** `"wss://indexer.example"` has no `kind:10002` for `alice`, **When** a routed read opens for `alice`, **Then** `"wss://indexer.example"` receives 1 `kind:10002` `REQ` and discovery finishes with no destinations; **When** a second routed read opens for `alice`, **Then** it finishes immediately with no additional indexer `REQ`s. *(Maps to `FR-007`)*
3. **Given** `"wss://indexer.example"` holds `alice`'s `kind:10002` (`w1`), **When** a first routed read resolves `w1` with 1 indexer `REQ` and a second routed read opens for `alice`, **Then** the second route selects `w1` and finishes immediately with zero additional indexer `REQ`s. *(Maps to `FR-007`)*

---

### User Story 4 - Configure indexers at runtime via `relays()`, `add`, `remove`, and `set` (Priority: P2)

An app can install `OutboxRouter::builder([]).build()` with no initial indexers and configure indexers at runtime through `fava.router::<OutboxRouter>()`. Unknown authors stay pending until an indexer is added; adding an indexer queries pending authors and adds the indexer to open `kind:0`/`3`/`1xxxx` publications; removing an unanswered indexer concludes discovery when all remaining indexers have answered; and replacing indexers via `set` grows open routes while applying removals to routes opened later.

**Why this priority**: Runtime indexer configuration was explicitly requested for the REPL and apps so `Fava` can be built with routers installed empty and configured dynamically.

**Independent Test**: Build `Fava` with `OutboxRouter::builder([]).build()` and with starting indexers, manipulate indexers via `add`, `remove`, and `set`, and observe live `relays()`, pending lookup resolution, and open-vs-later `kind:0` publication routes.

**Acceptance Scenarios** (`crates/routers/outbox/tests/features/runtime_indexers.feature`):

1. **Given** `OutboxRouter::builder([]).build()` installed with no indexers and `"wss://indexer.example"` holding `alice`'s write relay `w1`, **When** a routed read opens for `alice`, **Then** `relays()` is empty, no indexer `REQ` is sent, and discovery stays unfinished; **When** `"wss://indexer.example"` is added via `add`, **Then** `relays()` contains `"wss://indexer.example"`, the indexer is queried, and the open route resolves `w1` and finishes. *(Maps to `FR-001`, `FR-008`)*
2. **Given** `OutboxRouter` with empty `"wss://idx-a.example"` (answers `EOSE`) and silent `"wss://idx-b.example"`, **When** a routed read opens for unknown `alice`, **Then** both indexers are asked and discovery stays unfinished; **When** `"wss://idx-b.example"` is removed via `remove`, **Then** `relays()` contains only `"wss://idx-a.example"` and discovery finishes. *(Maps to `FR-008`)*
3. **Given** `OutboxRouter` with `"wss://idx-a.example"` and `alice`'s write relay `w1`, **When** a `kind:0` publication by `alice` opens, indexers are replaced with `["wss://idx-b.example"]` via `set`, and a second `kind:0` publication by `alice` opens, **Then** `relays()` contains only `"wss://idx-b.example"`, the first open publication selects `w1`, `"wss://idx-a.example"`, and `"wss://idx-b.example"`, and the second selects only `w1` and `"wss://idx-b.example"`. *(Maps to `FR-005`, `FR-008`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (`OutboxRouter::builder` and ordinary `fava.subscribe(...)` lookup on indexers)**: `OutboxRouter::builder(indexers).author_max_write_relays(...).build()` MUST install into `FavaBuilder::routers`, be retrievable via `Fava::router::<OutboxRouter>()`, and query configured indexer relays for unknown pubkeys' `kind:10002` relay lists using ordinary `fava.subscribe(...)` calls (never direct `fava-events` access or router-only query APIs).
  - Verbatim quotes:
    > "why cant I just fucking do let outbox = OutboxRouter::build([ \"wss://relay1\", \"wss://relay2\" ])"
    *(2026-11-04 16:14 UTC, `digdig` `50706/transcript^1467`)*
    > "outbox router receives indexer relays to be used"
    *(2026-09-03 20:47 UTC, `digdig` `1153/transcript^208`, `docs/specs/routing.md` L274)*
    > "can't the routers just call fava.subscribe.... as normal? like I don't get why they can't access everything an app would be able to access"
    *(2026-09-10 11:22 UTC, `digdig` `1184/transcript^95`, `docs/specs/routing.md` L511)*
    > "why would fava-router-* talk to fava-events instead of using fava.subscribe(.... like any other caller???"
    > "like, fucking outbox and routers DO NOT FUCKING TALK TO THE FAVA-EVENTS DIRECTLY, THEY FUCKING USE FAVA.SUBSCRIBE .... CANT YOU USE AT LEAST FUCKING DO THAT??!??!!"
    *(2026-09-14 16:26 & 18:37 UTC, `digdig` `164/transcript^3001`, `^3752`, `docs/specs/routing.md` L586–590)*

- **FR-002 (Author read routing to write relays with 2-relay overlap minimization and narrowing)**: For read filters naming `authors`, `OutboxRouter` MUST select from each author's write relays (NIP-65 `r` tags with no marker or `"write"`, excluding `"read"`-only), compute overlap-minimizing intersections selecting at most 2 relays per author, and narrow each relay's `authors` filter to the pubkeys it serves.
  - Verbatim quotes:
    > "yes, almost, it's not \"send each relay that filter\"; if a user has 500 relays we don't send the REQ of that user to 500 relays -- we need to compute intersections that allow us to find the least number of relays that serve these queries, ideally with 2-overlapping relay per author"
    *(2026-08-19 11:53 UTC, `digdig` `10794/transcript^35`, `docs/specs/routing.md` L223)*
    > "from the intersections it calculates the most efficient way of choosing what queries to send where, ideally having two relays per pubkey"
    *(2026-09-10 11:01 UTC, `digdig` `1184/transcript^66`, `docs/specs/routing.md` L487)*

- **FR-003 (`#p`-only read routing to tagged pubkeys' read relays)**: For read filters without `authors` that name pubkeys in `#p`, `OutboxRouter` MUST route to those tagged pubkeys' read relays (NIP-65 `r` tags with no marker or `"read"`, excluding `"write"`-only), using the same 2-relay-per-pubkey selection and narrowing `#p` per relay.
  - Verbatim quote:
    > "yes, the filter gap on outbox is real and should be addressed"
    *(2026-09-24 08:17 UTC, `digdig` `140/transcript^830`, `docs/specs/routing.md` L644)*

- **FR-004 (Publication routing: author write relays, `author_max_write_relays`, and 2-relay-per-recipient read selection)**: For publications, `OutboxRouter` MUST route to all of the author's write relays by default, or cap them to `author_max_write_relays` when set via `set_author_max_write_relays(Option<usize>)` (without capping reads), and MUST select at most 2 read relays per `p`-tagged recipient using overlap minimization across recipients.
  - Verbatim quotes:
    > "1. what happens if one of the tagged pubkeysh as 1000 relays in their inbox relay list? will we try to write to all of them? we shouldn't -> we should select max 2 ... we certainly shouldn't just publish to ALL the relays a 10002 event instructs us to because then we would make NMP apps very easily DoSed."
    *(2026-08-11 18:07 UTC, `digdig` `17539/transcript^4554`, `docs/specs/routing.md` L109)*
    > "5. configurable, but we default to all author's write relays. the outbox router should take somethine like an optional author_max_write_relays: x. When set we choose that number of relays from the author's write relay candidates."
    *(2026-10-14 09:44 UTC, `digdig` `2716/transcript^3178`, `docs/specs/routing.md` L708)*

- **FR-005 (Indexers receive `kind:0`, `kind:3`, and `kind:1xxxx` publications — not reads of those kinds)**: `OutboxRouter` MUST include all configured indexers when routing publications of kinds `0`, `3`, and `10000..=19999` (and NOT for ordinary kinds such as `1`), while reads of kinds `0`, `3`, and `10000..=19999` MUST route through normal author write relays rather than indexers.
  - Verbatim quotes:
    > "indexers: always publish kind:0, kind:3, kind:1xxxx events in them"
    *(2026-08-17 21:28 UTC, `digdig` `6937/transcript^88`, `docs/specs/routing.md` L175)*
    > "all write goes to write relays, 0,3,1xxxx events ALSO go to indexer relays"
    *(2026-05-19 12:25 UTC, `digdig` `8210/transcript^4`)*
    > "no, it's ok to read the 1xxxx for now from the normal relays; I want to see a fava repl showcase showing this; can we have that?"
    *(2026-11-06 14:23 UTC, Claude archive `9417d933` line 1360, `docs/EXPLICIT_REQUIREMENTS.md` L5271)*

- **FR-006 (Staged/incremental destination delivery without blocking on slow lookups)**: On both reads and publications, `OutboxRouter` MUST immediately return destinations for pubkeys already known while slower indexer lookups for other pubkeys remain pending (`finished: false`), and MUST wake open routes via `RouterWork::changes()` so routes grow as late `kind:10002` events arrive.
  - Verbatim quotes:
    > "not sure if it's captured, but routing results can come at different stages"
    *(2026-09-03 21:31 UTC, `digdig` `1153/transcript^616`, `docs/specs/routing.md` L293)*
    > "routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion -- both for read/writes ... Just because receiving the 10002 of bob is slow doesn't mean we need to hold up the publishing to my write relays or the selected alice's read relays"
    *(2026-10-06 10:02 UTC, `digdig` `5/transcript^2532`, `docs/specs/routing.md` L673–677)*
    > "route only grows, yes, that's fine."
    *(2026-09-10 11:26 UTC, `digdig` `794/transcript^995`, `docs/specs/routing.md` L516)*

- **FR-007 (Indexer `EOSE` completion and bounded LRU memory of found and empty results)**: Once every configured indexer sends `EOSE` without a `kind:10002` for a pubkey, `OutboxRouter` MUST conclude that pubkey has no list (`finished: true`) and MUST cache both resolved lists and known-empty results in its bounded in-memory LRU (1,000 entries) so later routes do not re-query indexers for already-resolved pubkeys.
  - Verbatim quotes:
    > "an outbox can end too ... \"do we have a 10002 for these three users\" is very knowable: the moment we receive EOSE from the indexer relays we use we know, one way or another, whether we have a 10002 or not."
    *(2026-07-28 21:00 & 21:03 UTC, `digdig` `11308/transcript^43`, `^44`, `docs/specs/routing.md` L62–69)*
    > "LRU 1000 entries"
    *(2026-09-10 11:45 UTC, `digdig` `794/transcript^1068`, `docs/specs/routing.md` L526)*
    > "to be clear, outbox lookup memory should be an LRU map of pubkey<>relays, where a pubkey that EOSEs with no result gets an empty array or something like that indicating the known empty value -- ie. we don't just record the \"we know there's nothing for this pubkey\", we record all results so we don't need to constantly retrieve 10002, not even from the cache, when we've already loaded a result for that pubkey."
    *(2026-09-13 21:13 UTC, `digdig` `794/transcript^10619`, `docs/specs/routing.md` L582)*

- **FR-008 (Runtime indexer configuration via `relays()`, `add`, `remove`, `set`)**: `OutboxRouter` MUST expose its live indexers via `relays() -> Live<BTreeSet<RelayUrl>>` across shared `Clone` handles and support runtime `add(relay)`, `remove(&relay)`, and `set(relays)`. With no indexers, unknown pubkeys stay pending until an indexer is added; `add` queries pending pubkeys on the new indexer and wakes open routes; `remove` ends the removed indexer's pending searches, concludes pubkeys answered by all remaining indexers, and excludes it from later `kind:0`/`3`/`1xxxx` publications while leaving open routes grow-only; `set` replaces the indexer set.
  - Verbatim quotes:
    > "why not simply make it outbox.add(<relay>) so the repl could create the fava instance with the routers installed and empty, so I could add them like that?"
    *(2026-10-28 09:19 UTC, `digdig` `48790/transcript^537`, `docs/specs/routing.md` L716)*
    > "the other routers should allow for runtime configuration too; do they?"
    > "set means replace, right?"
    *(2026-11-03 09:53 & 09:58 UTC, `digdig` `48994/transcript^1219`, `^1260`, `docs/specs/routing.md` L740)*

### Key Entities

- **`OutboxRouter`**: `Clone` handle sharing one indexer set (`Value<BTreeSet<RelayUrl>>`), optional `author_max_write_relays`, bounded `LruCache<PublicKey, Entry>` (capacity 1,000), and change notifier. Built via `OutboxRouter::builder(indexers).author_max_write_relays(...).build() -> PreparedRouter` (and `OutboxRouterBuilder` under UniFFI) and retrieved via `Fava::router::<OutboxRouter>()`.
- **`RelayList`**: Parsed NIP-65 `kind:10002` `read` and `write` relay lists tied to the selected event's `EventId`.
- **`Lookup`**: Shared per-unknown-set indexer query handle holding one unrouted `.only_on_relays([indexer])` subscription per configured indexer and tracking which indexers have answered.
- **`OutboxWork`**: Per-route `RouterWork` retaining active `Lookup` handles and cumulative per-filter relay picks (`picked`).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-router-outbox` or encoded in its BDD suite:

- **Local/private relay address filtering (`127.0.0.1`, `localhost`, `192.168.x.x`, relay provenance tracking)**: Floated on 2026-07-12 and 2026-08-12, called YAGNI on 2026-08-12, and explicitly declined on 2026-09-24 (`140/transcript^830`: *"I don't want to filter out 127.0.0.1 relays -- at least not now"*).
- **`kind:10006` relay blacklist filtering inside `fava-router-outbox`**: Explicitly placed at the connection gate rather than inside outbox resolution on 2026-08-11 (`17539/transcript^4554`: *"not even because the resolve_outbox should know about blacklisted relays, but whatever actually round robins publishing to relays could receive from the 'connect to this relay' code ... and we gate there"*).
- **Router-only query plumbing (`RouterQueries`, `Lookups` trait, or direct `fava-events` access)**: Explicitly rejected on 2026-08-23 (`1665/transcript^293`), 2026-09-10 (`1184/transcript^95`, `docs/specs/routing.md` L538–548), and 2026-09-14 (`164/transcript^3001`, `^3752`).
- **Generic event-replacement winner selection inside `fava-router-outbox`**: Explicitly rejected on 2026-10-06 (`5/transcript^1808`, `docs/specs/routing.md` L667: *"yes, outbox router shouldn't be doing that check ... outbox router is just consuming that data"*).
- **Reading `kind:0`, `kind:3`, or `kind:10000..=19999` from indexers**: Explicitly kept on normal relays on 2026-11-06 (`9417d933` line 1360, `docs/EXPLICIT_REQUIREMENTS.md` L5271).
- **Re-exporting `fava::OutboxRouter` or `fava::routers::OutboxRouter`**: Parked on 2026-11-03 (`48994/transcript^1410`, `^1429`: chose option `b`, direct import from `fava-router-outbox`) to avoid a `fava` <-> `fava-router-outbox` dependency cycle.
- **Live relay scoring / preferring already-connected write relays / swapping unreachable recipient relays**: Explicitly deferred (`794/transcript^995`, `2716/transcript^3178`, `docs/specs/routing.md` A24).
- **NIP-19 / parent-event `e`-tag reply hints**: Owned by `fava-router-hints` (Plan `007`), not `fava-router-outbox` (`docs/specs/routing.md` A26).

---

## Flagged Gaps & Underdefined / Agent-Chosen Details *(Not in BDD)*

The following verified bugs (tracked in Plan `006-outbox-router-correctness`) and agent-chosen details are intentionally excluded from the BDD suite so BDD does NOT lock in buggy current behavior:

1. **Gap — Strong `Fava` <-> `OutboxRouter` `Arc` cycle (`Plan 006`, FR-001/FR-002)**:
   - *Current code*: `OutboxRouter::Shared` holds a strong `Fava` clone (`crates/routers/outbox/src/lib.rs:248`), creating a closed reference cycle `Fava -> Inner -> FavaRouting -> Routers -> OutboxRouter -> Shared -> Fava` that leaks `FavaEvents` / `EventStore` threads and held `run_held` tasks when `Fava` drops.
   - *Planned fix*: `Fava::downgrade() -> WeakFava` stored inside `OutboxRouter::Shared`.
2. **Gap — List and high-fan-out `p`-tag inbox storms & NIP-22 `"P"` (`Plan 006`, FR-003/FR-004, owned by `fava-routing`)**:
   - *Current code*: `fava_routing::recipients(event)` returns all lowercase `p` tags regardless of kind or count, violating Pablo's `11277/transcript^2` and `11725/transcript^27`–`^28` rulings (`kind:3`, `kind:10000..=19999`, and `>10` `p` tags must not fan out to recipients' inbox relays), and omits uppercase `"P"` on nested NIP-22 `kind:1111` comments.
   - *BDD stance*: Publication indexer scenarios use `kind:0`/`3`/`10002` events without `p` tags so Plan `006`'s fix does not break BDD.
3. **Gap — Cold-start indexer `REQ`s fire before local cache backfill (`Plan 006`, FR-005)**:
   - *Current code*: `OutboxRouter::open_for` (`crates/routers/outbox/src/lib.rs:184-211`) opens indexer network subscriptions *before* draining synchronous local cache backfill, firing redundant indexer `REQ`s even when `kind:10002` is already in `EventStore` (contravening `docs/specs/routing.md` A15) while holding the `entries` lock across `.start()`.
   - *BDD stance*: BDD verifies LRU reuse across subsequent routes without asserting cold-start `EventStore` backfill behavior yet.
4. **Gap — LRU eviction can strand active routes (`Plan 006`, FR-006)**:
   - *Current code*: `evict_unused` (`crates/routers/outbox/src/lib.rs:259-272`) guards only on `entry.lookup.strong_count() == 0`; once an earlier route's `Lookup` drops, a cached entry can be evicted out from under a live route, stranding `finished == false`.
   - *Planned fix*: Per-entry `active_routes` pin count held by `OutboxWork` (`RoutePins`).
5. **Gap — Live `kind:10002` replacement ignored on open routes (`Plan 006`, FR-007)**:
   - *Current code*: `pick_relays` (`crates/routers/outbox/src/lib.rs:655-660`) counts retired relays still sitting in `picked` against `RELAYS_PER_AUTHOR`, so replacing `[r1, r2]` with `[r3, r4]` while a route is open never adds `r3`/`r4`.
   - *Planned fix*: Count only relays still present in the author's current candidate list.
6. **Gap — Duplicate `r` tags consume `author_max_write_relays` slots (`Plan 006`, FR-008)**:
   - *Current code*: `RelayList::parse` (`crates/routers/outbox/src/lib.rs:698-705`) pushes duplicate `r` tags (including normalized URL variants) without deduplication before `writes()` truncates to `author_max_write_relays`.
   - *BDD stance*: `author_max_write_relays` scenarios use distinct relay URLs.
7. **Gap — Indexer `CLOSED` permanently poisons LRU with `State::NoList` (`Plan 006`, FR-009)**:
   - *Current code*: `on_closed` calls the same `answered()` path as `on_eose` (`crates/routers/outbox/src/lib.rs:358-359`), permanently caching `State::NoList` on transient `CLOSED` (contravening `docs/specs/routing.md` A15/A27).
   - *BDD stance*: BDD tests only indexer `EOSE` (and `remove`), never `CLOSED`.
8. **Gap — Broken `#p`-only read handoff (`covers` empty) and unnarrowed limited filters (`Plan 006`, FR-010/FR-011)**:
   - *Current code*: `OutboxWork::routes` emits empty `covers` for `#p` reads (`crates/routers/outbox/src/lib.rs:531-533`) and `narrow` skips narrowing whenever `filter.limit.is_some()` (`:634`).
   - *BDD stance*: `#p` read scenarios assert selected relays and narrowed `#p` filters without asserting `covers.is_empty()`, and read scenarios omit `.limit(...)`.
9. **Agent-chosen tie-breaking and empty-indexer behavior (`docs/specs/routing.md` A13, A27, A29)**:
   - Lexicographic relay URL tie-breaking inside `pick_relays` and keeping `finished == false` forever when `OutboxRouter::builder([]).build()` has zero indexers are agent-chosen details documented in `docs/specs/routing.md`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-008`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/routers/outbox/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios lock in Plan `006` bugs (`CLOSED` caching `NoList`, `limit.is_some()` non-narrowing, empty `#p` `covers`, `kind:3`/`1xxxx` `p`-tag fan-out, cold-start indexer firing, or retired-relay overcounting) or out-of-crate responsibilities.
- **SC-003**: `fava-router-outbox` requires zero new dependencies in `Cargo.toml` and zero changes to `src/`, `Cargo.lock`, or `MODULE.bazel.lock`.
- **SC-004**: `cargo test -p fava-router-outbox --test bdd`, `rustfmt --edition 2024 --check crates/routers/outbox/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-router-outbox --test bdd -- -D warnings` pass cleanly.
