# Feature Specification: `fava-feed`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-feed`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-feed` is the higher-level timeline layer above `fava` (`Fava::subscribe`) that merges events from multiple subscriptions into one live, deduplicated, chronologically ordered list with on-demand older-page pagination and incremental positional updates.

- **Owns**:
  - Merging multiple unstarted `fava::SubscribeBuilder`s (across different relay sets or scopes) or a reactive `fava::SubscriptionSet` into one live event list sorted newest-first without duplicates.
  - Live updates as new events arrive past the initial `limit`, events are deleted or replaced, live `Filter` handles mutate, or dynamic source membership changes.
  - Per-relay, boundary-driven older-page pagination (`load_older` / `row_appeared`), isolating each head and page with `groupable(false)` so `fava-feed` is never a late-joiner and tracks each relay's cursor from the last verified event before EOSE.
  - Incremental positional delta delivery (`Feed::changes()` -> `FeedChange`) so external list holders (such as SwiftUI) stay in lockstep with the ordered list at O(changes) cost.
- **Does NOT own**:
  - Non-chronological / custom ranking or sorting closures (the app derives custom orders from `Feed::events()` via `fava-live` combinators).
  - Relay wire protocol, subscription grouping, verification, deletion/replacement rules, or cache storage (`fava-relay`, `fava-events`, `fava-observations`, `fava-subscriptions`).
  - Reading pagination cursors out of `fava-relay` (`ReqProgress::oldest_created_at` was explicitly rejected).
  - UI presentation concerns such as scroll-anchor pinning, held-back `↑N new` arrival buffers, per-event relay provenance badges, or list virtualization (those live in the REPL or UI layer).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns in `digdig`:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-03 10:40+ | `digdig` `9167/transcript^25` | `nmp` | Timeline / feed concepts belong in a higher-level feed crate, never inside the core kernel. |
| 2026-06-19 | `digdig` `14818/transcript^478` | `nmp` | Replacements, mutes, blocks, and deletes must apply immediately to feeds; blocking someone removes their events at once. (Repost target-event chronological hoisting was floated with *"feel free to push back"* and left unbuilt.) |
| 2026-08-18 | `digdig` `9060/transcript^95` | `fava-old` | Deleting a post removes it from the feed immediately. |
| 2026-08-24 | `digdig` `1911/transcript^1762` | `fava-old` | Idea to aggregate multiple relay-scoped queries into a single feed (realized in `Feed::new` on 2026-11-02). |
| 2026-09-07 | `digdig` `1163`/`1165` (`1155`/`1911` era; `01a07702`) | `fava-new` | Pagination ruled out of scope for the initial core API (**superseded 2026-10-29** by `fava-feed`). |
| 2026-09-14 | `digdig` `164/transcript^1490` | `fava-new` | Executed REQs are never merged or replaced after execution; each page must be a separate subscription. |
| 2026-10-21 12:36 | `digdig` `48262/transcript^2654` | `fava-new` | `limit: N` bounds only the initial stored seed; live events arriving after EOSE grow the list past `limit`. |
| 2026-10-23 08:54 | `digdig` `48266/transcript^1057` | `fava-new` | **Explicitly excluded from BDD**: "20 events becomes 19 after deletion, without refilling" (arose from rejecting an agent proposal). |
| 2026-10-29 12:16 | `digdig` `48872/transcript^9`, `^148`, `^182` | `fava-new` | Introduce `fava-feed` merging multiple subscriptions with pagination; accepted keeping custom sorting in the app (`fava-live`) rather than a sort closure, and approved building it. |
| 2026-10-30 – 2026-11-02 | `digdig` `48909/transcript^338`, `^892`, `^1357`, `^2327` | `fava-new` | Rejected `fava-relay` `ReqProgress::oldest_created_at`; feed sets `groupable(false)` so it is never a late-joiner; tracks each relay's cursor from the last verified event before EOSE. |
| 2026-11-02 | `digdig` `48909/transcript^1863`, `^1886` | `fava-new` | Delete `Source` wrapper; `Feed::new` takes unstarted subscriptions (`SubscribeBuilder`s) directly. |
| 2026-11-02 | `digdig` `48909/transcript^1985` | `fava-new` | Reported real-relay bug where a `limit: 0` live subscription showed as ended while events kept arriving; `limit: 0` must remain pageable (`Ready`, not `Ended`). |
| 2026-11-02 09:53 | `digdig` `48994/transcript^9` | `fava-new` | Reactive follow feed: following someone adds their events; unfollowing removes theirs. |
| 2026-11-02 – 2026-11-03 | `digdig` `48999/transcript^112`, `^121`, `^127`, `^178`, `^435`, `^509`, `^528` | `fava-new` | Mutating a shared `Filter` handle (e.g. `filter.kinds([1, 30023])`) updates the feed in place without emptying/resetting loaded pages; remove what no longer applies and add what applies; close a relay's page when routing drops that relay; fixed number of filters per source is fine; do not over-design re-paging on filter change. |
| 2026-11-06 | `digdig` `49124/transcript^368` | `fava-new` | Chose `"Deltas now"` for feed updates crossing to incremental UI consumers (`Feed::changes()`). |
| 2026-11-06 16:27 | `digdig` `49124/transcript^1445`, `^1500` | `fava-new` | `fava-feed` owns pagination logic (not FFI/UI). Show all received events sorted chronologically; when loading older events, ask only the relay(s) with the most recent last-seen event (the boundary), and sort incoming page events chronologically wherever their timestamps fall. |
| 2026-11-09 | `digdig` `50739/transcript^1668`, `^1926`, `^1939` | `fava-new` | Support a reactive OR-union feed over dynamically discovered sources (e.g., groups bookmarked, admined, or membered by follows). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-feed/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Merge multiple subscriptions newest-first with live arrivals, deletions, and replacements (Priority: P1)

An app opens a `Feed` from multiple unstarted subscriptions (potentially on different relays), sees one deduplicated chronological list newest-first, receives live arrivals after EOSE beyond the initial `limit`, and sees deletions and replaceable-event updates reflected immediately.

**Why this priority**: Merging multiple subscriptions into a single live, deduplicated chronological list is the foundational reason `fava-feed` exists.

**Independent Test**: Open a `Feed` over two mock relays with overlapping notes, verify merged chronological order without duplicates, push live events past `limit`, publish a kind `5` deletion, and push a newer replaceable event.

**Acceptance Scenarios** (`crates/fava-feed/tests/features/merging_and_live_updates.feature`):

1. **Given** relay `a` stores alice's notes at timestamps `10`, `20`, and `30`, and relay `b` stores that same note at `20` plus alice's notes at `25` and `35`, **When** a feed opens over alice's notes from relay `a` and relay `b`, **Then** the feed contains 5 unique events in chronological order `35, 30, 25, 20, 10` with no duplicate for timestamp `20`. *(Maps to `FR-001`)*
2. **Given** relay `a` stores alice's notes at timestamps `10`, `20`, `30`, and `40`, **When** a feed opens over alice's notes on relay `a` with limit `2` and waits for EOSE, **Then** the feed holds timestamps `40, 30`; **When** relay `a` pushes a live note by alice at timestamp `50`, **Then** the feed grows past its limit to `50, 40, 30`. *(Maps to `FR-002`)*
3. **Given** relay `a` stores alice's notes at timestamps `30` and `20` and alice's replaceable kind `0` profile at timestamp `10` with content `"v1"`, **When** a feed opens over alice's kinds `1` and `0` on relay `a`, **Then** the feed shows timestamps `30, 20, 10`; **When** alice deletes the note at timestamp `20`, **Then** the deleted note disappears immediately; **When** relay `a` pushes a newer kind `0` profile by alice at timestamp `25` with content `"v2"`, **Then** `"v1"` is replaced by `"v2"` at timestamp `25` with no duplicate kind `0` event (`30, 25`). *(Maps to `FR-002`)*

---

### User Story 2 - Paginate older events by boundary across relays without late-joining or false exhaustion (Priority: P1)

An app loads older pages from a multi-relay `Feed` (via `load_older` or `row_appeared`). `fava-feed` asks only the relay(s) whose oldest seen event is the most recent (the boundary), leaves head REQs untouched, merges incoming pages chronologically wherever their timestamps fall, never late-joins another subscription's request, and treats a `limit: 0` live subscription as pageable rather than ended.

**Why this priority**: Multi-relay boundary pagination and `groupable(false)` isolation are the core behaviors Pablo specified to make pagination work cleanly across uneven relays without UI duplication.

**Independent Test**: Seed two relays with staggered histories (relay A's page jumping older than relay B's head), run `load_older` and `row_appeared`, test alongside a pre-existing identical subscription on relay A, and test a `limit: 0` head subscription.

**Acceptance Scenarios** (`crates/fava-feed/tests/features/pagination.feature`):

1. **Given** relay `a` stores alice's notes at `500, 490, 100, 90` and relay `b` stores alice's notes at `300, 290, 250, 240`, **When** a feed opens over alice's notes with limit `2` on both relays and both heads reach EOSE, **Then** the feed holds `500, 490, 300, 290` with boundary `490`; **When** the feed loads `2` older events, **Then** only relay `a` receives a page request (head REQs stay open), the feed holds `500, 490, 300, 290, 100, 90`, and the boundary moves to `290`; **When** the feed loads `2` older events again, **Then** only relay `b` receives a page request and its page sorts chronologically above relay `a`'s older page (`500, 490, 300, 290, 250, 240, 100, 90`). *(Maps to `FR-003`)*
2. **Given** relay `a` stores alice's notes at `110, 108, 106, 104` and another subscription for alice's notes with limit `2` on relay `a` has already reached EOSE, **When** a feed opens with the same filter on relay `a`, reaches EOSE, and loads `2` older events, **Then** the feed loads `110, 108, 106, 104` because its head was not grouped as a late-joiner. *(Maps to `FR-003`)*
3. **Given** relay `a` stores alice's notes at `110, 108, 106, 104, 102` and relay `b` stores alice's notes at `109, 107, 105, 103, 101` with limit `3` per relay (boundary `106`), **When** row `110` appears with page size `2`, **Then** no page request is sent; **When** row `106` appears with page size `2`, **Then** relay `a` is paged and the feed loads `104` and `102`. *(Maps to `FR-003`)*
4. **Given** relay `a` stores alice's notes at `110` and `108`, **When** a feed opens over alice's notes on relay `a` with limit `0`, reaches EOSE, and loads `2` older events, **Then** the feed stays pageable (rather than treating relay `a` as ended) and loads `110` and `108`. *(Maps to `FR-004`)*

---

### User Story 3 - Follow live filter edits, deliver positional deltas, and react to dynamic source membership (Priority: P2)

An app mutates a shared `Filter` handle (kinds or authors) and watches the feed add newly matching events and remove non-matching events without resetting loaded pages; an incremental UI consumer applies `Feed::changes()` positional deltas to keep a local mirror synchronized across arrivals, deletions, replacements, and pages; and a dynamic `SubscriptionSet` adds and removes sources while preserving unchanged sources and their loaded pages.

**Why this priority**: Reactive filters, O(changes) positional deltas for SwiftUI, and dynamic source sets enable reactive Nostr timelines (follows, kind toggles, multi-group feeds) without UI-side sorting or full-list copies.

**Independent Test**: Mutate `Filter::kinds` and `Filter::authors` after paging; drive a `FeedChanges` mirror through head load, arrival, deletion, replacement, and pagination; update a discovery event backing a `SubscriptionSet` to add and remove a relay source.

**Acceptance Scenarios** (`crates/fava-feed/tests/features/live_filters_and_sources.feature`):

1. **Given** relay `a` stores alice's kind `1` notes at `110, 108, 106, 104` and alice's kind `30023` article at `109`, and a feed opens with a shared filter for alice's kind `1` events with limit `2` and loads `2` older events (`110, 108, 106, 104`), **When** the filter kinds are updated to `[1, 30023]`, **Then** the kind `30023` article at `109` joins while the already-loaded page remains (`110, 109, 108, 106, 104`) without sending another page request; **When** the filter kinds are updated to `[30023]`, **Then** all kind `1` notes leave immediately, leaving only `109`. *(Maps to `FR-005`)*
2. **Given** relay `a` stores alice's notes at `110, 106` and bob's notes at `109, 105`, and a feed opens with a shared filter for authors `[alice, bob]` on relay `a`, **When** the filter authors are updated to `[bob]`, **Then** alice's events are removed immediately and bob's events (`109, 105`) remain. *(Maps to `FR-005`)*
3. **Given** relay `a` stores alice's notes at `100, 90, 80, 70` and alice's kind `0` profile at `95` (`"v1"`), and a feed opens over alice's kinds `1` and `0` with limit `3` alongside a `Feed::changes()` listener, **When** the listener applies the initial batch, a live arrival at `110`, a deletion of `100`, a replacement of kind `0` at `98` (`"v2"`), and a `load_older(2)` page (`80, 70`), **Then** the mirror built strictly by applying `FeedChange` positions matches `Feed::events()` after every step without duplicates. *(Maps to `FR-006`)*
4. **Given** a discovery relay selects relay `a` (`110, 100`) and relay `b` holds (`105, 95`), and a feed opens from a reactive `SubscriptionSet` with limit `1` per selected relay and loads `1` older event from relay `a` (`110, 100`), **When** discovery adds relay `b`, **Then** relay `b`'s head (`105`) merges in chronologically while relay `a` keeps its loaded page (`110, 105, 100`); **When** discovery removes relay `a`, **Then** relay `a`'s events leave while relay `b`'s event (`105`) remains. *(Maps to `FR-007`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Compose unstarted subscriptions into one deduplicated newest-first list)**: `Feed::new` MUST accept unstarted `fava::SubscribeBuilder`s (including subscriptions targeting different relay sets) and merge all selected events into one live list sorted newest `created_at` first, showing each event once even when multiple subscriptions or relays return it.
  - Verbatim quotes:
    > "I want to introduce a fava-feed that is a wrapper to consult a feed of events; what I would imagine is that it handles stuff like pagination, sorting algorithms and stuff like that, but I'm not sure how to design it, like say if I have an app that shows a list of events given a bunch of different subscriptions"
    *(2026-10-29 12:16 UTC, `digdig` `48872/transcript^9`, `docs/EXPLICIT_REQUIREMENTS.md` L3303–3306)*
    > "couldn't it just take subscriptions? like Feed::new([ fava.subscribe(\<filter>), fava.scoped(....).subscribe(\<filter>) ])"
    *(2026-11-02, `digdig` `48909/transcript^1863`, `docs/specs/feed.md` L50)*
    > "ah what we can do is aggregate two queries into a single feed I guess?
    > feed = [ Query....from_relays([relay1]), Query.....from_relays([relay2])]"
    *(2026-08-24, `digdig` `1911/transcript^1762`)*
    > "the concept of timeline item existing in the nmp core sounds completely incorrect - \"timeline\" is a concept that should live in a higher level... not the kernel... don'g we have an nmp-feed for this kind of thing?"
    *(2026-06-03, `digdig` `9167/transcript^25`)*

- **FR-002 (Live arrivals grow past initial `limit`; deletions and replacements apply immediately)**: A source's `limit` MUST bound only its initial stored read so new live events after EOSE grow the feed past `limit`; deleting an event MUST remove it from the feed immediately, and a newer replaceable event MUST replace the superseded version in the feed.
  - Verbatim quotes:
    > "of course not!!! a limit:20 means \"give me up to 20 stored events\", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!"
    *(2026-10-21 12:36 UTC, `digdig` `48262/transcript^2654`)*
    > "delete a post => delete from the feed instantly."
    *(2026-08-18, `digdig` `9060/transcript^95`)*
    > "replacements/mutes/blocks/deletes should be auto-applied by nmp-core or nmp-feed (whatever is the right place)"
    *(2026-06-19, `digdig` `14818/transcript^478`)*

- **FR-003 (Boundary-driven multi-relay older-page pagination with `groupable(false)` isolation)**: `fava-feed` MUST own pagination (`load_older` / `row_appeared`). Each head and page subscription MUST set `groupable(false)` so the feed is never a late-joiner, MUST determine each relay's cursor from the last verified event that relay sent before EOSE without replacing an executed head REQ, MUST display all received events sorted chronologically, and on older-page demand MUST ask only the relay(s) with the most recent cursor (the boundary) and sort incoming page events wherever their timestamps fall.
  - Verbatim quotes:
    > "1. fava-feed should proviade a \"don't group me with other subsciptions\" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never \"late-joining\"
    > 2. fava-feed doen't need to look up each event to gets its time; only the last event before eose (relays respond in chronological order), then it should just query by its id which should be very fast (O(1), right?)"
    *(2026-11-02, `digdig` `48909/transcript^1357`, `docs/EXPLICIT_REQUIREMENTS.md` L3317–3322)*
    > "I mean, if on_event_seen won't be called until fava-events has processed the event anyway (i.e. we've verified it) we can call the on_event_seen afterwards"
    *(2026-11-02, `digdig` `48909/transcript^2327`)*
    > "I don't understand this; why is feed pagination logic a concern for the ffi thing; we already have fava-feed -- isn't that what should decide how pagination works already? why is this coming up at all? I dont get it"
    *(2026-11-06, `digdig` `49124/transcript^1445`)*
    > "isn't it way simple? say we ask 5 relays, one gives us 10 events where the oldest event is 1 year old, the other relays give 10 events each, relay 1's oldest event is 5 minutes old, the other relays are 10 hours old.
    > the feed sots the 50 events we received chronologically; when the oldest event of one of the relays is reached (r1's) and the app decides we need older events it asks the relays that have the most recent last seen event (i.e. r1), and whatever events come in are sorted accordingly; it could be that r1 now sends us 10 events where the newest event is 12 hours old, so the newest events of this page would not be events from r1 but from some other of the relays that sent us stuff..."
    *(2026-11-06 16:27 UTC, `digdig` `49124/transcript^1500`)*
    > "Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!!"
    *(2026-09-14, `digdig` `164/transcript^1490`)*

- **FR-004 (A `limit: 0` live subscription is not marked ended)**: A head subscription whose filter has `limit: 0` (requesting no stored events) MUST remain pageable after EOSE (not treated as ended) so `load_older` can still page older history from that relay.
  - Verbatim quote:
    > "events are coming in, but the feed widget says that the relay subscription ended? why?"
    *(2026-11-02, `digdig` `48909/transcript^1985`)*

- **FR-005 (Live `Filter` mutations update the feed in place without resetting)**: Mutating a shared `Filter` handle (such as `filter.kinds(...)` or `filter.authors(...)`) MUST automatically remove events that no longer match and add newly matching events without emptying the feed or resetting loaded pages; a relay whose routed filters become empty drops its pages.
  - Verbatim quotes:
    > "can't I just do something like
    > let current_accounts_follows = follows(....)
    > let filter = Filter::new().kinds(1).authors(current_account_follows)
    > let feed = Feed:new([fava.subscribe(filter)])
    > and later do
    > filter.kinds([1, 30023])
    > and feed automatically becomes correct?"
    *(2026-11-02, `digdig` `48999/transcript^112`, confirmed `^121`: "yes")*
    > "should a filter change reset the feed? I dont understand the question; you mean empty it? no, it should remove what no longer applies and add what does apply I guess"
    *(2026-11-02, `digdig` `48999/transcript^127`, `docs/EXPLICIT_REQUIREMENTS.md` L3326)*
    > "get a feed of people I follow in a reactive way? such that if I follow someone new it will include their events, and if I unfollow someone it iwll remove theirs?"
    *(2026-11-02 09:53 UTC, `digdig` `48994/transcript^9`)*
    > "I think perspective changes should reset the window (i.e. if I block someone events from that person should immediately be removed from my feed)"
    *(2026-06-19, `digdig` `14818/transcript^478`)*
    > "\"- None. Alice's feed asks relay A for older notes from Bob. She unfollows Bob, and routing no longer sends anything to relay A. Relay A's list becomes empty, and the page asks nothing.\" => wouldn't that mean then that fava-feed or fava-subscriptions (whichever owns this); would then just close the subscription to relay A?"
    *(2026-11-03, `digdig` `48999/transcript^435`)*

- **FR-006 (Incremental positional delta stream via `Feed::changes()`)**: `Feed::changes()` MUST deliver ordered `FeedChange` transitions (`removed`, `inserted`, `updated` positions) that turn an incremental holder's list into the feed's current list across initial load, live arrivals, deletions, replacements, and older pages without copying the entire list on every update.
  - Verbatim quotes:
    > "3: Option 2 (Deltas now)" *(answering "Feed lists → SwiftUI: snapshots or deltas? ... Build added/removed deltas from the start; Swift holds the ordered id array.")*
    *(2026-11-06, `digdig` `49124/transcript^368`, `docs/EXPLICIT_REQUIREMENTS.md` L4715)*
    > "O(changed-projections) is, at the very least, the minimum acceptable improvement (I would think delta-based even per-project might still be desirable"
    *(2026-06-13, `docs/EXPLICIT_REQUIREMENTS.md` L4684–4686)*

- **FR-007 (Reactive dynamic source membership via `SubscriptionSet`)**: `Feed::new` MUST accept a lazy reactive `fava::SubscriptionSet` whose keys are added and removed over time (enabling OR-union feeds across discovered sources). Added sources merge their events into existing views; removed sources drop only events no other source or page selects, while unchanged sources retain their loaded pages.
  - Verbatim quotes:
    > "oh, in the readme and in a showcase I want something like \"list of groups {bookmarked,admined} by follows of current pubkey\" as well as a \"feed of groups {bookmarked,admined,membered} of follows of current pubkey\" ... the DSL to make this happen should be relatively good, so let's make sure we have a proper good primitives to express this composition in a nice way"
    *(2026-11-09, `digdig` `50739/transcript^1668`, `docs/EXPLICIT_REQUIREMENTS.md` L3384)*
    > "to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those"
    *(2026-11-09, `digdig` `50739/transcript^1926`)*
    > "implement it all"
    *(2026-11-09, `digdig` `50739/transcript^1939`)*

### Key Entities

- **`Feed`**: Cloneable handle owning one or more fixed (`SubscribeBuilder`) or reactive (`SubscriptionSet`) subscription sources, exposing `events()`, `changes()`, `relays()`, `boundary()`, `load_older(count)`, `row_appeared(created_at, page_size)`, `close()`, and `stop()`.
- **`FeedChange` / `FeedChanges`**: Incremental positional delta (`removed` indices before the step highest-first, `inserted` `(index, Arc<Event>)` after the step lowest-first, `updated` `(index, Arc<Event>)` after the step) plus `FeedChange::apply` and async `FeedChanges::next()`.
- **`RelayPaging` / `RelayStatus`**: Per-subscription, per-relay paging status row (`NotConnected`, `Loading`, `Ready`, `Ended`, `Unpaged`, `Closed(String)`), cursor timestamp, EOSE state, and answered page count.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-feed` or encoded in its BDD suite:

- **Non-refill on deletion ("20 events becomes 19 after deletion, without fetching #21")**: Explicitly excluded from BDD by Pablo on 2026-10-23 (`48266/transcript^1057`: *"Exclude from BDD"* — arose from rejecting an agent proposal).
- **Custom sort closures / `sorted_by` on `Feed`**: Pablo asked *"would it make sense to sort via a closure?"* (`48872/transcript^148`), accepted the agent's recommendation to sort in the app via `fava-live` (`zip`/`map`), and approved the build (`48872/transcript^182`).
- **`fava-relay::ReqProgress::oldest_created_at`**: Explicitly rejected on 2026-11-02 (`48909/transcript^338`: *"a hack specific for this particular case"*).
- **`Source` wrapper type**: Deleted on 2026-11-02 (`48909/transcript^1863`); `Feed::new` takes `SubscribeBuilder`s or `SubscriptionSet` directly.
- **Emptying/resetting the feed or re-paging to previous depth on a filter change**: Explicitly rejected on 2026-11-02 (`48999/transcript^127`, `^178`: *"let's not worry about how these changes affect pagination on fava-feed -- I don't care about that part so much"*).
- **Gap-free / withheld-window pagination hiding older events until slow relays catch up**: Rejected on 2026-11-06 (`49124/transcript^1500`); all received events are shown chronologically.
- **`FilterInput::live` / dynamically growing filter lists within a single subscription**: Removed on 2026-11-03 (`48999/transcript^224`, `^313`, `^509`, `^528`); dynamic source membership uses `SubscriptionSet` instead.
- **Late-joiner EOSE buffering or post-execution REQ merging**: Rejected (`48909/transcript^892`, `164/transcript^1490`).
- **Repost target-event hoisting (kind 6/16 sorting target event by repost timestamp) and list virtualization**: Floated in NMP (`14818/transcript^478` with *"revise my thinking, feel free to push back"*; `14337/transcript^121`); not built in `fava-feed` (`docs/specs/feed.md` A12).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-feed/src/` and are covered by unit tests (`crates/fava-feed/src/tests.rs` and `src/tests/*.rs`), **not** by BDD, because they were proposed or extrapolated by agents rather than explicitly specified by Pablo:

1. **`Feed::relays()` (`RelayPaging` / `RelayStatus`) API surface (`docs/specs/feed.md` A17–A19)**:
   - *Provenance*: Although `docs/specs/feed.md` L52 attributed per-relay paging state to the user, `digdig` verification shows an agent proposed it in `48909/transcript^1693` and unilaterally decided to build it in `^1706` (*"I'm treating 1, 2 and 3 as decided and building them"*). Only the `limit: 0` non-`Ended` bug report (`48909/transcript^1985`) has direct person provenance.
2. **Equal-timestamp tie-breaking by ascending `EventId` (`docs/specs/feed.md` A2)**:
   - *Current code*: Equal `created_at` values break ties by ascending `EventId`.
   - *Provenance*: Pablo asked for chronological order (`49124/transcript^1500`) without specifying tie-breaking order.
3. **Scroll anchor / held-back new arrivals (`↑N new`)**:
   - *Current code*: `fava-feed` has no scroll-anchor API or arrival hold-back queue; `Feed::changes()` delivers positional deltas so a UI layer can apply insertions/removals without rebuilding the list, and the REPL implements `↑N new` hold-back itself (`docs/specs/feed.md` A13).
   - *Open question for Pablo*: Should scroll-anchor preservation or held-back head arrivals remain strictly UI-owned (via `Feed::changes()`), or ever become a `fava-feed` primitive?
4. **Early `row_appeared` queueing before any relay has a boundary (`docs/specs/feed.md` A24)**:
   - *Current code*: Remembering the oldest `created_at` and latest `page_size` when `boundary()` is `None` and triggering `load_older` when the first boundary appears is agent-designed.
5. **In-flight `load_older` queueing and latest-count-wins coalescing (`docs/specs/feed.md` A14)**:
   - *Current code*: Calling `load_older` before EOSE or while a page is in flight queues one pending count per relay, where later calls replace the pending count rather than adding to it.
6. **Cursor same-second overlap, repeat-page `-1s` probe, `Ended` detection, and `CLOSED` retry (`docs/specs/feed.md` A5, A7, A8)**:
   - *Current code*: Page `limit = count + held_at_cursor`, repeating pages trigger one probe at `cursor - 1s` before marking `Ended`, and `CLOSED` pages retry on the next `load_older`.
7. **Replaced-page dual-filter cache re-read (`docs/specs/feed.md` A21) and `without_accepted_staleness` override (`A15`)**:
   - *Provenance*: Agent-designed under Pablo's *"let's not worry about how these changes affect pagination on fava-feed"* (`48999/transcript^178`).
8. **`Feed::close()` vs `Feed::stop()` lifecycle and post-close local refiltering (`docs/specs/feed.md` A25)**:
   - *Provenance*: Agent-designed during reactive `SubscriptionSet` implementation (`50739`); Pablo did not specify `close()` vs `stop()` semantics on `Feed`.
9. **Multi-filter-per-relay `RelayStatus::Unpaged` (`docs/specs/feed.md` A4, A17)**:
   - *Current code*: When routing assigns multiple filters to one relay on a single head, that relay is marked `Unpaged` and skipped by `load_older`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-007`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-feed/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, explicitly excluded cases (such as the 2026-10-23 non-refill-on-deletion exclusion), or out-of-crate responsibilities.
- **SC-003**: `fava-feed` composes `fava::SubscribeBuilder` / `fava::SubscriptionSet` without depending on `fava-relay`, without adding custom sort closures, and without modifying `src/`, `Cargo.lock`, or `MODULE.bazel.lock`.
- **SC-004**: `cargo test -p fava-feed --test bdd`, `rustfmt --edition 2024 --check crates/fava-feed/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-feed --test bdd -- -D warnings` pass cleanly.
