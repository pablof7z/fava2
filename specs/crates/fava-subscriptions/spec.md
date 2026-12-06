# Feature Specification: `fava-subscriptions`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-subscriptions`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, cross-checked with `docs/specs/subscriptions.md`, `docs/specs/scope.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-subscriptions` owns routing and per-relay demand for live filters. It translates a subscription's live `FilterSnapshot` list and resolved `Scope` into per-relay `fava-relay::Req` demands, reports per-relay progress and conversation hooks, manages explicit and drop teardown, and narrows replaceable-event requests using an in-memory recent-check cache.

- **Owns**:
  - Consulting `fava-routing` for read routes when `Scope::uses_routers()` holds and streaming newly discovered destinations into per-relay `Req` demands without waiting for slower routes.
  - Honoring `Scope` relay modes: `use_relays(false)` (zero relay work, zero router calls), additive `on_relays` (full filters on explicit relays plus routed destinations), and exclusive `only_on_relays` (`Scope::with_exclusive_relays`, asking only those relays and skipping routers), extracting only relay settings and acting account (`Option<PublicKey>`) so `fava-subscriptions` never retains any `Arc<dyn Signer>` and forwards only `ReqOptions::with_account(account)` to `fava-relay`.
  - Refiltering held relay `Req`s when live filters change and releasing all relay demand when filters become empty.
  - Exposing per-relay `RelayRequest` (`relay`, `filters`, `progress`) and conversation hooks (`on_event_seen`, `on_eose`, `on_closed`, `on_skipped`).
  - Explicit `RelayRequests::close()` teardown (while handles remain held), drop teardown when the last holder drops, per-relay `close_on_eose`, and `groupable(false)` unshared wire `REQ`s.
  - In-memory recent relay checks (`accepted_staleness`, configurable LRU capacity defaulting to 100,000, keyed per `(relay, kind, author)` / `(relay, kind, author, d)` for replaceable kinds and addressable kinds with `#d`, never splitting filters).
- **Does NOT own**:
  - Event storage, caching, deduplication, replacement, NIP-09 deletion, NIP-40 expiry, or event-change multiplexing (`fava-events` and `fava-event-store`).
  - App-facing filtered event sets, backfill limits, live event delivery, or `stop()` observation teardown (`fava-observations` and `fava`, where `Subscription::stop()` ends both `RelayRequests` and the `Observation`).
  - Network transport, WebSocket lifecycle, wire `REQ`/`CLOSE` framing, `REQ` sharing/refcounting, reconnects, or NIP-42 AUTH (`fava-relay` and `fava-relay-pools`).
  - Operation builder ergonomics (`SubscribeBuilder`, `.start()`, `.on_relays()`, `.only_on_relays()`) or nested `LiveQuery` scoping (`fava` and `fava-scope`).
  - Feed pagination or multi-subscription aggregation (`fava-feed`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-13 09:50 | `digdig` `17669/transcript^541` | `nmp` | Questioned `AcquisitionEvidence`; later banned `*Evidence` everywhere (2026-08-23, 2026-08-26). |
| 2026-08-19 19:10 | Pi `01a0198b` (`docs/specs/subscriptions.md` L164) | `nmp` | No automatic history backfill or automatic negentropy behind a read. |
| 2026-09-07 08:34 | `digdig` `1165/transcript^297` | `fava-new` | Rejected `Loading`/`Ready`/`Incomplete` aggregate states; report per-relay outcomes (EOSE, connecting/pending, rejected `CLOSED` reason). |
| 2026-09-09 19:37–20:33 | `digdig` `986/transcript^983`, `^1280` | `fava-new` | Routes stream in incrementally; start each relay's `REQ` as its route arrives without waiting for other pubkeys. |
| 2026-09-10 18:52 | `digdig` `794/transcript^2969` | `fava-new` | Rejected `RelayReadPhase` (`Connecting`/`Writing`/`Ended`); a REQ is pending or active/closed, and EOSE is a flag. |
| 2026-09-10 21:02–21:09 | Claude `d79e31a4` (`docs/specs/subscriptions.md` L504–519) | `fava-new` | Changing live filters re-routes and updates relay demand, closing REQs no longer needed. |
| 2026-09-14 15:23 & 19:09 | `digdig` `1187/transcript^148`, `^243` | `fava-new` | App inspects per-relay status (EOSE, waiting to come online, closed) and the narrowed filter sent to each relay; routes stream per-relay filters into demands. |
| 2026-09-15 10:54 | `digdig` `1190/transcript^108` | `fava-new` | `fava-subscriptions` owns no network machinery; rejected `NetworkPolicy`; scope simply enables/disables relay work (`use_relays(false)` passively observes without REQs). |
| 2026-09-17 10:09–15:01 | `digdig` `1049/transcript^792`, `^930`; `1193/transcript` | `fava-new` | `use_relays: false` creates zero REQ demands; dropped live-changing relay lists (relays are fixed per subscription). |
| 2026-10-07 08:30 | `digdig` `5/transcript^4044`, `^4051` | `fava-new` | `on_relays` is additive to routers; `exclusive_relays` skips routers and wins over `on_relays`. |
| 2026-10-17 11:26–12:43 | `digdig` `48277/transcript^306`, `^370` | `fava-new` | Split crate ownership: `fava-subscriptions` owns routing and per-relay demand; `fava-observations` owns observation tracking and event changes. |
| 2026-10-28 12:58–13:00 | `digdig` `48804/transcript^164`, `^179` | `fava-new` | Added explicit `close()` (release relay REQs while still held; local observation continues) and `stop()` (end both relay REQs and observation, owned by `fava`). |
| 2026-10-28 | Claude `db811207` (`docs/specs/scope.md` L796) | `fava-new` | `exclusive_relays` clears `on_relays`; dropped mixed read-admission support as YAGNI. |
| 2026-10-28–29 | `digdig` `48860/transcript^9`, `^81`, `^98`, `^115`, `^124`, `^180` | `fava-new` | Added `accepted_staleness` per-subscription option (off `Scope`): keyed per `(relay, kind, author)` (and `#d` for addressable), replaceable-only, no filter splitting, in-memory configurable LRU defaulting to 100k, recorded on close after EOSE. |
| 2026-11-02 | `digdig` `48909/transcript^1114`, `^1140`, `^1268`, `^1357`; `docs/EXPLICIT_REQUIREMENTS.md` L2275 | `fava-new` | Rejected single rolled-up `eose()`; per-relay hooks (`on_event_seen`, `on_eose`, `on_closed`, `on_skipped`) on the event worker; `groupable(false)` opts out of sharing wire `REQ`s. |
| 2026-11-06–07 | `digdig` `50734/transcript^11`, `^201`, `^476`, `^627` | `fava-new` | Added per-relay `close_on_eose`: each relay's request closes at its own `EOSE` without waiting for slower relays or closing a wire `REQ` shared with a live subscription. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-subscriptions/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Route live filters to relays under `Scope` rules (Priority: P1)

A caller subscribes a live filter set under a `Scope` and gets per-relay `RelayRequest` handles reflecting incremental routing, `use_relays(false)` cache-only mode, additive `on_relays`, exclusive `only_on_relays` (`with_exclusive_relays`), and live filter updates.

**Why this priority**: Translating live filters and `Scope` relay settings into per-relay `Req` demands via `fava-routing` is the primary responsibility of `fava-subscriptions`.

**Independent Test**: Open subscriptions against a `FavaRouting` instance and a `MockTransport` relay factory with streaming routes, `use_relays(false)`, `on_relays`, `with_exclusive_relays`, and live filter changes, inspecting `requests()` and the wire `REQ`/`CLOSE` traffic.

**Acceptance Scenarios** (`crates/fava-subscriptions/tests/features/routing_and_scope.feature`):

1. **Given** a streaming router that initially maps `alice` to `r1` while `bob` is still unresolved, **When** a subscription opens for kind `0` authors `alice` and `bob`, **Then** `r1` is immediately asked for kind `0` author `alice` without waiting for `bob`; **When** the router later maps `bob` to `r2`, **Then** `r2` is asked for kind `0` author `bob` alongside `r1`. *(Maps to `FR-001`)*
2. **Given** a router that maps `alice` to `r1` and a scope with `use_relays(false)`, **When** a subscription opens for kind `1`, **Then** zero relay requests are opened, the relay factory is never called, and the router is never consulted. *(Maps to `FR-002`)*
3. **Given** a router that maps `alice` to `r2` and `bob` to `r1`, **When** a subscription opens for kind `0` authors `alice` and `bob` with additive `on_relays` containing `r1`, **Then** `r1` is asked for the full filter (and routed filters on `r1`) while `r2` is asked for the routed filter for `alice`. *(Maps to `FR-003`)*
4. **Given** a router that maps `alice` to `r3`, **When** a subscription opens with `on_relays` containing `r1` followed by exclusive `only_on_relays` containing `r2`, **Then** only `r2` is asked, `r1` and `r3` are not asked, and the router is never consulted; and with an empty exclusive relay set, zero relays are asked and the router is never consulted. *(Maps to `FR-003`)*
5. **Given** an active subscription on exclusive relay `r1` for kind `1`, **When** its live filters change to kind `0`, **Then** `r1`'s held request updates to kind `0`; **When** its live filters become empty, **Then** all relay demand is released and `r1` receives a wire `CLOSE`. *(Maps to `FR-004`)*

---

### User Story 2 - Per-relay progress, conversation hooks, teardown, `close_on_eose`, and `groupable(false)` (Priority: P1)

A caller observes each relay's raw progress and conversation hooks (`on_event_seen`, `on_eose`, `on_closed`), explicitly tears down relay demand via `close()` (even while handles remain held) or via dropping all handles, releases relays individually on `EOSE` with `close_on_eose`, and opts out of wire `REQ` grouping with `groupable(false)`.

**Why this priority**: Per-relay transparency (without aggregate status labels) and deterministic request lifecycle control are required by every app, router, and feed consumer.

**Independent Test**: Connect subscriptions to answering, silent, and refusing mock relays; verify hook delivery order and progress state, wire `CLOSE` on `close()` / drop / per-relay `EOSE`, shared wire `REQ` survival with a live holder, and distinct wire `REQ`s under `groupable(false)`.

**Acceptance Scenarios** (`crates/fava-subscriptions/tests/features/lifecycle_and_hooks.feature`):

1. **Given** relay `r1` holding a kind `1` note by `alice` and relay `r2` refusing requests, **When** a subscription with conversation hooks opens on exclusive relays `r1` and `r2`, **Then** `r1` reports `on_event_seen` for that note followed by `on_eose` and reaches `eose = true`, while `r2` reports `on_closed` with its rejection message and `Closed` progress. *(Maps to `FR-005`)*
2. **Given** an open subscription on exclusive relay `r1` for kind `1` while the caller keeps `requests()` and a `RelayRequest` handle alive, **When** `close()` is called, **Then** `r1` receives a wire `CLOSE`, `requests()` becomes empty and closes, subsequent live filter changes open no new request, and calling `close()` again is a no-op. *(Maps to `FR-006`)*
3. **Given** an open subscription on exclusive relay `r1` for kind `1`, **When** the subscription handle and its `requests()` handle are dropped, **Then** `r1` receives a wire `CLOSE`. *(Maps to `FR-006`)*
4. **Given** silent relays `r1`, `r2`, and `r3`, a live subscription on `r1`, and a `close_on_eose` subscription on `r1`, `r2`, and `r3` for kind `1`, **When** `r1` sends `EOSE`, **Then** the `close_on_eose` subscription hears `on_eose` for `r1` and drops `r1` while keeping `r2` and `r3`, and `r1`'s shared wire `REQ` stays open for the live subscription; **When** `r3` sends `EOSE`, **Then** `r3` receives a wire `CLOSE` immediately without waiting for `r2`. *(Maps to `FR-007`)*
5. **Given** an existing groupable subscription on `r1` for kind `1`, **When** a second groupable subscription opens for kind `1` on `r1`, **Then** only one wire `REQ` is written to `r1`; **When** a `groupable(false)` subscription opens for kind `1` on `r1`, **Then** a second distinct wire `REQ` is written to `r1`. *(Maps to `FR-008`)*

---

### User Story 3 - Reuse recent relay checks with `accepted_staleness` (Priority: P2)

A caller avoids redundant relay `REQ`s for replaceable and `#d`-addressed events by specifying `accepted_staleness`, skipping relays whose addresses were recently checked through `EOSE`, narrowing partially covered filters per relay, keeping non-replaceable or mixed filters whole, and bounding check memory with a configurable LRU capacity.

**Why this priority**: Reusing recent checks prevents repeated profile/list queries across views while preserving per-relay accuracy and keeping the check cache simple and bounded in memory.

**Independent Test**: With paused Tokio time, run subscriptions to `EOSE` and close them to record checks (and close before `EOSE` to prove nothing is recorded), advance time across staleness windows, verify Pablo's `r1`/`r2`/`r3` narrowing example, `on_skipped`, no-splitting on mixed/non-replaceable/untagged-addressable filters, `#d` addressable keying, and LRU eviction.

**Acceptance Scenarios** (`crates/fava-subscriptions/tests/features/recent_checks.feature`):

1. **Given** a router placing `alice` on `r1`, `bob` on `r1` and `r2`, and `carol` on `r1` and `r3`, where `carol` was checked through `EOSE` on `r1` and `r3` 1 day ago and `alice` on `r1` 10 seconds ago while `bob` was never checked, **When** a subscription opens for kind `0` authors `alice`, `bob`, and `carol` with `accepted_staleness` of 3600 seconds, **Then** `r1` is asked for `bob` and `carol`, `r2` for `bob`, and `r3` for `carol`; whereas without `accepted_staleness`, `r1` is asked for `alice`, `bob`, and `carol`. *(Maps to `FR-009`)*
2. **Given** exclusive relay `r1` and kind `0` author `alice`, **When** a subscription closes before `EOSE`, **Then** a follow-up with `accepted_staleness` of 3600 seconds still asks `r1` and does not fire `on_skipped`; **When** a subscription reaches `EOSE` and closes, **Then** a follow-up with `accepted_staleness` of 3600 seconds opens zero requests and fires `on_skipped` for `r1`; **When** 3601 seconds elapse, **Then** a follow-up asks `r1` again. *(Maps to `FR-009`)*
3. **Given** `alice` was recently checked on `r1` for kind `0` and kind `30023` `#d="post-1"`, **When** subscriptions with `accepted_staleness` of 3600 seconds open for mixed kinds `[0, 1]` author `alice`, regular kind `1` author `alice`, and addressable kind `30023` author `alice` without `#d`, **Then** every one of those filters is sent whole to `r1` without splitting. *(Maps to `FR-010`)*
4. **Given** `FavaSubscriptions` configured with recent-check LRU capacity `2`, **When** `alice`, `bob`, and `carol` are each checked through `EOSE` on `r1` in order for kind `0`, and `alice` is checked on `r1` for addressable kind `30023` with `#d="post-1"`, **Then** a follow-up for kind `30023` `#d="post-1"` skips `r1` while `#d="post-2"` asks `r1`, and evicted `alice` kind `0` is asked again while recently retained entries are skipped. *(Maps to `FR-009`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Streaming route-driven relay demand with per-relay narrowed filters)**: `fava-subscriptions` MUST consult `fava-routing` for active filters when routing is enabled, place per-relay `Req` demands incrementally as destinations stream in without waiting for slower routes, and expose each relay's connection, narrowed filters, and progress via `requests()`.
  - Verbatim quotes:
    > "fava-subscriptions -> receives observations that place should place demands on relays, uses routing to gather routes, manages adding/removing subscription demands on a per-relay basis."
    *(2026-10-17 11:26 UTC, `digdig` `48277/transcript^306`)*
    > "routes are streamed in. we might start with 0 routes for alice and bob, when a hit comes in for a pubkey, we consider that result in the query."
    *(2026-09-09 19:37 UTC, `digdig` `986/transcript^983`)*
    > "if fava-subscriptions were architected properly with the fucking resource demand thing it would say something like 'I need to execute this filter -- what relays do I need?' and the answer should STREAM such that the subscription thing should discover relays with the appropriate filter such that the subscription starts sending the relay.req(<rewritten-filter-for-this-relay>)"
    *(2026-09-14 19:09 UTC, `digdig` `1187/transcript^243`)*
    > "fava-subscriptions should also not have any network machinery; it only places a demand to receive routing, as routes come in with the per-route filter, they are placed as demands on each relay."
    *(2026-09-15 10:54 UTC, `digdig` `1190/transcript^108`)*

- **FR-002 (Cache-only / passive mode via `use_relays(false)`)**: When `Scope::uses_relays()` is `false`, `fava-subscriptions` MUST open zero relay requests, consult zero routers, and never invoke the relay factory.
  - Verbatim quotes:
    > "I told a fucking agent that an app should be able to say 'don't register any REQs on relays, just passively observe what comes in' and a fucking agent rube goldberg-machined it that simple thing into a 'NetworkPolicy'"
    *(2026-09-15 10:54 UTC, `digdig` `1190/transcript^108`)*
    > "fava.scoped({ sources: { exclusive_relays: [relay1, relay2], relays: false, cache: false } }.subscribe(....) -> receive events without creating any REQ demands on any relay"
    *(2026-09-17 10:09 UTC, `digdig` `1049/transcript^792`)*
    > "what fava.watch provides should be directly equivalent to fava.subscribe() when the scope says to not create any relay demands."
    *(2026-09-15 07:36 UTC, Pi `01a09ed6`, `docs/specs/subscriptions.md` L671)*

- **FR-003 (Additive `on_relays` and exclusive `only_on_relays` / `with_exclusive_relays`)**: `Scope::with_on_relays` MUST send the subscription's full filters to those relays in addition to whatever `fava-routing` returns (deduplicating per relay). `Scope::with_exclusive_relays` (surfaced as `only_on_relays`) MUST clear `on_relays`, suppress all router queries, and ask only the exclusive relay set (opening nothing when empty).
  - Verbatim quotes:
    > "Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means \"no routing\". So on_relays means \"do the thing on these relays + whatever the routers say\" and exclusive_relays means \"do the thing on these relays and don't even query the routers\"."
    *(2026-10-07 08:30 UTC, `digdig` `5/transcript^4044`, confirmed `^4051`: "Exclusive relays win; remove the rejection (Recommended)")*
    > "yes, exclusive_relays should clear on_relays, the \"only ask relays A, B, C but also accept events from relays A, B, C, D\" is YAGNI, we can drop that support"
    *(2026-10-28, Claude `db811207`, `docs/specs/scope.md` L796)*
    > "fava.subscribe(...).use_cache(false).on_relays([relay1,relay2]).start() / fava.publish(...).only_on_relays([relay1])"
    *(2026-11-02, `docs/specs/scope.md` L853–855)*

- **FR-004 (Live filter changes refilter held requests and empty filters release demand)**: Changing the live `FilterSnapshot` list MUST re-route (when routers are enabled) and update held relay requests to the new filters; when no sendable filters remain, all relay demand MUST be released.
  - Verbatim quotes:
    > "if I follow someone new the subscription for reactions does not get resubscribed automatically?"
    > "that sounds good, /opsx:propose"
    *(2026-09-10 21:02 & 21:09 UTC, Claude `d79e31a4`, `docs/specs/subscriptions.md` L510–519 — agreeing that a changed request gets a fresh route and REQs it no longer needs are closed)*
    > "ok, I guess that's good -- so.... now what?"
    *(2026-09-06 21:24 UTC, Pi `01a07702`, `docs/specs/subscriptions.md` L327–331 — agreeing that empty live authors match nothing, never an unrestricted query)*

- **FR-005 (Per-relay progress and conversation hooks without interpreted aggregate states)**: Each relay request MUST expose its `Relay`, narrowed `filters`, and `ReqProgress` (`Pending`/`Active`/`Closed(message)` plus `eose` flag), and invoke per-relay conversation hooks (`on_event_seen` with verified event and relay URL, `on_eose` with relay URL, `on_closed` with relay URL and rejection message, `on_skipped` with relay URL) with no rolled-up `Loading`/`Ready`/`Incomplete` wrapper or single `eose()`.
  - Verbatim quotes:
    > "I really dislike the Loading/Ready/Incomplete states; we should just report outcomes, not interpret them / label them. ... most of the time just saying \"this query resulted has EOSEd in these relays, and we're still trying to connect to relay x, y and z and relay a, b and c rejected the REQ with ....\" is more than enough."
    *(2026-09-07 08:34 UTC, `digdig` `1165/transcript^297`)*
    > "What I want to be able to do is to say \"this subscription that I wanted to execute, on what relays did it run, on whast status is it on the different relays (i.e. in some relays it might be in EOSE, on some relays it might be waiting for the relay to come online, etc)\""
    *(2026-09-14 15:23 UTC, `digdig` `1187/transcript^148`)*
    > "eose() stuck at Waiting is NOT acceptable -- I'm more and more inclined to think that a single eose() is not justified, as it masks things that shouldn't be masked"
    *(2026-11-02, `digdig` `48909/transcript^1114`)*
    > "1. on_closed -> yes / 2. no, that's a hack. Maybe on_skipped?"
    > "worker; on_skipped can repeat; send it to review"
    *(2026-11-02, `digdig` `48909/transcript^1140`, `^1268`)*
    > "don't call it on_frame -- call it on_event_seen() which provides the event id and the relay it was seen on"
    > "if on_event_seen won't be called until fava-events has processed the event anyway (i.e. we've verified it) we can call the on_event_seen afterwards"
    *(2026-11-02, `docs/EXPLICIT_REQUIREMENTS.md` L2275, `docs/specs/subscriptions.md` L891)*

- **FR-006 (Explicit `close()` and drop teardown)**: `RelayRequests::close()` MUST immediately release every held `Req`, abort the refilter task so later filter changes open nothing, suppress queued hooks, empty and close `requests()`, and be idempotent even while clones of `RelayRequests` or `requests()` remain in memory. Dropping the last holder of `RelayRequests` and every derived `requests()` value MUST release all relay demand identically. *(In `fava`, `Subscription::close()` calls `RelayRequests::close()` while leaving the local observation open, and `Subscription::stop()` ends both.)*
  - Verbatim quotes:
    > "I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory"
    > "I think we should have a close() for option a and a stop() for option b"
    *(2026-10-28 12:58 & 13:00 UTC, `digdig` `48804/transcript^164`, `^179`)*

- **FR-007 (Per-relay `close_on_eose`)**: When `SubscribeInput::close_on_eose` is `true`, each relay's `Req` MUST be released as soon as that relay sends `EOSE` (after running `on_eose`), independently per relay without waiting for slower relays and without sending wire `CLOSE` on a `REQ` still shared with another live subscription.
  - Verbatim quotes:
    > "we need to be able to set fava.subscrbe(...).close_on_eose() which should close the subscription when a relay responds with EOSE (instad of keeping the subscription open). Ideally at the relay level so if the subscription is sent to 3 different relays, if relay1 EOSEs immediately and relay 3 takes more time, relay1 closes it without relay3 making relay1 wait."
    *(2026-11-06 14:03 UTC, `digdig` `50734/transcript^11`)*
    > "\"One important consequence of request sharing: if a live subscription still uses the same wire request, the one-shot subscription must release only its own hold. Sending CLOSE then would interrupt the live caller. With no other holder, relay1 receives CLOSE as soon as its EOSE is handled, independently of relay3.\" => yes, but this is already properly handled, right???"
    > "ok, fine"
    *(2026-11-06, `digdig` `50734/transcript^201`, `^627`)*

- **FR-008 (Request grouping opt-out via `groupable(false)`)**: Grouping equal requests onto shared wire `REQ`s MUST be the default (`groupable: true`); setting `groupable: false` MUST open a dedicated wire `REQ` on the relay instead of joining an existing one.
  - Verbatim quotes:
    > "fava-feed should proviade a \"don't group me with other subsciptions\" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never \"late-joining\""
    *(2026-11-02, `digdig` `48909/transcript^1357`)*

- **FR-009 (In-memory recent relay checks and `accepted_staleness` narrowing)**: Releasing or moving a `Req` that reached `EOSE` MUST record a check timestamp in an in-memory LRU cache (configurable capacity, default `100_000`) keyed on `(relay, kind, author)` for replaceable kinds and `(relay, kind, author, d)` for addressable kinds with `#d`; a `Req` released before `EOSE` MUST record nothing. Under `accepted_staleness: Some(d)` (kept off `Scope`), each relay's wanted filter MUST omit authors checked on that specific relay within `d`, firing `on_skipped` and opening no `Req` when nothing remains to ask, and asking again once the check ages past `d`.
  - Verbatim quotes:
    > "t+1: relay1 sends event1 and sends EOSE / t+5: sub1 is closed / t+5: cache marked event1 seen at t+5 (since any replaced event of event1 after EOSE and before we closed sub1 would have been sent to us) / t+10: sub2 = req kinds:0, authors:[alice] if last_check > 7 ... don't ask relay1 for a new one"
    *(2026-10-28 12:26 UTC, `digdig` `48860/transcript^9`)*
    > "fava.subscribe({ kinds:[0], authors:[alice,bob,carol] }, { accepted_staleness: 3600 }) / alice is on r1 / bob is on r1,r2 / carol is on r1,r3 / ... alice on r1: 10 seconds ago / bob on r1: never checked / bob on r2: never checked / carol on r1: 1 day ago / carol on r3: 1 day ago / so we'd send: / r1 req for bob,carol / r2 req for bob / r3 req for carol / I dont think this should go on a scope tbh"
    *(2026-10-28 13:38 UTC, `digdig` `48860/transcript^81`)*
    > "we obviously also need to key on the relay, right? so it wuld be r1:0:alice so a check on r1 10 seconds ago doesn't affect a check on r2"
    *(2026-10-29 12:22 UTC, `digdig` `48860/transcript^124`)*
    > "2. LRU configurable; 100k is a good default"
    *(2026-10-29, `digdig` `48860/transcript^180`)*

- **FR-010 (Replaceable-only recent checks and no filter splitting)**: Filters containing non-replaceable kinds (e.g., regular kind `1` or mixed `[0, 1]`) or addressable kinds without `#d` MUST NOT be split and MUST be sent whole even when `accepted_staleness` is set.
  - Verbatim quotes:
    > "3. I think we should only support replaceable events (so yes, the kind-7 example before wouldn't go), later adding a since: would be good, but let's focus on the replaceable events for now?"
    *(2026-10-29 12:15 UTC, `digdig` `48860/transcript^98`)*
    > "\"fava-subscriptions removes only the covered 0:x pairs and regroups the rest into filters.\" wdym?"
    > "yeah, I think that's fine"
    *(2026-10-29 12:18 & 12:22 UTC, `digdig` `48860/transcript^115`, `^124` — accepting no splitting; mixed filters are sent whole)*
    > "4. yeah"
    *(2026-10-29, `digdig` `48860/transcript^180` — confirming an addressable kind without `#d` records nothing)*

### Key Entities

- **`FavaSubscriptions`**: Cloneable owner holding `FavaRouting`, the `relay_for` factory callback, the event-worker `settled` callback, and the shared in-memory recent-check LRU (`DEFAULT_RECENT_CHECK_CAPACITY = 100_000`).
- **`SubscribeInput`**: Plain input struct carrying `filters: Live<Vec<FilterSnapshot>>`, `scope: Scope`, `accepted_staleness: Option<Duration>`, `groupable: bool`, `close_on_eose: bool`, and `hooks: Hooks`.
- **`RelayRequests`**: Handle keeping a subscription's routing, background refilter task, and per-relay `Req`s alive; exposes `requests() -> Live<Arc<[RelayRequest]>>` and `close()`.
- **`RelayRequest`**: One relay currently being asked: `relay: Relay`, `filters: Arc<[FilterSnapshot]>`, and `progress: Live<ReqProgress>`.
- **`Hooks`**: Per-relay conversation callbacks (`on_event_seen`, `on_eose`, `on_closed`, `on_skipped`), called with `&RelayRequests` and `&RelayUrl` on the event worker.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-subscriptions` or encoded in its BDD suite:

- **`Loading` / `Ready` / `Incomplete` aggregate wrappers and rolled-up `eose()`**: Rejected 2026-09-07 (`1165/transcript^297`) and 2026-11-02 (`48909/transcript^1114`). Consumers inspect per-relay `RelayRequest` progress and hooks directly.
- **Durable `CoverageInterval`s / persisted freshness storage / automatic negentropy / `since:` rewriting for regular events**: Persistence across restarts skipped and regular-event `since:` deferred on 2026-10-29 (`48860/transcript^98`); automatic backfill/negentropy rejected 2026-08-19 (`01a0198b`). Replaced by the in-memory `Checks` LRU.
- **`AcquisitionEvidence` (and any `*Evidence` types)**: Questioned 2026-08-13 (`17669/transcript^541`) and banned everywhere on 2026-08-23 and 2026-08-26 (`docs/specs/product.md` L382, L449).
- **`NetworkPolicy`, `RelayReadPhase` (`Connecting`/`Writing`/`Ended`), and `RouterQueries`**: Explicitly rejected on 2026-08-23 (`01a02ff6`), 2026-09-10 (`794/transcript^2969`), and 2026-09-15 (`1190/transcript^108`).
- **Event storage, event-change multiplexing, `RetainedEvents`, `Occurrences`, `count()`, NIP-50 `search`, live-changing relay lists, pagination, and `stop()`**: Split into `fava-observations`/`fava-events` (`48277/transcript^306`, `^370`), `fava` (`stop()`), and `fava-feed` (pagination), or explicitly deleted (`count()`, NIP-50 `search`, live relays on 2026-09-17).
- **Mixed `on_relays` + `exclusive_relays` read admission**: Dropped as YAGNI on 2026-10-28 (`db811207`, `docs/specs/scope.md` L796).

---

## Underdefined / Ambiguous Edges & Flagged Gaps *(Not in BDD)*

The following items currently exist in `crates/fava-subscriptions/src/lib.rs` or represent unresolved user questions, and are **not** encoded in the BDD suite:

1. **`Backfill` (`RelayRequests::backfill()`, `Backfill::{Pending, NoRelays, Complete}`) — `docs/specs/subscriptions.md` A50 (2026-11-25, agent design)**:
   - *Current code*: Added in commit `f331ffb0` (`feat(fava-repl): add reusable profile editing command`) as an agent design exposing a rolled-up `Pending` / `NoRelays` / `Complete` enum over `close_on_eose` subscriptions.
   - *Gap / Tension*: Pablo never asked for `Backfill` in `fava-subscriptions`, and it introduces a rolled-up completion enum that sits in tension with his 2026-09-07 rejection of `Loading`/`Ready`/`Incomplete` wrappers (`1165/transcript^297`) and his 2026-11-02 rejection of a single rolled-up `eose()` (`48909/transcript^1114`).
   - *Open question for Pablo*: Should `RelayRequests::backfill()` / `Backfill` stay as an approved `fava-subscriptions` surface, move to a higher layer (`fava-profile` / `fava-repl`), or be removed?
2. **`SubscribeBuilder` crate placement (`50734/transcript^358`, 2026-11-06)**:
   - *Provenance*: Pablo asked *"subscribe builder is in the fava crate? instead of in the fava_subscribe crate? that makes no sense to me"*. Currently `SubscribeBuilder` remains in `fava` while `fava-subscriptions` accepts `SubscribeInput`.
3. **`close_on_eose` per-revision finished-relay memory (`docs/specs/subscriptions.md` A49)**:
   - *Current code*: Keeps per-revision pre-staleness `wanted` filters in `Done`; filter changes (`A -> B -> A`) reset finished relays; route drop-and-return with equal filters stays finished without firing `on_skipped`; `CLOSED` does not release a `close_on_eose` request; reconnect retries unfinished requests only. Covered by unit tests, not explicitly specified by Pablo.
4. **Recent-check key exclusion details (`docs/specs/subscriptions.md` A38)**:
   - *Current code*: Filters with `ids`, `limit`, `since`, `until`, tags other than `#d`, or replaceable kinds with `#d` yield no check keys; already-held authors on a relay stay held during a refresh even if covered. Agent-chosen beyond Pablo's replaceable + addressable-with-`#d` + no-splitting rules.
5. **Relay-capped author lists recording all authors on `EOSE` (`docs/specs/subscriptions.md` A38)**:
   - *Provenance*: Known gap accepted by Pablo on 2026-10-29 (`48860/transcript^180`, deferred to future `fava-relay` filter splitting).
6. **Filters matching nothing (`FilterSnapshot::matches_nothing()`) (`docs/specs/subscriptions.md` A48)**:
   - *Current code*: `sendable()` strips filters with an empty `ids`, `authors`, `kinds`, or tag set before routing/sending. Proposed 2026-11-02, awaiting explicit user sign-off beyond the 2026-09-06 empty-authors agreement.
7. **Cross-crate `stop()` ownership (`48804/transcript^179`, 2026-10-28)**:
   - *Boundary*: `fava-subscriptions` owns only relay demand (`RelayRequests::close()`). `Subscription::stop()` (which ends both relay demand and the local `fava-observations` observation) lives in `fava` and is verified in `fava`'s BDD suite.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-010`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-subscriptions/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements (`Backfill`), excluded abstractions (`Loading`/`Ready`/`Incomplete`, durable `CoverageInterval`s, `AcquisitionEvidence`), or out-of-crate responsibilities (`fava-observations`, `fava-events`, `fava-feed`).
- **SC-003**: `fava-subscriptions` retains zero dependencies on `fava-events`, `fava-observations`, `fava-event-store`, or `fava-feed`, and owns no network transport or event storage logic.
- **SC-004**: `cargo test -p fava-subscriptions --test bdd`, `rustfmt --edition 2024 --check crates/fava-subscriptions/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-subscriptions --test bdd -- -D warnings` pass cleanly with zero warnings, and `crates/fava-subscriptions/BUILD.bazel` defines the matching `bdd` target.
