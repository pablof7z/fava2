# Feature Specification: `fava-event-store-memory`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-event-store-memory`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, cross-checked with `docs/specs/event-store.md` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-event-store-memory` is the volatile, in-memory `fava_event_store::StoreBackend` adapter (`MemoryStoreBackend`) backed by a single configurable-capacity LRU.

- **Owns**:
  - Configurable bounded LRU capacity (`MemoryStoreBackend::new(capacity)`) where retained events, coordinate state, and author-qualified deletion markers all share one eviction budget and nothing is retained outside that LRU.
  - Eviction of least-recently-used entries when capacity is exceeded, with read recency promotion on matching `read`, `latest`, and `is_deleted` calls so active entries remain cached ahead of idle ones.
  - Shared retained state across cloned `MemoryStoreBackend` handles (`Arc<Mutex<LruCache<...>>>`) so writes, stops, and evictions on one handle are visible through its clones.
  - Physical `StoreBackend` contract in memory:
    - NIP-01 `FilterSnapshot` matching (`ids`, `authors`, `kinds`, single-letter tags, `since`, `until`, multi-filter OR union), selecting up to each filter's `limit` newest matches (`created_at` descending).
    - Additive same-ID merging (`merge`: unioning confirmed relays and upgrading an unsigned copy when a signed copy arrives without changing `created_at`).
    - Applying caller-supplied coordinate pointers (`pointer(change)`, skipped when `superseded: true`), author-qualified `DeletionTarget::Id` markers, maximum `DeletionTarget::Coordinate` cutoffs, hard removals (`change.deletes`) leaving separately retained metadata intact, and `stop` rollbacks (hard-deleting `stopped`, restoring/clearing the pointer only when it names `stopped.id`, and removing supplied `unmark` targets with exact-equality cutoff clearing).
    - Event-only total count peek (`count()`), counting retained event entries without counting coordinate records or deletion markers and without refreshing LRU recency.
- **Does NOT own**:
  - Persistence across restarts, disk I/O, SQLite schemas/WAL/transactions/batching, or schema migrations (`fava-event-store-sqlite`).
  - Asynchronous writer thread, read-visible pending write overlay, write-boundary ephemeral exclusion (`is_ephemeral`), default 500 query limit, NIP-40 expiry omission/cleanup, in-memory `intended_relays`, relay admission filtering, or broad-query coordinate version selection (`fava-event-store`).
  - Signature/ID verification, kind `5` deletion tag parsing, deletion authorship checks, replaceable version ranking, or observer delivery (`fava-events`, `fava-observations`).
  - Any separate unbounded history/metadata table, archival retention, or second eviction policy outside the single LRU.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-12 18:38 | `digdig` `10871/transcript^21` (`d39dcb3c-b90d-4866-8b0a-331d69a0a26c`) | `nmp` | Store reads must honor a filter's `limit`. |
| 2026-09-11 12:21 | `digdig` `794/transcript^8036` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Event cache adapters own storage and proper NIP-01 filter support (`ids`, single-letter tags, `authors`, `since`, `until`), separate from `fava-events`. |
| 2026-09-14 20:01–20:04 | `digdig` `1187/transcript^380`, `^391` (`01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`) | `fava-new` | Temporarily removed the earlier memory and redb adapters ("sqlite only for now, once things prove to work we'll reintroduce other store engines"). Superseded 2026-10-09 & 2026-10-17 for the LRU-only memory adapter. |
| 2026-10-09 11:23 | `digdig` `18944/transcript^8` | `fava-new` | Proposed an in-memory event cache adapter for testing and disposable apps backed by a configurable LRU. |
| 2026-10-09 11:44 | `digdig` `18944/transcript^131` | `fava-new` | Strictly bounded scope: *"no, it only has an LRU, stop expanding the fucking scope! KISSS!"* — nothing retained outside the single LRU. |
| 2026-10-17 10:20 | `digdig` `2716/transcript^8131` (`01a11608-2203-76b7-adb6-4872f2b835b2`) | `fava-new` | Proposed making the event cache store always present, using a simple in-memory LRU when cross-restart persistence is not wanted. |
| 2026-10-17 12:48 | `digdig` `48277/transcript^511` (`01a14395-48ee-7860-adb6-e985684bd03c`) | `fava-new` | Selected *"Require backend + LRU (Recommended)"*, settling the configurable in-memory LRU adapter as a shipped backend alongside SQLite. |
| 2026-10-19 06:39 | Codex archive `01a152e2-dbce-7a73-b146-84c23b51e04f` L45–46 & `docs/specs/event-store.md` L771 | `fava-new` | Event cache backends apply resolved deletions (never re-parsing deletion events) and additive event–relay associations without altering `created_at` or requiring callers to pre-load relay history. |
| 2026-10-23 11:46–15:21 | Claude `/btw` archive `6f7b4939-1cfc-4c6b-9853-a082f046cdee/subagents/agent-awhats-selectionheld-what-9d4f9ea07c680250.jsonl` L70, L153 | `fava-new` | `superseded: true` retains older replaceable versions for `ids` queries without overwriting the coordinate pointer; unconfirmed publications retract via hard-delete (`stop`). |
| 2026-10-28 13:23 | `digdig` `48858/transcript^452` | `fava-new` | Cache reads return the newest matches up to each filter's limit. |
| 2026-11-02 10:02 | `digdig` `49079/transcript^342` | `fava-new` | Support peeking total events in the event store across all backends without assuming SQLite-specific flushing concepts. |
| 2026-11-03 14:10–14:12 | `digdig` `49112/transcript^1088`, `^1113` | `fava-new` | Confirmed capacity is specific to the in-memory store (`memory-store.capacity`), not a shared `fava-event-store` or SQLite property. |
| 2026-11-06 | Claude archive `9417d933-227f-4a70-a9e7-fac540112da7` (`docs/EXPLICIT_REQUIREMENTS.md` L5236) | `fava-new` | Placed the crate under `crates/event-store/memory` to match the backend-family layout. |
| 2026-11-25 12:23 | `digdig` `50905/transcript^493` (`01a21265-d90a-7800-ab5b-895af0b56847`) | `fava-new` | Storage backends apply caller-supplied `DeletionTarget` markers (`mark_deleted` on `write`, `unmark` on `stop`). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and owned by `fava-event-store-memory` are encoded in the executable BDD suite (`crates/event-store/memory/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Configurable bounded LRU eviction with recency refresh (Priority: P1)

A caller opens `MemoryStoreBackend` with a fixed capacity, writes events and metadata into it, and observes least-recently-used eviction across a single shared LRU budget with nothing retained outside the LRU; reading a retained event refreshes its recency so idle entries evict first.

**Why this priority**: A single configurable LRU with complete eviction and no unbounded side maps is the entire defining scope Pablo set for `fava-event-store-memory` on 2026-10-09 and 2026-10-17.

**Independent Test**: Open `MemoryStoreBackend::new` with capacity 1 and capacity 2, write events and deletion markers past capacity, read an older event to refresh its recency, and assert which entries remain readable and which are completely forgotten.

**Acceptance Scenarios** (`crates/event-store/memory/tests/features/lru_eviction_and_clones.feature`):

1. **Given** a memory backend with capacity `2`, **When** notes `A`, `B`, and `C` are written in order, **Then** reading by ID for `A` returns empty, reading by ID for `B` returns `B`, reading by ID for `C` returns `C`, and `count` is `2`. *(Maps to `FR-001`, `FR-007`)*
2. **Given** a memory backend with capacity `2`, **When** notes `A` and `B` are written, note `A` is read by ID, and note `C` is written, **Then** reading by ID for `A` returns `A`, reading by ID for `B` returns empty, and reading by ID for `C` returns `C`. *(Maps to `FR-001`, `FR-002`)*
3. **Given** a memory backend with capacity `1`, **When** deletion `D` by `alice` marks note `T` deleted for `alice`, **Then** `is_deleted` is `true` for `(T, alice)` and `false` for `(T, bob)`; **When** note `N` is then written, **Then** `is_deleted` for `(T, alice)` becomes `false` (evicted and forgotten) and reading by ID for `N` returns `N`. *(Maps to `FR-001`)*

---

### User Story 2 - Shared retained state across cloned backend handles (Priority: P1)

A caller clones a `MemoryStoreBackend` handle (as `EventStore::new` does between its writer thread and reader path) so writes, recency updates, counts, and LRU evictions on one handle are immediately visible through its clones.

**Why this priority**: `EventStore<B>` requires `B: StoreBackend + Clone` and splits writes onto a cloned writer handle while reading from the original handle; clones must share one in-memory LRU state.

**Independent Test**: Construct a `MemoryStoreBackend` of capacity `2` and clone it, interleave writes and reads across both handles, trigger an eviction from the clone, and assert both handles observe the same retained and evicted entries.

**Acceptance Scenarios** (`crates/event-store/memory/tests/features/lru_eviction_and_clones.feature`):

1. **Given** a memory backend with capacity `2` and a cloned handle, **When** the backend writes note `A`, the clone writes note `B`, the backend reads `B` by ID, and the clone reads `A` by ID, **Then** the clone reads `A`, the backend reads `B`, and the clone reports `count` of `2`; **When** the clone writes note `C`, **Then** the backend sees `B` evicted while `A` and `C` remain readable. *(Maps to `FR-002`, `FR-003`, `FR-007`)*

---

### User Story 3 - NIP-01 filter matching, per-filter limits, and additive same-ID relay merging (Priority: P1)

A caller queries `MemoryStoreBackend::read` with NIP-01 filters (`ids`, `authors`, `kinds`, single-letter tags, `since`, `until`, `limit`, and multi-filter unions) and writes repeated copies of the same event ID from different relays, receiving the newest `limit` matches per filter and merged confirmed relays with unsigned-to-signed upgrades.

**Why this priority**: Every `StoreBackend` must implement the NIP-01 read and additive same-ID write contract so `EventStore<MemoryStoreBackend>` behaves identically to persistent adapters for tests and non-persistent apps.

**Independent Test**: Write tagged notes and a profile into `MemoryStoreBackend`, read with combined filters, limits (`2`, `0`), and multi-filter union; write an unsigned copy on relay one followed by a signed copy on relay two and assert one merged signed event with both relays and unchanged `created_at`.

**Acceptance Scenarios** (`crates/event-store/memory/tests/features/matching_and_merging.feature`):

1. **Given** a memory backend with capacity `16` holding notes `N1`–`N3` by `alice` tagged `#t = "nostr"` at times `1`–`3`, note `N4` by `bob` tagged `#t = "rust"` at time `4`, and profile `P1` by `bob` at time `5`, **When** reading notes by `alice` tagged `#t = "nostr"` from time `1` to `3` with limit `2`, reading with limit `0`, and reading the union of kind `0` and `N1` by ID, **Then** the limited tag read returns `{N3, N2}`, limit `0` returns empty, and the union returns `{P1, N1}`. *(Maps to `FR-004`)*
2. **Given** a memory backend with capacity `8`, **When** an unsigned copy of note `N` at time `10` from `wss://one.example` is written and then a signed copy of note `N` at time `10` from `wss://two.example` is written, **Then** reading by ID for `N` returns one signed event at time `10` with confirmed relays `wss://one.example` and `wss://two.example`, and `count` is `1`. *(Maps to `FR-005`, `FR-007`)*

---

### User Story 4 - Supplied coordinate pointers, deletion markers, stop rollbacks, and event-only counts (Priority: P1)

`MemoryStoreBackend` applies caller-supplied coordinate pointers (respecting `superseded: true`), stores author-qualified ID deletion markers and monotonic coordinate deletion cutoffs without parsing raw deletion events, keeps metadata intact when event rows are hard-deleted, rolls back unconfirmed writes on `stop`, and counts only stored event entries.

**Why this priority**: `fava-events` and `fava-event-store` rely on every `StoreBackend` to retain supplied pointers, deletion markers, and stop rollbacks accurately and report stored event totals without counting metadata entries.

**Independent Test**: Write replaceable versions including a superseded arrival, apply a deletion change with hard delete + ID and coordinate markers, verify `latest`, `is_deleted`, and `count`, then exercise `stop` on non-matching and matching cutoffs and pointers.

**Acceptance Scenarios** (`crates/event-store/memory/tests/features/markers_and_stop.feature`):

1. **Given** a memory backend with capacity `16`, **When** profiles `V1` (time `1`), `V2` (time `2`), and superseded `V0` (time `0`) by `alice` are written, **Then** `latest` for `alice`'s kind `0` coordinate is `V2` with no deletion cutoff and `count` is `3`; **When** deletion `D` (time `4`) deletes `V2` and marks `V2` deleted for `alice` plus `alice`'s kind `0` coordinate at cutoff `4`, **Then** reading `V2` by ID is empty, `latest` still reports `V2` with cutoff `4`, `is_deleted` for `(V2, alice)` is `true`, and `count` is `3` (`V1`, `V0`, `D` — excluding coordinate and deletion entries). *(Maps to `FR-006`, `FR-007`)*
2. **Given** a memory backend with capacity `16` holding profiles `V1` (time `1`) and `V2` (time `2`) plus deletions `D4` (cutoff `4`) and `D5` (cutoff `5`) marking `V1` and `alice`'s kind `0` coordinate, **When** `stop` retracts `D4`, **Then** the coordinate cutoff stays `5` while `is_deleted` for `(V1, alice)` becomes `false`; **When** `stop` retracts `D5`, **Then** the coordinate cutoff clears to `None`; **When** `stop` retracts non-current `V1`, **Then** `latest` stays `V2`; **When** `stop` retracts current `V2` restoring `V1`, **Then** `V2` is removed and `latest` moves back to `V1`. *(Maps to `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Configurable single-LRU capacity and complete eviction)**: `MemoryStoreBackend` MUST be an in-memory `StoreBackend` configured with a caller-chosen LRU capacity where all retained entries (events, coordinate state, and deletion markers) share that single LRU budget and evicting an entry forgets it completely, retaining nothing outside the LRU.
  - Verbatim quotes:
    > "it might be useful to have a events cache adapter that's in memory just for testing stuff mostly? with like keeping events in a configurable LRU? thoughts?"
    *(2026-10-09 11:23 UTC, `digdig` `18944/transcript^8`)*
    > "no, it only has an LRU, stop expanding the fucking scope! KISSS!"
    *(2026-10-09 11:44 UTC, `digdig` `18944/transcript^131`)*
    > "I want to simplify the architecture.\n\nOne possible way I can imagine is making the event cache store not optional, we can have a simple in-memory-only with a fixed LRU for when events dont want to be persisted cross-restart. Thoughts?"
    *(2026-10-17 10:20 UTC, `digdig` `2716/transcript^8131`, `01a11608-2203-76b7-adb6-4872f2b835b2`)*
    > "1: Option 1 (Require backend + LRU (Recommended))"
    *(2026-10-17 12:48 UTC, `digdig` `48277/transcript^511`, `01a14395-48ee-7860-adb6-e985684bd03c`)*
    > "but capacity is only for the in-memory, right? or does  fava-event-cache itself have a \"capacity\"?"
    > "ok, so then the setting would be memory-store.capacity; wouldn't it instead of having some if (adapter == 'sqlite' && key == 'capacity') error()...."
    *(2026-11-03 14:10–14:12 UTC, `digdig` `49112/transcript^1088`, `^1113`)*

- **FR-002 (LRU recency refresh on reads)**: Reading retained entries (`read` for matching events, `latest` for coordinates, `is_deleted` for deletion markers) MUST update their recency in the LRU so least-recently-used entries are evicted before recently read entries.
  - Verbatim quotes:
    > "with like keeping events in a configurable LRU?"
    *(2026-10-09 11:23 UTC, `digdig` `18944/transcript^8`)*
    > "no, it only has an LRU, stop expanding the fucking scope! KISSS!"
    *(2026-10-09 11:44 UTC, `digdig` `18944/transcript^131`)*

- **FR-003 (Shared in-memory state across clones)**: Cloning a `MemoryStoreBackend` MUST share the same underlying LRU so writes, stops, recency updates, and evictions performed on one handle are visible through all clones.
  - Verbatim quotes:
    > "it might be useful to have a events cache adapter that's in memory just for testing stuff mostly? with like keeping events in a configurable LRU? thoughts?"
    *(2026-10-09 11:23 UTC, `digdig` `18944/transcript^8`)*
    > "One possible way I can imagine is making the event cache store not optional, we can have a simple in-memory-only with a fixed LRU for when events dont want to be persisted cross-restart."
    *(2026-10-17 10:20 UTC, `digdig` `2716/transcript^8131`)*

- **FR-004 (NIP-01 filter matching and per-filter newest-first limits)**: `MemoryStoreBackend::read` MUST match stored events against valid NIP-01 `FilterSnapshot` predicates (`ids`, `authors`, `kinds`, single-letter tags, `since`, `until`, multi-filter OR union) and honor each filter's `limit` by selecting its newest matches (`created_at` descending), returning the union across filters.
  - Verbatim quotes:
    > "fix 124 -- I don't know \"collection-window\" work is, but clearly ignoring limit is wrong"
    *(2026-07-12 18:38 UTC, `digdig` `10871/transcript^21`, `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`)*
    > "indexes for event cache stores should support the valid nip-01 filters such that it can search over the cache based on any filter like ids, #<single-letter-tag>, authors, since, until, etc\n\nThis needs PROPER SUPPORT at the store level, not a hack."
    *(2026-09-11 12:21 UTC, `digdig` `794/transcript^8036`, `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`)*
    > "the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.\n\nan explicit limit wins over a hard cap"
    *(2026-10-28 13:23 UTC, `digdig` `48858/transcript^452`)*

- **FR-005 (Additive same-ID relay merging and signature upgrade)**: Repeated writes of the same event ID MUST merge confirmed relays (`EventWithRelays::relays`) and upgrade an unsigned copy when a signed copy arrives, without altering `created_at` and without requiring the caller to pre-load relay history.
  - Verbatim quotes:
    > "the other thing I was thinking is that we shouldn't check \"does the event cache have this event\"; we should just tell the event cache \"this event exists\" and when it comes from different relays it doesn't matter ... fava-events shouldn't need to know apriori \"in which elays has this event been seen?\" before sending it to the event cache, it just always sends it to the cache"
    *(2026-10-19 06:39 UTC, Codex archive `01a152e2-dbce-7a73-b146-84c23b51e04f` L46)*
    > "right, where we saw the event is added in a different table, right? good, the event doesn't need to \"update its timestamp\", not sure why that would be the case we say \"event id X arrived\" -- the timestamp (created_at) doesn't change; the event id hashes it."
    *(2026-10-19, `docs/specs/event-store.md` L771, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*

- **FR-006 (Supplied coordinate pointers, deletion markers, hard removals, and `stop` rollback)**: `MemoryStoreBackend::write` MUST update a coordinate's `latest` pointer from `pointer(change)` (skipping pointer updates when `superseded: true`), store caller-supplied `DeletionTarget::Id` (author-qualified) and `DeletionTarget::Coordinate` (monotonic maximum `deleted_before`) markers without parsing raw kind `5` events, and remove `change.deletes` event records while preserving separately stored coordinate and deletion entries. `MemoryStoreBackend::stop` MUST remove `stopped`, move or clear the coordinate pointer only when it names `stopped.id`, and remove supplied `unmark` targets (clearing a coordinate cutoff only on exact timestamp equality).
  - Verbatim quotes:
    > "for delete events -> retrieve the tagged events from the cache, if found, determine and apply deletions, the event cache is told \"mark event id x\" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told \"event x is now deleted\")"
    *(2026-10-19 06:39 UTC, Codex archive `01a152e2-dbce-7a73-b146-84c23b51e04f` L45)*
    > "1. yes, the superseded: true would be necessary so that querying via ids filter would work when querying for something that's older; yeah, good addition"
    *(2026-10-23 11:46 UTC, Claude `/btw` archive `6f7b4939-1cfc-4c6b-9853-a082f046cdee/subagents/agent-awhats-selectionheld-what-9d4f9ea07c680250.jsonl` L70)*
    > "\"and the cache would need a way to retract it.\" deleting an event from the cache that has no relays backing it => hard-delete.... easy."
    *(2026-10-23 15:21 UTC, Claude `/btw` archive `6f7b4939` L153)*
    > "ok, implement the plan using whatever speckkit command is needed"
    *(2026-11-25 12:23 UTC, `digdig` `50905/transcript^493`, authorizing `specs/003-fava-event-deletion-markers/plan.md`)*

- **FR-007 (Total stored event count peek)**: `MemoryStoreBackend::count` MUST return the number of retained event entries only, excluding coordinate records and deletion markers, and without refreshing LRU recency.
  - Verbatim quotes:
    > "for example fava-event-store getting an \"unflushed\" assumes all event stores would have such a \"flushing\" concept; that's specific to the sqlite one\n\nthings I thing we should be able to peek\n\n* total events in event store\n* total connections and subscriptions\n* total known relays\n\nwe don't need live values if it's hard or has perfromance implications"
    *(2026-11-02 10:02 UTC, `digdig` `49079/transcript^342`)*

### Key Entities

- **`MemoryStoreBackend`**: Cloneable `StoreBackend` (`Error = Infallible`) wrapping `Arc<Mutex<LruCache<Key, Entry>>>` with caller-configured `NonZeroUsize` capacity.
- **Unified LRU entry (`Key` / `Entry`)**: One capacity-bounded map holding `Record(EventId) -> EventWithRelays`, `Coordinate(Coordinate) -> CoordinateState`, and `Deleted(EventId, PublicKey) -> Deleted`.
- **`EventChange` / `EventWithRelays` / `CoordinateState` / `DeletionTarget`** (`fava-event-model`): Resolved storage inputs and returned records defined by the shared event model.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-event-store-memory` or encoded in its BDD suite:

- **Unbounded side maps for replacement or deletion history outside the LRU**: Explicitly rejected 2026-10-09 (`18944/transcript^131`: *"no, it only has an LRU, stop expanding the fucking scope! KISSS!"*). Eviction forgets the entry completely.
- **Unbounded in-memory mode (`MemoryEventStore::new()` with no capacity), secondary eviction policies (TTL, byte budget), or archival guarantees**: Rejected 2026-10-09 (`18944/transcript^131`); capacity is always required and LRU-only.
- **Persistence across restarts, disk storage, or SQLite-specific concerns (flushing, WAL, transactions, schemas, migrations)**: Owned by `fava-event-store-sqlite` or forbidden globally (`1220/transcript^7999`, `946/transcript^5995`, `49079/transcript^342`).
- **`Clock` / `SystemClock` / `ManualClock` constructor parameters**: Removed 2026-10-19 (`48528/transcript^63`).
- **Filter-based `.count(filters)` / NIP-45 `COUNT`**: Deleted across the product 2026-10-22 (`48463/transcript^10`). Only parameterless `StoreBackend::count() -> Result<u64, Infallible>` exists.
- **NIP-50 full-text `search`**: Removed 2026-09-15 (`1189/transcript^833`).
- **`fava-event-store` runtime responsibilities**: Asynchronous writer thread, pending overlay, write-boundary ephemeral exclusion (`is_ephemeral`), default 500 query cap, NIP-40 expiry omission/deletion, in-memory `intended_relays`, relay admission filtering, and broad-query version selection belong in `fava-event-store`, not `fava-event-store-memory`.
- **`fava-events` responsibilities**: Signature/ID verification, kind `5` deletion tag parsing, deletion authorship checks, replaceable version ranking, and observer delivery belong in `fava-events`.
- **Protocol-specific rules (e.g., NIP-29) and deferred per-relay current versions**: Rejected 2026-07-13 (`019f57fd`) and deferred 2026-11-09 (`50739/transcript^428`, `^805`).

---

## Flagged Gaps & Underdefined / Agent-Chosen Details *(Not in BDD)*

### Flagged Implementation Gap (Plan `010`)

1. **Duplicate replaceable versions admitted when `Key::Coordinate` is evicted while two versions remain (`specs/010-event-store-indexes-and-consistency/spec.md` item 3 & `research.md` §4)**:
   - *Current code*: `Key::Record(EventId)` and `Key::Coordinate(Coordinate)` share one `LruCache`, and `MemoryStoreBackend::read` promotes only `Key::Record(record.id())` (`crates/event-store/memory/src/lib.rs` L162–166). When `Key::Coordinate(C)` is evicted from the LRU while two versions of `C` (`v1` and `v2`) remain cached, `MemoryStoreBackend::latest(&C)` returns `CoordinateState { latest: None, deleted_before: None }`. On a broad query, `EventStore::query` evaluates `state.latest.as_ref().is_none_or(|rank| rank.id == record.id())` (`crates/fava-event-store/src/lib.rs` L465–468), admitting **both** `v1` and `v2`.
   - *Planned fix (`specs/010-event-store-indexes-and-consistency`)*: Add `StoreBackend::read_with_coordinates` (overridden in `MemoryStoreBackend` to lock `entries` once and promote both accessed `Key::Record` and `Key::Coordinate` entries) together with fallback deduplication by highest `EventRank` in `EventStore::query` when `state.latest` is `None`.
   - *Status*: Not yet implemented on `crates/event-store/memory/src/lib.rs` or `crates/fava-event-store/src/lib.rs`; flagged here rather than asserted in the current BDD suite.

### Agent-Chosen Details

1. **Single shared key budget across records, coordinates, and deletion markers (`docs/specs/event-store.md` A37, A42)**:
   - *Current code*: Each replaceable event write inserts both `Key::Record` and `Key::Coordinate`, and each deletion marker inserts `Key::Deleted` or `Key::Coordinate`, all counting against `capacity`.
   - *Provenance*: Agent implementation of Pablo's *"no, it only has an LRU, stop expanding the fucking scope! KISSS!"* (`18944/transcript^131`); exact entry representation is an agent decision (A37).
2. **Constructor spelling (`MemoryStoreBackend::new(NonZeroUsize)`) and `type Error = Infallible`**:
   - *Provenance*: Agent API choices (`docs/specs/event-store.md` A37); Pablo asked for a configurable LRU capacity, not specific Rust wrapper types.
3. **Tie-breaking order (`created_at` descending, then `id` ascending) in `read` and unordered multi-filter `BTreeMap` union (`docs/specs/event-store.md` A13, A49)**:
   - *Current code*: `MemoryStoreBackend::read` sorts each filter's candidates newest-first with ascending `EventId` tie-breaker to apply `limit`, then collects matches into a `BTreeMap<EventId, EventWithRelays>` (union in no promised order; `EventStore::query` performs the final sort).
   - *Provenance*: Agent `StoreBackend::read` contract design (A13, A49).
4. **Non-refreshing `count()` peek (`docs/specs/event-store.md` A52)**:
   - *Current code*: `MemoryStoreBackend::count` iterates the LRU without promoting any entry and counts only `Entry::Record(_)`.
   - *Provenance*: Agent decision (A52) following Pablo's 2026-11-02 total-events peek (`49079/transcript^342`).
5. **Exact `stop` guards (`if_current` pointer match and exact-equality `deleted_before` unmark) (`docs/specs/event-store.md` A48, A55)**:
   - *Provenance*: Agent storage contract details shared across `EventStore`, `SqliteStoreBackend`, and `MemoryStoreBackend`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-007`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/event-store/memory/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode out-of-crate responsibilities (`fava-event-store` pending overlay/expiry/ephemeral/intended-relays, `fava-events` signing/deletion-parsing, SQLite persistence) or unimplemented Plan `010` behavior.
- **SC-003**: `fava-event-store-memory` remains a single-LRU in-memory `StoreBackend` with zero disk I/O dependencies and zero unbounded side maps outside the LRU.
- **SC-004**: `cargo test -p fava-event-store-memory --test bdd`, `rustfmt --edition 2024 --check`, and `cargo clippy --no-deps -p fava-event-store-memory --test bdd -- -D warnings` pass cleanly with zero skipped scenarios.
