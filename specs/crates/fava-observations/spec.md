# Feature Specification: `fava-observations`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-observations`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, cross-checked against `docs/specs/observations.md`, `docs/EXPLICIT_REQUIREMENTS.md`, and `pads/bdd-scenarios/`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-observations` maintains live filtered event observations backfilled from `fava-events` and delivers incremental event changes (`ObservationChange`) plus live value projections (`mapped`, `Seen`, `By`, `Witnesses`).

- **Owns**:
  - Live filtered observation registration (`FavaObservations::observe`) over `Live<Vec<FilterSnapshot>>`, backfilled from `FavaEvents::query` and kept current by resolved `EventChange` notifications from `FavaEvents::on_change`.
  - One-shot filtered reads (`FavaObservations::query`) returning plain `Vec<Arc<Event>>` ordered newest first.
  - Incremental change delivery (`ObservationChange { added_or_updated, removed }`): one change for backfill, one combined change per replacement/refilter step, no spurious change when selection is unchanged, and plain events without relay provenance maps or relay timestamps.
  - Event-ID membership tracking, indexed candidate routing, per-filter replacement rules (exact-ID `ids` filters keep their requested version through replacement; non-exact filters replace or remove; deletions and expirations remove even from exact-ID filters), and same-ID signature updates.
  - Relay-scoped admission (`admitted_relays`) across confirmed relay arrivals and temporary intended publishing relays.
  - Dynamic live filter refiltering (`Observation::filters()`, `Observation::delivered()`, `close()` / `Drop`) and active open-observation count (`FavaObservations::open()`).
  - Live value projection and ordering primitives (`mapped(f) -> Mapped { on_change, values, seen, witnesses }`, `Seen`, `By::{Count, Newest, Oldest}`, `Witnesses<V>`, `seen_from_witnesses`).
- **Does NOT own**:
  - Relay connections, REQs, routing, or EOSE lifecycle (`fava-subscriptions`, `fava-relay`, `fava-routing`).
  - Event verification, deduplication, coordinate replacement ranking, NIP-09 deletion resolution, or NIP-40 expiration scheduling (`fava-events`, `fava-event-store`).
  - Applying backfill limits or the 500-event default backfill cap (`fava-event-store` / cache applies each filter's limit and admission on query).
  - App-facing live `Filter` handles, `LiveQuery` chaining, or set combinators `.union()` / `.without()` / `.intersect()` (`fava` owns those on top of `fava-observations::mapped`, `Witnesses`, and `seen_from_witnesses`).
  - Relay provenance maps ("which relays saw this event") or relay timestamps.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns in `digdig`:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-10-16 08:50 | Codex `01a14395-48ee-7860-adb6-e985684bd03c` (`docs/EXPLICIT_REQUIREMENTS.md:1615`) | `fava-new` | Exact-ID filters (`ids: [1]`) preserve their requested version through replacement; tag filters remove versions whose replacement no longer matches; kind filters replace old with new (3-version / 4-observer worked example). |
| 2026-10-17 11:26–12:43 | `digdig` `48277/transcript^306`, `^370` (`01a14395-48ee-7860-adb6-e985684bd03c`) | `fava-new` | Split multiplexing (`fava-observations`) from relay demand (`fava-subscriptions`); `fava-events` sends new/replacement/deletion/expiry changes to `fava-observations`; `fava-observations` backfills via `fava-events` (KISS). |
| 2026-10-19 | Codex `01a152e2-dbce-7a73-b146-84c23b51e04f` (`docs/EXPLICIT_REQUIREMENTS.md:1830`) | `fava-new` | Rejected deletion-triggered refill ("No, just leave it at 19 … YAGNI"); assigned observation-oriented chunking to `fava-observations`. |
| 2026-10-21 10:31 | `digdig` `48262/transcript^1200` (`01a14f98-82bf-78e0-abf7-9700003421cc`) | `fava-new` | Required optimized indexed event-to-observation matching for burst throughput across many observers. |
| 2026-10-21 12:16 | `digdig` `48262/transcript^2461` (`01a14f98-82bf-78e0-abf7-9700003421cc`) | `fava-new` | Observation outputs carry relevant events only (no relay-association maps); a new relay association must not rebuild or notify an observation whose selected events did not change. |
| 2026-10-21 12:36 | `digdig` `48262/transcript^2654` (`01a14f98-82bf-78e0-abf7-9700003421cc`) | `fava-new` | Filter limits (e.g. `limit: 20`) bound stored backfill only; live arrivals continue to join and grow past the limit. |
| 2026-10-22 09:12–09:31 | `digdig` `48262/transcript^3460`, `^3547`, `^3969` (`01a14f98-82bf-78e0-abf7-9700003421cc`) | `fava-new` | Rejected complete immutable flat snapshots and relay timestamps; required incremental add/update/remove delivery, held-ID routing for signature updates/deletions/replacements, and relay-repeat admission only for newly eligible non-holding scoped views. |
| 2026-10-22 09:55–12:25 | `digdig` `48464/transcript^98`, `^516` (`d780a296-cb71-45ba-bb51-0bfe6f7265c1`) | `fava-new` | `fava-observations` calls `fava-events::query()` directly (no `Seed` closure); renamed "seeding" to "backfilling". |
| 2026-10-23 06:03–08:54 | `digdig` `48266/transcript^486`, `^1057` (`01a16291-2c9c-7472-8aa1-21a2be471463`) | `fava-new` | BDD covers explicitly requested behavior only; explicitly selected **"Exclude from BDD"** for the "20 becomes 19 after deletion without refilling" case. |
| 2026-10-23 10:36 | `digdig` `48348/transcript^98` (`95b32cfb-f2a9-499f-9a97-c6b89e5fa9ab`) | `fava-new` | Relay filters are completely independent of `fava-observations` and `fava-events`. |
| 2026-10-23 15:32–2026-10-24 05:09 | `digdig` `48267/transcript^640`, `^1760` (`6f7b4939-1cfc-4c6b-9853-a082f046cdee`) | `fava-new` | Observations hold event IDs (not full events); `fava-observations` never resolves replacements or deletions itself (`fava-events` owns resolution). |
| 2026-10-28 12:50–13:46 | `digdig` `48858/transcript^110`, `^346`, `^452`, `^488`, `^512` (`c8c6bd93-742f-4cea-a57c-d7321c889bdb`) | `fava-new` | **Supersedes per-item replacement delivery**: replacement delivers one `ObservationChange` setting both `AddedOrUpdated(new_event)` and `Removed(old_event_id)`; backfill is one change; backfill caps at 500 (explicit limit wins) applied by the event cache store, which drops expired and wrong-relay events. |
| 2026-11-02 10:02 & 2026-11-06 11:07 | `digdig` `49079/transcript^342`, `^492` (`b69aa99a-9178-46a8-a344-79b5eb642549`) | `fava-new` | Peekable total subscriptions (both app-opened observations via `FavaObservations::open()` and wire REQs). |
| 2026-11-02 11:42–2026-11-03 13:06 | `digdig` `48994/transcript^164`, `^186` (`e36bbda3-6238-472d-bd71-66d4fcfde555`); `48999/transcript^112`, `^224`, `^509` (`8979242c-16f9-46aa-adb1-f6c34aadbb7b`) | `fava-new` | Whole filter is live so changing filter fields automatically updates the observation; deleted `FilterInput` / `FilterInput::live` (`FilterSnapshot` stays internal/crate-level); fixed number of filters per observation. |
| 2026-11-03 19:14–2026-11-04 17:49 | `digdig` `49094/transcript^10`, `^92`, `^1204`, `^1226`, `^1327`, `^3808`, `^4066`, `^4128`, `^4327` (`8e21731b-60c2-40e5-b578-f0480060d412`) | `fava-new` | Primitive-level live value mapping from open observations (`mapped`), tracking how often and when values were named (`Seen`) and ordering by `Count` / `Newest` / `Oldest` (`By`); `.without()` and `.intersect()` approved as higher-level `LiveQuery` combinators in `fava`. |
| 2026-11-09 11:12 | `digdig` `50744/transcript^458` (`01a1bfc8-1d8c-7c52-add0-189d074b9429`) | `fava-new` | Approved temporary intended-relay associations in the shared cache so relay-scoped observations admit in-flight publications immediately, keep them after confirmation, and drop them when unconfirmed intentions end. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-observations/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Backfill from `fava-events` within filter limits and grow on live arrivals (Priority: P1)

A consumer opens an observation with a filter limit (or runs a one-shot query). `fava-observations` backfills from `fava-events` as a single `ObservationChange` bounded by the cache's filter limit, and subsequent matching live arrivals join incrementally past that limit without evicting earlier matches.

**Why this priority**: Backfilling stored state and streaming new matches beyond the initial limit is the foundational job of `fava-observations`.

**Independent Test**: Populate `fava-events` with more matching events than the filter limit, open an observation, verify one backfill change with the newest `limit` events, then submit another matching event and verify incremental addition beyond `limit`; also verify one-shot `query` ordering and limit.

**Acceptance Scenarios** (`crates/fava-observations/tests/features/backfill_and_growth.feature`):

1. **Given** 25 stored kind-1 notes in `fava-events`, **When** an observation opens for kind 1 with limit 20, **Then** it receives one backfill change containing the newest 20 events; **When** another matching kind-1 note arrives, **Then** it receives one incremental change adding only that note and holds 21 events including all 20 backfilled events. *(Maps to `FR-001`, `FR-002`)*
2. **Given** 5 stored kind-1 notes at timestamps 10, 20, 30, 40, and 50 in `fava-events`, **When** a one-shot query runs for kind 1 with limit 3, **Then** it returns the 3 newest events in descending creation time order (50, 40, 30). *(Maps to `FR-001`, `FR-002`)*

---

### User Story 2 - Deliver incremental replacements, deletions, expirations, and signature updates (Priority: P1)

When `fava-events` reports replacements, deletions, NIP-40 expirations, or same-ID signature upgrades, `fava-observations` delivers minimal `ObservationChange` deltas to affected views: exact-ID observations retain their requested version through replacement (while non-exact views replace in one combined change or remove when tags stop matching), deletions and expirations remove held events from all views including exact-ID ones, and signature upgrades deliver the signed event to existing holders.

**Why this priority**: Correct incremental lifecycle delivery without snapshot reconstruction or per-view replacement bugs was Pablo's primary reason for designing `fava-observations` separately from `fava-events`.

**Independent Test**: Run Pablo's 3-version / 4-observer addressable replacement flow, a resolved kind-5 deletion against broad and exact-ID views, an automatic NIP-40 expiration against broad and exact-ID views, and a same-ID unsigned-to-signed upgrade.

**Acceptance Scenarios** (`crates/fava-observations/tests/features/incremental_lifecycle.feature`):

1. **Given** addressable kind-30000 versions `v1` (tag `"rust"`), `v2` (tag `"not-rust"`), and `v3` (no tag) and four observations (`ids: [v1]`, `#t: rust`, `#t: not-rust`, `kinds: [30000]`), **When** `v1`, `v2`, and `v3` arrive in order, **Then** `v1` is delivered to `exact-id`, `rust`, and `kind-30000`; `v2` leaves `exact-id` untouched with no notification, removes `v1` from `rust`, adds `v2` to `not-rust`, and delivers one combined change (`added_or_updated = [v2]`, `removed = [v1]`) to `kind-30000`; and `v3` leaves `exact-id` untouched, removes `v2` from `not-rust`, and delivers one combined change (`added_or_updated = [v3]`, `removed = [v2]`) to `kind-30000`. *(Maps to `FR-002`, `FR-003`)*
2. **Given** Alice's kind-1 note `n1` is held by both a kind-1 observation and an exact-ID observation for `n1`, **When** Alice's kind-5 deletion targeting `n1` arrives, **Then** both observations receive a removal for `n1` and neither holds `n1`. *(Maps to `FR-002`, `FR-004`)*
3. **Given** Alice's kind-1 note `exp1` with an imminent NIP-40 expiration is held by both a kind-1 observation and an exact-ID observation for `exp1`, **When** `exp1`'s expiration deadline passes without further input, **Then** both observations receive a removal for `exp1` and neither holds `exp1`. *(Maps to `FR-002`, `FR-004`)*
4. **Given** an unsigned copy of Alice's kind-1 note `u1` is held by a kind-1 observation, **When** the signed copy of `u1` arrives under the same event ID, **Then** the observation receives one change updating `u1` with its signature and no removals. *(Maps to `FR-002`, `FR-005`)*

---

### User Story 3 - Admit relay-scoped observations on confirmed and intended relay associations (Priority: P1)

Relay-scoped observations (`admitted_relays: Some(set)`) admit matching events only when an admitted relay has shown/accepted the event or is a current publishing intention for it. A later relay association admits newly eligible non-holding views without sending a duplicate notification to observations that already hold the event, and clearing an unconfirmed publishing intention removes exclusive membership while confirmed membership stays.

**Why this priority**: Scoped relay feeds and optimistic relay-restricted publishing depend directly on admission staying separate from observation output payloads.

**Independent Test**: Submit an event from relay A then relay B against an unrestricted observation and a relay-B-only observation; then submit a local event with intended relays A and B, confirm on A, clear intentions, and verify A keeps it while B removes it.

**Acceptance Scenarios** (`crates/fava-observations/tests/features/relay_admission.feature`):

1. **Given** an unrestricted observation and a relay-B-only observation both matching kind 1, **When** note `r1` arrives from `wss://a.example`, **Then** only the unrestricted observation receives `r1`; **When** `r1` later arrives from `wss://b.example`, **Then** the relay-B-only observation receives `r1` and the unrestricted observation receives no additional change. *(Maps to `FR-002`, `FR-006`)*
2. **Given** a relay-A-only observation and a relay-B-only observation both matching kind 1, **When** local note `p1` arrives with no confirmed relays and publishing intentions `wss://a.example` and `wss://b.example`, **Then** both observations hold `p1`; **When** `wss://a.example` confirms `p1` and publishing intentions clear, **Then** the relay-A-only observation still holds `p1` and the relay-B-only observation receives a removal for `p1`. *(Maps to `FR-006`)*

---

### User Story 4 - Dynamically refilter live observations and inspect open count (Priority: P2)

A caller updates an observation's live `Live<Vec<FilterSnapshot>>` input and the observation automatically refilters in place (preserving still-matching held events, adding newly matching events, and removing events that no longer match in one change), stops delivering once closed, and `FavaObservations::open()` accurately reports active observations across open, close, and drop.

**Why this priority**: Live filters and status peeking let apps change feeds dynamically and inspect active subscriptions without tearing down state manually.

**Independent Test**: Open an observation over a mutable `Value<Vec<FilterSnapshot>>`, widen and switch its kinds, verify single-change deltas and `filters()`/`delivered()`, close it and assert silence on further arrivals; verify `open()` across open, close, and drop.

**Acceptance Scenarios** (`crates/fava-observations/tests/features/live_filters_and_lifecycle.feature`):

1. **Given** stored events `n1` (kind 1), `a1` (kind 30023), and `p1` (kind 0), **When** a live-filter observation opens for kind 1, **Then** it holds `n1`; **When** the live filter updates to kinds `[1, 30023]`, **Then** it receives one change adding `a1` with no removals and holds `n1` and `a1`; **When** the live filter updates to kind `0`, **Then** it receives one change adding `p1` and removing `n1` and `a1`; **When** closed and `p2` (kind 0) arrives, **Then** it receives no further changes. *(Maps to `FR-007`)*
2. **Given** a fresh `FavaObservations` registry, **Then** `open()` is 0; **When** 2 observations open, **Then** `open()` is 2; **When** the first is closed, **Then** `open()` is 1; **When** the remaining one is dropped, **Then** `open()` is 0. *(Maps to `FR-008`)*

---

### User Story 5 - Project live observations into deduplicated value sets and `Seen`-ordered lists (Priority: P2)

A consumer attaches `mapped(f)` to an observation to maintain a live deduplicated set of extracted values (`values`) that stays quiet when an event replacement produces the same value set, alongside `seen` (`Seen { events, newest, oldest }`) counting each supporting event once and `By::{Count, Newest, Oldest}` ordering values as events arrive and are removed.

**Why this priority**: `mapped`, `Seen`, and `By` are the primitive-level live projection machinery that `fava`'s reactive filters, `fava-follows`, and sorted repost/tag feeds build upon.

**Independent Test**: Attach `mapped` over hashtag extraction to kind-10000 and kind-1 observations; verify union/replacement/removal on `values`, revision stability on identical replacement, per-event deduplication in `Seen`, and `By::Count` / `By::Newest` / `By::Oldest` ordering before and after deletions.

**Acceptance Scenarios** (`crates/fava-observations/tests/features/mapped_and_sorted.feature`):

1. **Given** a `mapped` observation extracting hashtags from kind-10000 events, **When** Alice publishes `["rust", "nostr"]` and Bob publishes `["nostr", "bitcoin"]`, **Then** `values` is `{"bitcoin", "nostr", "rust"}`; **When** Alice replaces her event with the same hashtags `["rust", "nostr"]`, **Then** `values`'s revision does not change; **When** Alice replaces her event with `["nostr", "fava"]`, **Then** `values` becomes `{"bitcoin", "fava", "nostr"}`; **When** Bob deletes his event, **Then** `values` becomes `{"fava", "nostr"}`. *(Maps to `FR-009`)*
2. **Given** a `mapped` observation extracting hashtags from kind-1 events, **When** Alice (t=10, `["nostr", "nostr", "rust"]`), Bob (t=30, `["nostr"]`), Carol (t=20, `["rust"]`), and Dave (t=25, `["nostr"]`) publish notes, **Then** `Seen["nostr"]` is `{events: 3, newest: 30, oldest: 10}` and `Seen["rust"]` is `{events: 2, newest: 20, oldest: 10}`, with `By::Count` and `By::Newest` giving `["nostr", "rust"]`; **When** Bob and Alice delete their notes, **Then** `By::Oldest` gives `["rust", "nostr"]` and `By::Newest` gives `["nostr", "rust"]`. *(Maps to `FR-009`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Direct `fava-events` backfill as one change, cache-applied limits, and unbounded live growth)**: `FavaObservations::observe` MUST backfill directly via `FavaEvents::query` and deliver the backfill as a single `ObservationChange`, letting `fava-events`/the event cache apply each filter's limit (and the 500 default backfill cap), while live arrivals continue to join beyond any backfill limit without evicting earlier matches. `FavaObservations::query` MUST return plain events ordered newest first.
  - Verbatim quotes:
    > "when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable."
    *(2026-10-17 12:43 UTC, `digdig` `48277/transcript^370`)*
    > "fava-observations -> when a new observations is created it's supposed to use fava-events' .query() or whatever the fuck it's called to retrieve a list of events"
    *(2026-10-22 09:55 UTC, `digdig` `48464/transcript^98`)*
    > "of course not!!! a limit:20 means \"give me up to 20 stored events\", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!"
    *(2026-10-21 12:36 UTC, `digdig` `48262/transcript^2654`)*
    > "yes, the backfill is right like that, and also we'll want to cap the backfill (i.e. we don't want to backfill with an unbounded number of events)"
    > "the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.\n\nan explicit limit wins over a hard cap"
    > "the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it"
    *(2026-10-28 13:16–13:29 UTC, `digdig` `48858/transcript^346`, `^452`, `^488`)*

- **FR-002 (Incremental change delivery of plain events without snapshots, relay maps, or relay timestamps)**: Observations MUST deliver incremental `ObservationChange` deltas containing only added/updated `Arc<Event>` values and removed `EventId`s (never empty, no relay provenance map, no relay timestamp, no full flat snapshot rebuild), and MUST retain event IDs rather than full events.
  - Verbatim quotes:
    > "why are the relay-association map cloned? all each observation wants to know is the list of events that are relevant to it; if observation A has a scoped \"give me events only from relay A\" the relay<>event association including relay A is relevant to the fact that the event needs to be provided to the observation, but the relay where it's seen doesn't need to enter the observation list"
    *(2026-10-21 12:16 UTC, `digdig` `48262/transcript^2461`)*
    > "\"Same body with a newer relay timestamp\" => why on fuicking earth would fava-observations CARE about relay timestamp? fava-observerations should not even receive that information"
    *(2026-10-22 09:12 UTC, `digdig` `48262/transcript^3460`)*
    > "\"That copying follows from complete, immutable, flat snapshots after every change\" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer \"yo, this new event arrived\", \"yo, this event id x is deleted, remove it\", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things"
    *(2026-10-22 09:31 UTC, `digdig` `48262/transcript^3547`)*
    > "I think they should keep the event id, but I'm not sure; the \"the cache evicted\" scenario is a corner case that's not worth it unless we prove it's a problem"
    *(2026-10-23 15:32 UTC, `digdig` `48267/transcript^640`)*

- **FR-003 (Replacement semantics: exact-ID retention and single combined change for replaced matches)**: When `fava-events` reports a replacement, an observation whose `ids` filter explicitly names the replaced event ID MUST keep that version with no notification; any other holding observation MUST remove the old event if the new version no longer matches its filter, or deliver ONE `ObservationChange` setting both `added_or_updated` (new event) and `removed` (old event ID) when the new version matches.
  - Verbatim quotes:
    > "the one thing we want to make sure is that if the observer used a specific filter like ids:[1] because it WANTS the event id 1 then, even though event id 1 is older it would not be replaced in the observer.
    > I.e.
    > event 1: kind: 30000, content: 'version 1', tags: [ [ \"t\", \"rust\" ] ]
    > event 2: kind: 30000, content: 'version 2', tags: [ [ \"t\", \"not-rust\" ] ]
    > event 3: kind: 30000, content: 'version 3', tags: []
    > observer 1: { ids: [1] }
    > observer 2: { \"#t\": \"rust\" }
    > observer 3: { \"#t\": \"not-rust\" }
    > observer 4: { kinds:[30000] }
    > when event 1 arrives observer 1, 2 and 4 receive it
    > when event 2 arrives observer 1 is not told anything, observer 2 is told that event 1 was deleted/removed, observer 4 is told that evetn 1 was replaced by event 2
    > when event 3 arrives observer 1 is not told anything, observer 3 is told that event 2 was deleted/removed, observer 4 is told that event 2 was replaced by event 3"
    *(2026-10-16 08:50 UTC, Codex `01a14395-48ee-7860-adb6-e985684bd03c`, `docs/EXPLICIT_REQUIREMENTS.md:1615`)*
    > "For replacements this other rule applies: I have this newer version of that coordinate; does this newer version match your filter? yes? then replace it with this event Y. no? then proceed with the deletion from your list"
    *(2026-10-22 09:31 UTC, `digdig` `48262/transcript^3547`)*
    > "the observation change for a replaced event should set both, AddedOrUpdated(new_event), Removed(old_event_id)"
    *(2026-10-28 12:50 UTC, `digdig` `48858/transcript^110`)*

- **FR-004 (Resolved deletion and NIP-40 expiration remove held events from all observations)**: When `fava-events` reports resolved deletion or expiration IDs (`EventChange::deletes`), `fava-observations` MUST remove those IDs from every holding observation — including exact-ID observations — without performing deletion authorship or expiry resolution itself.
  - Verbatim quotes:
    > "\"deletion and replacement also need their own handling.\" => \"which observations have event X? it no longer exists, remove it.\""
    *(2026-10-22 09:31 UTC, `digdig` `48262/transcript^3547`)*
    > "fava-observations nor its tests are supposed to resolve replacements and deletions itself, that's fava-events job, right?"
    *(2026-10-24 05:09 UTC, `digdig` `48267/transcript^1760`)*
    > "event cache should not return expired events"
    *(2026-10-28 13:46 UTC, `digdig` `48858/transcript^512`)*

- **FR-005 (Same-ID signature updates deliver to holders without rematching)**: When an already-held unsigned event receives a signature under the same event ID, `fava-observations` MUST deliver the signed event in `added_or_updated` to the observations already holding that ID without re-evaluating predicates.
  - Verbatim quotes:
    > "\"Signature changes\" => this doesn't change anything in any observation matching; \"which observations already have event X? ok, here is the newer version of event id X\""
    *(2026-10-22 09:31 UTC, `digdig` `48262/transcript^3547`)*

- **FR-006 (Relay-scoped admission for confirmed and temporary intended relays)**: A relay-scoped observation (`admitted_relays: Some(set)`) MUST admit matching events when an admitted relay is confirmed or currently intended for publishing, MUST admit an already-known event when a newly qualifying relay later reports it, MUST NOT re-notify an observation that already holds the event, and MUST remove unconfirmed exclusive membership when an intended relay is withdrawn while keeping confirmed membership.
  - Verbatim quotes:
    > "1. why does a new relay being added as a source, rebuilds the list of an observation if the items in the list didn't change?"
    *(2026-10-21 12:16 UTC, `digdig` `48262/transcript^2461`)*
    > "if the same EVENT arrives from another relay why on earth would routing and matching still run? If we know we've already tried to match that event (i.e. it's not a new event; it's na event that was known but now has come through a new relay) we would only need to try to match it when 1) the event came from a relay that has an observation that says that only events coming from that relay are accepted by it) and 2) if the observation doesn't already have the event."
    *(2026-10-22 09:12 UTC, `digdig` `48262/transcript^3460`)*
    > "sounds good; let's do it at the event store shared cache in memory"
    *(2026-11-09 11:12 UTC, `digdig` `50744/transcript^458`, approving confirmed + temporary intended relay admission and removal on unconfirmed intention withdrawal)*

- **FR-007 (Live dynamic filter updates and clean observation closure)**: When an observation's `Live<Vec<FilterSnapshot>>` input changes, `fava-observations` MUST refilter the observation in place — preserving still-matching held events, adding newly matched events, and removing no-longer-matching events in one `ObservationChange`, updating `filters()` and `delivered()` — and MUST stop delivery and filter tracking on `close()` or `Drop`.
  - Verbatim quotes:
    > "live authors and kinds fields? why isn't the whole filter live?"
    > "why either a fixed value or a live value? why not always a live value only?"
    *(2026-11-02 11:42–11:43 UTC, `digdig` `48994/transcript^164`, `^186`)*
    > "can't I just do something like … filter.kinds([1, 30023]) and feed automatically becomes correct?"
    *(2026-11-02 12:14 UTC, `digdig` `48999/transcript^112`)*

- **FR-008 (Peekable open observation count)**: `FavaObservations::open()` MUST return the current count of open observations (neither closed nor dropped).
  - Verbatim quotes:
    > "things I thing we should be able to peek\n* total events in event store\n* total connections and subscriptions\n* total known relays\nwe don't need live values if it's hard or has perfromance implications"
    *(2026-11-02 10:02 UTC, `digdig` `49079/transcript^342`)*
    > "1. both, depends on the context"
    *(2026-11-06 11:07 UTC, `digdig` `49079/transcript^492`, confirming both app-opened subscriptions and wire REQs)*

- **FR-009 (Primitive-level live `mapped` value projection, `Seen` tallies, and `By` ordering)**: `mapped(f)` MUST maintain a live deduplicated `Live<BTreeSet<V>>` (`values`) of values extracted from an observation's selected events (not waking readers when the distinct set is unchanged), a `Live<BTreeMap<V, Seen>>` (`seen`) tracking distinct supporting event count (deduplicating repeated values within one event) plus `newest` and `oldest` `created_at` timestamps, and `By::{Count, Newest, Oldest}::order(&seen)` for sorting by most-tagged, most-recently-tagged, or oldest-tagged.
  - Verbatim quotes:
    > "this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!"
    *(2026-11-03 19:19 UTC, `digdig` `49094/transcript^92`, following `^10`)*
    > "the thing `reposted` has, what type is that; would that type have any way of telling us stuff like \"event id x was tagged x times in the events I've seen\", or \"ids were tagged in this order\" -- this would allow someone to decide how to sort the `feed` event, such that we could sort the resulting events by \"most tagged\" or \"most recently tagged\", etc etc"
    *(2026-11-04 15:32 UTC, `digdig` `49094/transcript^3808`)*
    > "these proposal lgtm"
    > "yes, keeing the tag count would be useful for the tagged x times thing"
    *(2026-11-04 16:25 & 17:49 UTC, `digdig` `49094/transcript^4128`, `^4327`, approving `.sorted(By::Count | Newest | Oldest)` and tag counts)*

### Key Entities

- **`FavaObservations`**: Shared observation registry attached to one `FavaEvents` instance via `FavaEvents::on_change`; exposes `observe`, `open`, and `query`.
- **`Observation`**: Handle owning one registered view's lifetime; exposes `filters()`, `delivered()`, and `close()` (also runs on `Drop`).
- **`ObservationChange`**: Single-step delta (`added_or_updated: Items<Arc<Event>>`, `removed: Items<EventId>`) with disjoint IDs and never delivered empty.
- **`Mapped<V>` / `Seen` / `By` / `Witnesses<V>`**: Live value projection (`on_change`, `values`, `seen`, `witnesses`), per-value witness summary (`events`, `newest`, `oldest`), ordering enum (`Count`, `Newest`, `Oldest`), and witness helper (`seen_from_witnesses`) used by higher-level `fava` compositions.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-observations` or encoded in its BDD suite:

- **No top-N refill after deletion ("20 events becomes 19 after deletion, without fetching event 21")**: Pablo rejected deletion-triggered refill as YAGNI on 2026-10-19 (Codex `01a152e2-dbce-7a73-b146-84c23b51e04f`, `docs/EXPLICIT_REQUIREMENTS.md:1830`) and **explicitly chose "Exclude from BDD"** on 2026-10-23 (`48266/transcript^1057`) because it arose from rejecting an agent proposal rather than an unprompted user request. Covered only by unit tests in `src/tests/observations.rs`.
- **Complete immutable flat snapshots rebuilt after every change**: Explicitly rejected 2026-10-22 (`48262/transcript^3547`).
- **Relay-association maps and relay timestamps in observation outputs**: Explicitly rejected 2026-10-21 (`48262/transcript^2461`) and 2026-10-22 (`48262/transcript^3460`).
- **Retaining full `Event` values inside observations & cache-evicted author-check corner case**: Deferred as niche/pragmatism 2026-10-23 (`48267/transcript^640`).
- **Special-casing mixed `ids` + broad filter arrays for replaced versions**: Declined as niche/pragmatism 2026-10-23 (`docs/EXPLICIT_REQUIREMENTS.md` L1494–1497).
- **Per-relay current replaceable versions (relay-specific metadata views)**: Temporarily deferred 2026-11-09 (`docs/specs/observations.md` A24).
- **Relay demand, routing, REQs, EOSE gating, and event/deletion/replacement resolution**: Owned by `fava-subscriptions`, `fava-relay`, `fava-routing`, `fava-events`, and `fava-event-store`, never `fava-observations` (`48277/transcript^306`, `48348/transcript^98`, `48267/transcript^1760`).
- **App-facing `Filter` handle, `FilterInput` / `FilterInput::live`, `LiveQuery`, and set combinators `.union()` / `.without()` / `.intersect()`**: `FilterInput` was deleted 2026-11-03 (`48999/transcript^224`). `Filter`, `LiveQuery`, and `.union()` / `.without()` / `.intersect()` are owned by `fava` (`crates/fava/src/live_query.rs`, `crates/fava/src/live_query/compose.rs`) on top of `fava-observations::mapped`, `Witnesses`, and `seen_from_witnesses` — not by `fava-observations`.
- **Unknown / opaque filter keys**: Deferred for future work 2026-11-03 (`docs/EXPLICIT_REQUIREMENTS.md` L1534).

---

## Flagged Gaps & Underdefined / Agent-Chosen Details *(Not in BDD)*

### Flagged Implementation Gap

1. **`Anchor::of` misses empty `ids`, `authors`, and `kinds` filters (`specs/009-fava-reactivity-and-facade-hygiene`, FR-002)**:
   - *Current code*: `crates/fava-observations/src/routing.rs:25-52` checks only `filter.generic_tags.values().any(BTreeSet::is_empty)` instead of `filter.matches_nothing()`. Any filter with `ids: Some([])`, `authors: Some([])`, or `kinds: Some([])` (such as `Filter::new().kinds(1).authors(fava.current_pubkey())` while logged out) skips `Anchor::Empty` and falls through to `Anchor::Kinds` or `Anchor::Broad`, pulling and rejecting the observation on every matching incoming event.
   - *Planned fix*: Plan `009` updates `Anchor::of` to `if filter.matches_nothing() { return Self::Empty; }`. Not modified in this Track 2 BDD work.

### Underdefined / Agent-Chosen Details *(Covered by Unit Tests, Not BDD)*

1. **`backfill: false` live-only parameter (`lib.rs`)**: Agent-introduced boolean parameter on `observe` for callers that skip stored backfill on start and on refilter.
2. **Bounded 16,384-entry LRU matching computation cache (`routing.rs`, A16)**: Agent performance optimization; eviction only recomputes without changing observable selection.
3. **`Observation::delivered()` `None`/`Some` barrier and no-op equal-filter refilter short-circuit (`lib.rs`, A20)**: Agent-designed coordination for `fava`'s reactive `LiveQuery` gating (`meet.rs`).
4. **Refilter secondary `ids` query for held events outside a new backfill limit or evicted from cache (`selection.rs`, A14)**: Agent mechanism derived from backfill-only limits.
5. **`By::order` tie-breaking by value's `Ord` and `Items<T>` inline first-slot storage**: Agent implementation choices.
6. **Expiry leaving no refill (`docs/specs/observations.md` A9)**: Agent mechanism choice, not an extension of the deletion-only ruling.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-009`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-observations/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode explicitly excluded items (notably no top-N refill after deletion), agent-invented requirements, or out-of-crate responsibilities (`fava-subscriptions`, `fava-relay`, `fava` set combinators).
- **SC-003**: `fava-observations` retains zero dependencies on `fava-subscriptions`, `fava-relay`, `fava-routing`, `fava-publications`, or `fava-event-store` in normal `[dependencies]`.
- **SC-004**: `cargo test -p fava-observations --test bdd`, `rustfmt --edition 2024 --check crates/fava-observations/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-observations --test bdd -- -D warnings` pass cleanly with zero warnings, and `crates/fava-observations/BUILD.bazel` defines the matching `rust_test(name = "bdd", ...)` target.
