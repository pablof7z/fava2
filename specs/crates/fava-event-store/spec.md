# Feature Specification: `fava-event-store`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-event-store`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, cross-checked with `docs/specs/event-store.md`, `docs/specs/events.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-event-store` is the backend-agnostic event-cache contract (`EventCache`, `StoreBackend`) and shared logical cache runtime (`EventStore<B>`) over a supplied physical backend (`fava-event-store-sqlite`, `fava-event-store-memory`, or another adapter).

- **Owns**:
  - Read-visible pending state over asynchronous physical writes (indexed by event ID and coordinate, with per-write submission order so completing an older write preserves newer pending state).
  - Write-boundary ephemeral event exclusion (`is_ephemeral`), as a plain cache rule.
  - Additive same-ID merging of confirmed relays (`EventWithRelays::relays`) and unsigned-to-signed upgrades.
  - Cache query semantics (`EventCache::query`): NIP-01 filter execution over backend + pending state, newest-first ordering, per-filter limits (default cap and explicit-limit precedence), non-completeness after post-read drops, version selection (current version for broad filters; exact stored version for `ids` filters; coordinate deletion cutoffs; hard-deleted exclusion), NIP-40 expiry omission + cleanup delete, and relay admission across confirmed relays and in-memory intended relays.
  - Shared in-memory intended-relay associations (`set_intended_relays` / `intended_relays`), separate from confirmed provenance.
  - Applying supplied deletion markers (`EventChange.mark_deleted`) and undoing unconfirmed publications (`EventCache::stop`).
  - Cache read-failure isolation (`query` returns empty on backend error; metadata and total-count peeks return `None`).
  - Peeking total stored events (`EventCache::count` / `StoreBackend::count`) without assuming backend-specific concepts such as flushing.
- **Does NOT own**:
  - Event ID or Schnorr signature verification, trust judgments, or validation-status wrapper types (`fava-events` verifies at ingest; events leaving the cache are never re-validated).
  - Interpreting kind `5` deletion tags, checking deletion authorship, ranking incoming replaceable versions, scheduling expiry timers, or deciding whether an unpublished event qualifies for `stop` (`fava-events` owns those Nostr rules and supplies resolved `EventChange` / `stop` instructions).
  - Observer multiplexing, live subscriptions, watches, or relay REQ management (`fava-events`, `fava-observations`, `fava-subscriptions`, `fava-relay`).
  - Publication queues, routing, or selecting intended relays (`fava-publications` and `fava-routing` own plans and supply current intended relays to the cache).
  - Physical storage representation, SQLite schema/WAL/transactions/batching, or in-memory LRU eviction (`fava-event-store-sqlite` and `fava-event-store-memory`).
  - Protocol-specific rules (such as NIP-29 group semantics or deferred relay-specific current versions).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-12 18:38 | `digdig` `10871/transcript^21` (`d39dcb3c-b90d-4866-8b0a-331d69a0a26c`) | `nmp` | Ignoring a filter's `limit` on local reads is wrong. |
| 2026-07-13 07:14 | `digdig` `16456/transcript^14341` (`019f57fd-e2a9-74e3-a70b-f807bab3d9df`) | `nmp` | The store knows Nostr's general rules, never protocol-specific ones (no NIP-29 awareness). |
| 2026-08-12 18:05 | `digdig` `17539/transcript^12336` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | No encryption at rest; the user's device database is already trusted. |
| 2026-08-17 15:29 | `digdig` `6937/transcript^54` (`1a41c8d1-2303-4932-9eb3-76e98c9f111d`) | `nmp` | Events leaving the database are never re-validated. |
| 2026-08-18 20:16–20:35 & 2026-08-19 05:49 | `digdig` `9060/transcript^82`, `^84`, `^85`, `^87`, `^102` (`7a5b9745-b2a1-4347-9890-ab3f9812f1c2`) | `nmp` | The database is a cache; delete all `persistence_fault` / faulty-disk protection / crash-restore machinery. |
| 2026-09-01 14:49 | `digdig` `1220/transcript^7999` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | No schema versions; flatten to version 1. |
| 2026-09-06 13:16 | `digdig` `946/transcript^5995` (`01a07332-94ab-7980-830b-cc984a9a8d65`) | `fava-new` | Codebase must stay completely free of database schema migrations, legacy support, or prior-version compatibility. |
| 2026-09-11 12:21–15:42 | `digdig` `794/transcript^8036`, `^8273`, `^8427` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Event cache and ingester are separate; proper NIP-01 filter support; watch belongs in `fava-events`; durability up to each store; ephemeral events never written to cache. |
| 2026-09-15 15:06 | `digdig` `1189/transcript^833` (`01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`) | `fava-new` | Completely remove NIP-50 full-text search from everything. |
| 2026-10-10 09:31 | `digdig` `2716/transcript^1221` (`01a11608-2203-76b7-adb6-4872f2b835b2`) | `fava-new` | Cache owns its own write-eligibility rules (such as skipping ephemeral events); do not enforce them via boundary types like `VerifiedEvent`. |
| 2026-10-13 21:34 | `digdig` `2716/transcript^2444` (`01a11608-2203-76b7-adb6-4872f2b835b2`) | `fava-new` | Cache IO errors never surface on queries or observers; queries return empty on cache errors; errors belong only to cache stats/status. |
| 2026-10-17 11:06 & 12:43–12:48 | `digdig` `48275/transcript^225`, `48277/transcript^370`, `^511` (`01a14395-48ee-7860-adb6-e985684bd03c`) | `fava-new` | Event cache is responsible for returning what it has been given regardless of disk write timing; require a backend + memory LRU; KISS ephemeral write skip. |
| 2026-10-19 05:26 | `digdig` `48528/transcript^63` | `fava-new` | Event cache must never store any ephemeral events (just no-op on write); remove unused `Clock` time machinery. |
| 2026-10-19 06:39 | Codex archive `01a152e2-dbce-7a73-b146-84c23b51e04f` L45–46 & `docs/specs/event-store.md` L771, L787 | `fava-new` | Cache stays focused on read/write/load/save; receives resolved deletions ("told event x is now deleted") and additive event–relay arrivals without prior history reads; indexes pending state by event ID and coordinate. |
| 2026-10-22 09:58 | `digdig` `48463/transcript^10` | `fava-new` | **Supersedes earlier `count(filter)` rulings**: completely delete filter-based event counting (`.count({ some filter ... })` / NIP-45 `COUNT`) from the whole product. |
| 2026-10-23 11:46–19:57 | Claude `/btw` archive `6f7b4939-1cfc-4c6b-9853-a082f046cdee/subagents/agent-awhats-selectionheld-what-9d4f9ea07c680250.jsonl` L70, L121, L134, L153, L162, L166 & `digdig` `48267/transcript^1231`, `^1500` | `fava-new` | `superseded: true` keeps older versions queryable by `ids`; cache owns version selection (current version on broad queries; exact version on `ids`); unfinished publications enter cache and undo on `stop`; fold `CacheWrite` into `EventChange`; confirmed `relays` holds only relays that answered `OK=true` or returned the event on a `REQ` (no relay timestamps, no intended relays persisted). |
| 2026-10-28 13:29–13:46 | `digdig` `48858/transcript^452`, `^488`, `^512` | `fava-new` | Cache applies query limits (default cap ~500, explicit limit wins, newest first); drops expired events (and deletes them) and non-admitted relays; returning fewer than `limit` without re-reading is acceptable. |
| 2026-11-02 10:02 | `digdig` `49079/transcript^278`, `^342` | `fava-new` | Support peeking total events in the event store (non-live is fine); do not put SQLite-specific concepts like `unflushed` on `fava-event-store`. |
| 2026-11-09 | `digdig` `50744/transcript^241`, `^287`, `^372`, `^458` (`01a1bfc8-1d8c-7c52-add0-189d074b9429`) | `fava-new` | Keep temporary intended-relay associations in `fava-event-store`'s shared in-memory cache so relay-restricted reads admit unpublished events intended for those relays, updating as routes stream in. |
| 2026-11-09 | `digdig` `50739/transcript^428`, `^805` | `fava-new` | Defer per-relay current versions; keep generic global latest-`created_at` version selection for now. |
| 2026-11-25 12:23 | `digdig` `50905/transcript^493` (`01a21265-d90a-7800-ab5b-895af0b56847`) | `fava-new` | Storage applies caller-supplied `DeletionTarget` markers (`mark_deleted` on `write`, `unmark` on `stop`) instead of parsing raw kind `5` deletion events. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and owned by `fava-event-store` are encoded in the executable BDD suite (`crates/fava-event-store/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Immediate read visibility of pending writes, metadata, and stop rollbacks (Priority: P1)

A caller submitting resolved changes (`write`) or publication cancellations (`stop`) to `EventStore` reads back accepted events, coordinate state, deletion markers, hard removals, and stop rollbacks immediately—even while the background physical writer is blocked and the underlying backend has not persisted them yet.

**Why this priority**: Pablo explicitly assigned received-record visibility to the event cache regardless of disk flush timing so `fava-events` never duplicates a second searchable store, and approved immediate pending indexing by ID and coordinate plus undo-on-stop for unfinished publications.

**Independent Test**: Wrap `SqliteStoreBackend` in a gated `StoreBackend` that blocks physical writes, submit `write` and `stop` calls, assert `query`, `latest`, `versions`, and `is_deleted` reflect the accepted logical state while the physical backend still reflects prior state.

**Acceptance Scenarios** (`crates/fava-event-store/tests/features/read_visibility.feature`):

1. **Given** physical writes are blocked, **When** the cache accepts event A, **Then** a matching cache query returns event A and the physical backend still lacks event A. *(Maps to `FR-001`)*
2. **Given** physical writes are blocked, **When** the cache accepts replaceable event V1 and then accepts a deletion change that removes V1 and marks V1 deleted for its author, **Then** cache queries omit V1, `latest` still reports V1 as the coordinate's latest rank, `is_deleted` reports true for V1 and its author, and the physical backend still lacks both V1 and the deletion marker. *(Maps to `FR-001`, `FR-005`)*
3. **Given** replaceable versions V1 and V2 and an unconfirmed deletion with ID and coordinate markers are persisted in the backend and physical writes are now blocked, **When** the cache stops the unconfirmed deletion with its markers and stops V2 restoring V1, **Then** `latest` reports V1 as current with no deletion cutoff, `is_deleted` reports false for V1, `versions` contains only V1, and the physical backend still holds V2 and the old deletion marker. *(Maps to `FR-001`, `FR-008`)*

---

### User Story 2 - Ephemeral write exclusion and same-ID additive merging (Priority: P1)

The cache skips ephemeral events at the write boundary so they are never retained or returned by reads while still applying any deletions in the same change, and merges repeated writes of the same event ID by unioning confirmed relays and upgrading an unsigned copy when a signed copy arrives.

**Why this priority**: Ephemeral exclusion is a core cache write-eligibility rule Pablo demanded live once at the cache write boundary, and additive same-ID merging lets `fava-events` forward arrivals without pre-loading relay history.

**Independent Test**: Submit an ephemeral event alongside a `deletes` target and verify the ephemeral event is absent from both logical queries and physical storage while the deletion applies; submit an unsigned copy on relay A and a signed copy on relay B for the same ID and verify one merged `EventWithRelays`.

**Acceptance Scenarios** (`crates/fava-event-store/tests/features/write_eligibility_and_merging.feature`):

1. **Given** an ordinary note N is stored in the cache, **When** the cache receives a change carrying ephemeral kind `20001` event E and deleting N, **Then** querying for E returns empty, the physical backend lacks E after writes drain, and querying for N returns empty. *(Maps to `FR-002`)*
2. **Given** an empty cache, **When** the cache accepts an unsigned copy of note N seen on `wss://one.example` and then accepts a signed copy of note N seen on `wss://two.example`, **Then** querying for N by ID returns one event carrying the signature, the original `created_at`, and confirmed relays `wss://one.example` and `wss://two.example`. *(Maps to `FR-003`)*

---

### User Story 3 - Query ordering, limits, non-completeness, version selection, deletion cutoffs, and expiry (Priority: P1)

`EventCache::query` returns matching events newest first, honors each filter's explicit `limit` (with a 500 default cap for non-ID filters), selects only the current non-deleted version for broad filters while returning exact stored versions for `ids` filters, drops expired events and schedules their deletion, and returns fewer than `limit` without re-reading when post-read filtering removes events.

**Why this priority**: Cache-owned limits, version selection, deletion cutoffs, expiry omission, and non-refilling reads were explicitly moved into `fava-event-store` by Pablo so consumers never re-check or re-filter cached history.

**Independent Test**: Exercise `EventStore::query` against stored notes, replaceable versions, superseded arrivals, coordinate deletion cutoffs, and expired events, asserting returned event IDs, ordering, limit caps, and physical deletion of expired rows.

**Acceptance Scenarios** (`crates/fava-event-store/tests/features/query_semantics.feature`):

1. **Given** notes by `alice` and `bob` with `#t` tags (`"nostr"`, `"rust"`) and a kind `0` profile by `bob` at distinct creation times, **When** querying by `author` + `#t` + `since`/`until`, by `#t` alone, and by a two-filter union (`author` + `since` OR `kind`), **Then** each query returns the exact matching events ordered newest first. *(Maps to `FR-004`)*
2. **Given** 505 ordinary notes with sequential creation times are stored in the cache, **When** querying with no explicit limit, **Then** 500 events are returned in descending time order starting at `505`; **When** querying with explicit limit `3`, **Then** the 3 newest events (`505`, `504`, `503`) are returned; **When** querying with explicit limit `505`, **Then** all 505 events (`505` down to `1`) are returned. *(Maps to `FR-004`)*
3. **Given** replaceable profile V1 at time `1`, newer profile V2 at time `2`, and a late superseded profile V0 at time `0` are stored in the cache, **When** querying by kind `0`, **Then** only V2 is returned; **When** querying by V1's ID or V0's ID, **Then** that exact stored version is returned; **When** V2 is hard-deleted, **Then** neither kind `0` nor V2's ID returns V2 while V1 remains readable by ID. *(Maps to `FR-005`)*
4. **Given** replaceable profile V1 at time `1`, a coordinate deletion cutoff at time `4`, and a stopped profile V3 at time `5` leaving no current pointer, **When** querying by kind `0`, **Then** no events are returned, while querying by V1's ID still returns V1. *(Maps to `FR-005`)*
5. **Given** the backend holds an expired note at time `3`, a live note at time `2`, and an older live note at time `1`, **When** querying with explicit limit `2`, **Then** only the live note at time `2` is returned (fewer than `2`, without re-reading to fill the vacated slot) and the expired note is deleted from the backend. *(Maps to `FR-004`, `FR-006`)*

---

### User Story 4 - Relay-restricted queries with confirmed and in-memory intended relays (Priority: P1)

A relay-restricted query (`admitted_relays: Some(...)`) returns events confirmed on at least one of those relays or currently associated with one via in-memory intended relays, keeping intended relays separate from confirmed `EventWithRelays::relays` and never persisting intended associations across reopen.

**Why this priority**: Pablo explicitly chose the shared in-memory intended-relay association in `fava-event-store` so optimistic publications appear in relay-restricted reads while preserving confirmed-only provenance on disk.

**Independent Test**: Write an unconfirmed event, verify unrestricted (`None`) vs restricted (`Some(...)`) reads, update intended relays, confirm a relay, clear intended relays, and reopen `EventStore` over the same backend while asserting broad relay-restricted query results and `EventWithRelays::relays`.

**Acceptance Scenarios** (`crates/fava-event-store/tests/features/relay_admission.feature`):

1. **Given** an unconfirmed note N stored with no confirmed relays, **When** querying without relay restriction, **Then** N is returned with empty confirmed relays, while querying restricted to `wss://a.example` or to an empty relay set returns empty; **When** N's intended relays are set to `wss://a.example`, **Then** broad querying restricted to `wss://a.example` returns N with empty confirmed relays while `wss://b.example` does not; **When** N's intended relays are replaced with `wss://b.example`, **Then** `wss://b.example` admits N and `wss://a.example` no longer does; **When** N is confirmed on `wss://a.example` and intended relays are cleared, **Then** `wss://a.example` returns N with confirmed relay `wss://a.example` and `wss://b.example` does not; **When** `wss://b.example` is set as intended again and the store is reopened on the same backend, **Then** `wss://a.example` still returns N while `wss://b.example` and `intended_relays` are empty. *(Maps to `FR-007`)*

---

### User Story 5 - Cache read failure isolation and total stored event peek (Priority: P2)

Backend read errors never surface as errors on queries (queries return empty; metadata and peek calls return `None`), and callers can peek the backend's total stored event count excluding ephemeral events.

**Why this priority**: Pablo explicitly ruled that cache IO failures must never leak error paths into queries or observers, and asked for a non-live total event count peek that does not assume SQLite-specific flushing on the shared trait.

**Independent Test**: Run `EventStore` over a failing backend stub and verify empty query results and `None` metadata/count peeks; run `EventStore` over a gated backend to verify `count()` reflects backend-applied non-ephemeral events only.

**Acceptance Scenarios** (`crates/fava-event-store/tests/features/failure_isolation_and_total_peek.feature`):

1. **Given** a cache whose physical backend fails all reads, **When** querying for events and reading `latest`, `versions`, `is_deleted`, and `count`, **Then** `query` returns empty and `latest`, `versions`, `is_deleted`, and `count` each return `None`. *(Maps to `FR-009`)*
2. **Given** an empty cache with blocked physical writes, **When** an ephemeral event and an ordinary note are written, **Then** `count` reports `Some(0)` while writes are blocked and `Some(1)` after the physical writer completes. *(Maps to `FR-002`, `FR-010`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Immediate read visibility of pending writes, indexed by key)**: `EventStore` MUST make accepted writes (`write` and `stop`) immediately readable through `query`, `latest`, `versions`, and `is_deleted` independently of physical write completion, indexing pending state by event ID and coordinate so older write completions never erase newer pending updates.
  - Verbatim quotes:
    > "It's the responsibility of the event cache to provide what it has been given, regardless of when/how often it writes to disk -- we want to avoid duplicating a \"what events do you have that match this filter\" in both the event cache implementation and also in fava-events"
    *(2026-10-17 12:43 UTC, `digdig` `48277/transcript^370`, `01a14395-48ee-7860-adb6-e985684bd03c`)*
    > "\"Seeing unsaved updates is necessary. Searching the queue isn’t. The cache should index pending state by event ID and coordinate\" => Agreed"
    *(2026-10-19, `docs/specs/event-store.md` L787, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*

- **FR-002 (Write-boundary ephemeral event exclusion)**: `EventStore::write` MUST skip ephemeral events (`20000..30000`) before enqueueing them to pending state or any physical backend so reads never return them and backends never persist them, while still applying any `deletes` or `mark_deleted` in the same change. Eligibility MUST be a plain cache rule, not enforced by a validation-status type.
  - Verbatim quotes:
    > "ok, how about we KISS and we just avoid writing any ephemeral event on the event store code, that way reads always come in empty for 2xxxx events?"
    *(2026-10-17 11:06 UTC, `digdig` `48275/transcript^225`)*
    > "1. the event cache should never ever ever store ANY ephemeral events, there's no need at all to have any code other nooping when it receives a \"save this event to the cache\" (i.e. check if it's ephemeral, if it is, skip it)"
    *(2026-10-19 05:26 UTC, `digdig` `48528/transcript^63`)*
    > "It's the cache's role to decide what qualifies as an event it should cache. For example the event cache should also not store ephemeral events; does that mean that you will want to make the type instead of VerifiedEvent make it VerifiedEventThatIsNotEphemeral? No, that would be ridiculous."
    *(2026-10-10 09:31 UTC, `digdig` `2716/transcript^1221`, `01a11608-2203-76b7-adb6-4872f2b835b2`)*

- **FR-003 (Additive same-ID merging & confirmed-only provenance)**: Repeated writes of the same event ID MUST union confirmed relays (`EventWithRelays::relays`) and upgrade an unsigned copy when a signed copy arrives, without altering `created_at` and without requiring callers to pre-load relay history. Confirmed relays record only relays that accepted the event (`OK=true`) or returned it on a `REQ`.
  - Verbatim quotes:
    > "the other thing I was thinking is that we shouldn't check \"does the event cache have this event\"; we should just tell the event cache \"this event exists\" and when it comes from different relays it doesn't matter ... fava-events shouldn't need to know apriori \"in which elays has this event been seen?\" before sending it to the event cache, it just always sends it to the cache"
    *(2026-10-19 06:39 UTC, Codex archive `01a152e2-dbce-7a73-b146-84c23b51e04f` L46)*
    > "right, where we saw the event is added in a different table, right? good, the event doesn't need to \"update its timestamp\", not sure why that would be the case we say \"event id X arrived\" -- the timestamp (created_at) doesn't change; the event id hashes it."
    *(2026-10-19, `docs/specs/event-store.md` L771, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*
    > "why? we should not persist the \"inteded for relay x\" on the cache; on the event cache we only associate event<>relay with where it was published (\"EVENT\" responds with OK=true) or seen (i.e. event returned on a REQ)."
    *(2026-10-23 19:57 UTC, `digdig` `48267/transcript^1500`)*

- **FR-004 (NIP-01 query ordering, cache-owned limits, and non-completeness)**: `EventCache::query` MUST honor NIP-01 filter semantics (`ids`, `authors`, `kinds`, single-letter tags, `since`, `until`, multi-filter OR union) and return matches newest first (`created_at` descending), applying each filter's `limit` inside the cache (defaulting non-ID filters to `DEFAULT_QUERY_LIMIT`, with an explicit `limit` winning even when larger). Dropping non-current, expired, or non-admitted events after a limited backend read MAY return fewer than `limit` without re-reading.
  - Verbatim quotes:
    > "fix 124 -- I don't know \"collection-window\" work is, but clearly ignoring limit is wrong"
    *(2026-07-12 18:38 UTC, `digdig` `10871/transcript^21`, `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`)*
    > "indexes for event cache stores should support the valid nip-01 filters such that it can search over the cache based on any filter like ids, #<single-letter-tag>, authors, since, until, etc\n\nThis needs PROPER SUPPORT at the store level, not a hack."
    *(2026-09-11 12:21 UTC, `digdig` `794/transcript^8036`, `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`)*
    > "the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.\n\nan explicit limit wins over a hard cap"
    *(2026-10-28 13:29 UTC, `digdig` `48858/transcript^452`)*
    > "the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it"
    *(2026-10-28 13:29 UTC, `digdig` `48858/transcript^488`)*
    > "it's ok for the event cache to return less on these cases; doesn't need to be perfect -- it should not send invalid events that don't match because of expiration/wrong relays, but the event cache's query is not a hard guarantee that if you ask for x and you get < x that there are no more events."
    *(2026-10-28 13:46 UTC, `digdig` `48858/transcript^512`)*

- **FR-005 (Cache-owned version selection & supplied deletion visibility)**: `EventCache::query` MUST return only a coordinate's current version (excluding superseded versions and versions at or before the coordinate's deletion cutoff) for filters that do not name `ids`, and MUST return the exact stored version for filters naming `ids`. Hard-deleted events (`EventChange.deletes`) MUST be absent from all queries. Storage MUST apply caller-supplied `DeletionTarget` markers (`EventChange.mark_deleted`) without parsing raw deletion events.
  - Verbatim quotes:
    > "1. yes, the superseded: true would be necessary so that querying via ids filter would work when querying for something that's older; yeah, good addition"
    *(2026-10-23 11:46 UTC, Claude `/btw` archive `6f7b4939-1cfc-4c6b-9853-a082f046cdee/subagents/agent-awhats-selectionheld-what-9d4f9ea07c680250.jsonl` L70)*
    > "the cache is expected to send only the latest known event, the only possible reconciliation there could be would be if the cache sends one and the publications sends another one ... the cache is expected to resolve this on its own."
    *(2026-10-23 15:15 UTC, Claude `/btw` archive `6f7b4939` L134, `docs/specs/events.md` L994–996)*
    > "for delete events -> retrieve the tagged events from the cache, if found, determine and apply deletions, the event cache is told \"mark event id x\" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told \"event x is now deleted\")"
    *(2026-10-19 06:39 UTC, Codex archive `01a152e2-dbce-7a73-b146-84c23b51e04f` L45)*
    > "ok, implement the plan using whatever speckkit command is needed"
    *(2026-11-25 12:23 UTC, `digdig` `50905/transcript^493`, authorizing `specs/003-fava-event-deletion-markers/plan.md`)*

- **FR-006 (NIP-40 expiry exclusion and cleanup on query)**: `EventCache::query` MUST never return an event expired at the current wall clock (`expiration < Timestamp::now()`) and MUST submit a delete change for any expired event it finds so it does not linger in storage.
  - Verbatim quotes:
    > "that said, yes, event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?)"
    *(2026-10-28 13:46 UTC, `digdig` `48858/transcript^512`)*

- **FR-007 (Relay admission across confirmed and in-memory intended relays)**: When `admitted_relays` is `Some(relays)`, `EventCache::query` MUST admit only events confirmed on at least one relay in `relays` OR listed in the shared in-memory `intended_relays` map for at least one relay in `relays`. Intended relays MUST stay in memory, replace non-additively via `set_intended_relays`, never appear in `EventWithRelays::relays`, and never persist across store reopen.
  - Verbatim quotes:
    > "I mean the obvious thing is tht we want the event cache to know that the event WILL be published to relayA while that's is still something that we want to do. I.e. the event cache would need to mark in some way similar to how we associate 'event id x was seen on relay x' but that means 'event id x will be sent to relay x' ? something like that."
    *(2026-11-09, `digdig` `50744/transcript^287`, `01a1bfc8-1d8c-7c52-add0-189d074b9429`)*
    > "sounds good; let's do it at the event store shared cache in memory"
    *(2026-11-09, `digdig` `50744/transcript^458`, `01a1bfc8-1d8c-7c52-add0-189d074b9429`)*
    > "and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events."
    *(2026-10-28 13:46 UTC, `digdig` `48858/transcript^512`)*

- **FR-008 (Undoing an unconfirmed publication via `stop`)**: `EventCache::stop(stopped, restored, unmark)` MUST hard-delete `stopped`, remove the supplied `DeletionTarget` markers (clearing a coordinate cutoff only when equal to the supplied timestamp), and move the coordinate's pointer to `restored` (or clear it when `None`) only if the pointer currently names `stopped.id`.
  - Verbatim quotes:
    > "\"and the cache would need a way to retract it.\" deleting an event from the cache that has no relays backing it => hard-delete.... easy."
    *(2026-10-23 15:21 UTC, Claude `/btw` archive `6f7b4939` L153)*
    > "alice publishes event 1\nimmediately goes in the event cache with relays = [] -> this is what makes event 1 show up on the observations that match it\nthe event starts being published to relay 1\nmeanwhile alice stops the publishing of event 1, fava-events tells this stoppage to the event cache: the event cache sees event 1 is on 0 relays: hard deletes it -> observers are notified to remove event 1"
    *(2026-10-23 15:27 UTC, Claude `/btw` archive `6f7b4939` L162, confirmed L166 "yes, the small fix is right" and `digdig` `48267/transcript^1231` "one type, fold it")*

- **FR-009 (Failure isolation on cache reads)**: Backend IO failures MUST NOT surface errors through `EventCache::query` (which MUST return an empty `Vec`) or panic; targeted metadata and peek reads (`latest`, `versions`, `is_deleted`, `count`) MUST return `None` on backend failure (distinct from `Some(default)` / `Some(false)` for successful absence).
  - Verbatim quotes:
    > "no errors surface anywhere on queries, observer, etc, nothing like that; only whatever mechanism exists to stats and status of the cache surface errors; but queries and stuff like that just returns empty when there are errors on the event cache\n\nKISS"
    *(2026-10-13 21:34 UTC, `digdig` `2716/transcript^2444`)*

- **FR-010 (Peeking total stored events)**: `EventCache::count` and `StoreBackend::count` MUST report the total number of events stored in the backend on demand (`Option<u64>` / `Result<u64, Self::Error>`), without adding backend-specific concepts (such as SQLite's unflushed write count) to the shared `fava-event-store` contract.
  - Verbatim quotes:
    > "for example fava-event-store getting an \"unflushed\" assumes all event stores would have such a \"flushing\" concept; that's specific to the sqlite one\n\nthings I thing we should be able to peek\n\n* total events in event store\n* total connections and subscriptions\n* total known relays\n\nwe don't need live values if it's hard or has perfromance implications"
    *(2026-11-02 10:02 UTC, `digdig` `49079/transcript^342`)*

### Key Entities

- **`EventCache`**: Logical cache trait implemented by `EventStore<B>` (`query`, `latest`, `versions`, `is_deleted`, `count`, `set_intended_relays`, `intended_relays`, `write`, `stop`).
- **`StoreBackend`**: Physical storage trait implemented by adapters (`fava-event-store-sqlite`, `fava-event-store-memory`, test stubs) with `write`, `stop`, `read`, `latest`, `is_deleted`, `count`.
- **`EventStore<B>`**: Cloneable logical cache runtime combining one background physical writer thread, an indexed in-memory `Pending` overlay, and an in-memory `intended_relays` map.
- **`EventWithRelays`** (`fava-event-model`): Pairs an `Arc<Event>` (`EventWithRelays::event`) with its confirmed `relays: BTreeSet<RelayUrl>`.
- **`EventChange`** (`fava-event-model`): Resolved storage instruction carrying optional `event`, `superseded`, `deletes`, and `mark_deleted` (`DeletionTarget`).
- **`CoordinateState`** (`fava-event-model`): Compact coordinate metadata (`latest: Option<EventRank>`, `deleted_before: Option<Timestamp>`).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-event-store` or encoded in its BDD suite:

- **Disk-fault / `persistence_fault` / crash-recovery / write-rescue machinery**: Explicitly rejected 2026-08-18 (`9060/transcript^82`, `^84`, `^85`, `^87`) and 2026-08-19 (`9060/transcript^102`: *"the database is just a fucking cache for the most part.., thats why fault tolerance is not important!"*).
- **Database schema versions, migrations, or prior-version backwards compatibility**: Explicitly forbidden 2026-09-01 (`1220/transcript^7999`) and 2026-09-06 (`946/transcript^5995`).
- **Filter-based event counting (`.count(filters)` / NIP-45 `COUNT`)**: Deleted across the entire product 2026-10-22 (`48463/transcript^10`), superseding the earlier 2026-09-11/12 and 2026-10-10 keep-`count` rulings. Distinct from the parameterless `EventCache::count() -> Option<u64>` total-events peek requested 2026-11-02 (`49079/transcript^342`).
- **NIP-50 full-text `search`**: Completely removed 2026-09-15 (`1189/transcript^833`).
- **Encryption at rest**: Rejected 2026-08-12 (`019ff043-f015-7fc3-a279-7a78f67a3c6e`).
- **Re-validating events on read or `VerifiedEvent` type-level write guards**: Rejected 2026-08-17 (`1a41c8d1-2303-4932-9eb3-76e98c9f111d`) and 2026-10-10 (`01a11608-2203-76b7-adb6-4872f2b835b2`).
- **`Clock` / `SystemClock` / `ManualClock` time abstraction**: Removed 2026-10-19 (`48528/transcript^63`); `query` reads `Timestamp::now()` directly.
- **Per-relay observation timestamps (`seen_at` / `observed_at`) and persisted intended-relay flags**: Removed 2026-10-23 (`48267/transcript^1500`); intended relays live only in memory (`50744/transcript^458`).
- **`CacheWrite`, `EventRecord`, `EventFacts`, `CacheRead`, `Feed`, `add_source`, `has_event_id`, `save` returning `Changes` / commit numbers**: Folded or deleted between 2026-09-14 and 2026-11-01 (`docs/specs/event-store.md` A2, A36, A45, A48, A50).
- **Backend-specific diagnostics (such as `unflushed`) on the shared `fava-event-store` trait**: Rejected 2026-11-02 (`49079/transcript^342`).
- **Protocol-specific logic (e.g., NIP-29) and deferred per-relay current versions**: Rejected 2026-07-13 (`019f57fd`) and deferred 2026-11-09 (`50739/transcript^428`, `^805`).
- **`fava-events` responsibilities**: Kind `5` deletion tag parsing, deletion authorship checks, replaceable version ranking, expiry timer scheduling, signature verification, and observer delivery belong in `fava-events` specs and BDD, not `fava-event-store`.

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors exist in `crates/fava-event-store/src/lib.rs` (covered by integration tests in `crates/fava-event-store/tests/read_visible.rs`) or remain open in `docs/specs/event-store.md`, and were chosen by agents rather than specified by Pablo:

1. **Exact `DEFAULT_QUERY_LIMIT` constant (`500`) and `ids`-filter default limit (`docs/specs/event-store.md` A49)**:
   - *Current code*: `DEFAULT_QUERY_LIMIT = 500`; a filter without `limit` naming `ids` defaults to `ids.len()` instead of `500`, and when every filter names `ids`, `query` skips `latest()` lookups and scans only those IDs in pending state.
   - *Provenance*: Pablo said *"500 or something like that"* (`48858/transcript^452`). The exact number `500` and the `ids.len()` fast path are agent decisions (A49, A50).
2. **Tie-breaker order (`created_at` descending, then `id` ascending) (`docs/specs/event-store.md` A13, A49)**:
   - *Current code*: `EventStore::query` and `versions` break equal-`created_at` ties by ascending `EventId`.
   - *Provenance*: Agent-chosen Nostr convention (A13); Pablo asked for newest-first (`48858/transcript^452`).
3. **Cache stats/status error reporting surface (`2716/transcript^2444` & `49079/transcript^278`, `^342`)**:
   - *Current code*: `EventStore::query` silently returns empty and metadata/peek calls return `None` on backend failure, while `EventStore` currently exposes no public error-counter or status-peek method (even though `README.md` L61-62 still mentions *"is counted"* and *"diagnostics"*).
   - *Open question / gap*: `crates/fava-event-store/README.md` mentions failure diagnostics/counting that `crates/fava-event-store/src/lib.rs` no longer implements (no `read_failures` counter exists on `EventStore`). Decide whether to remove the stale README mention or expose a status surface.
4. **Query taking `admitted_relays: Option<&BTreeSet<RelayUrl>>` instead of `Scope` (`docs/specs/event-store.md` A3)**:
   - *Current code*: `EventCache::query` receives only `admitted_relays`, not `Scope`.
   - *Provenance*: On 2026-09-11 Pablo thought the store should use the same scope; agents narrowed the parameter to `admitted_relays` (`docs/specs/event-store.md` A3).
5. **What `EventCache::count()` counts during queued writes and for replaced/unfound-expired rows (`docs/specs/event-store.md` A52)**:
   - *Current code*: `EventStore::count()` forwards directly to `StoreBackend::count()`, omitting queued unflushed writes while counting retained replaced versions and not-yet-discovered expired rows.
   - *Provenance*: Agent design decision in A52 following Pablo's 2026-11-02 *"we don't need live values if it's hard or has perfromance implications"* (`49079/transcript^342`).
6. **`EventCache::versions(coordinate)` returning replaced versions and `stop` pointer/cutoff guards (`docs/specs/event-store.md` A47, A48, A55)**:
   - *Current code*: `versions` returns every stored version of a coordinate, newest first, so `fava-events` can pick a `restored` version when stopping an unconfirmed replacement; `stop` only moves the coordinate pointer when it currently names `stopped.id` (`if_current`), and only clears a coordinate deletion cutoff when it equals the target's `before` (`Uncut(at)`).
   - *Provenance*: Agent mechanism for undo-on-stop (A47, A48, A55); earlier on 2026-09-04 Pablo declined exposing old replaced versions as an app feature (`docs/specs/event-store.md` L216).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-010`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-event-store/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, `fava-events` rules (signature verification, kind `5` parsing, authorship checks, coordinate ranking), or backend-specific internals.
- **SC-003**: `fava-event-store` remains backend-agnostic, with zero dependencies on `fava`, `fava-events`, `fava-event-store-sqlite`, `fava-event-store-memory`, or any protocol crate in `[dependencies]`.
- **SC-004**: `cargo test -p fava-event-store --test bdd` and `cargo test -p fava-event-store` pass cleanly with zero skipped scenarios.
