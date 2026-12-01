# Feature Specification: `fava-event-store-sqlite`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-event-store-sqlite`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, cross-checked with `docs/specs/event-store.md`, `docs/EXPLICIT_REQUIREMENTS.md`, and `specs/010-event-store-indexes-and-consistency/`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-event-store-sqlite` is the SQLite event cache store adapter implementing `fava_event_store::StoreBackend` (and the optional UniFFI `sqliteEventStore(path:)` constructor behind the `uniffi` feature).

- **Owns**:
  - Durable file-backed SQLite persistence across database reopen for stored events, full ordered tags, confirmed relay associations, coordinate latest-version pointers and deletion cutoffs, and author-qualified event-ID deletion markers.
  - Parsed event-field storage (binary IDs, public keys, signatures, sortable timestamps, integer kinds, text content, and full ordered tags) with indexed NIP-01 filter matching (`read`) over `ids`, `authors`, `kinds`, inclusive `since`/`until`, single-letter generic tags (`#<letter>`), multi-filter OR unions, and newest-first limited reads (`limit`), with zero re-validation on read.
  - Separate event–relay association storage (`event_relays`) with additive same-ID merging (`write`): inserting immutable event fields and tags once, preserving `created_at`, upgrading a missing signature when a signed copy arrives, and unioning confirmed relays across writes without pre-loading relay history.
  - Persisted author-qualified ID deletion markers (`deleted_ids`, loaded at open for `is_deleted`), coordinate deletion cutoffs (`deleted_before`, retaining the greater cutoff), and hard event removal (`deletes`) that deletes the event, tags, and relay associations while retaining coordinate and deletion metadata across reopen.
  - Coordinate latest-version tracking (`latest`) — advancing on current writes, ignoring `superseded` writes — and unconfirmed-publication rollback (`stop`) that hard-deletes the stopped event, conditionally moves or clears the coordinate pointer when it names the stopped event, and unmarks supplied deletion targets across reopen.
  - Physical total stored event count (`count`), counting retained event rows without coordinate rows or deletion markers.
  - SQLite-specific connection, transaction, WAL, and query-splitting mechanics.
- **Does NOT own**:
  - Pending write visibility, background writer threading, read-failure isolation, default 500 query cap, current-version filtering on broad queries, NIP-40 expiry omission/deletion, write-boundary ephemeral exclusion, or in-memory intended-relay admission (`fava-event-store`).
  - Event ID / Schnorr signature verification, kind `5` deletion tag interpretation, deletion authorship checks, replaceable version ranking, expiry scheduling, or observer delivery (`fava-events`, `fava-observations`).
  - In-memory LRU capacity limits (`fava-event-store-memory`).
  - Protocol-specific rules (such as NIP-29 group semantics or deferred relay-specific current versions).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-12 18:38 | `digdig` `10871/transcript^21` (`d39dcb3c-b90d-4866-8b0a-331d69a0a26c`) | `nmp` | Ignoring a filter's `limit` on local reads is wrong. |
| 2026-07-13 07:14 | `digdig` `16456/transcript^14341` (`019f57fd-e2a9-74e3-a70b-f807bab3d9df`) | `nmp` | Database must have no protocol-specific awareness (no NIP-29 awareness). |
| 2026-08-12 18:05 | `digdig` `17539/transcript^12336` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | No encryption at rest; the device database is already trusted. |
| 2026-08-17 15:12–15:29 | `digdig` `6937/transcript^45`, `^46`, `^47`, `^49`, `^54` (`1a41c8d1-2303-4932-9eb3-76e98c9f111d`) | `nmp` | Avoid storing events as JSON that must be reparsed on read; events in the DB are already verified and MUST NOT be re-validated on read; disk space is far from top priority. |
| 2026-08-18 20:16–20:35 & 2026-08-19 05:49 | `digdig` `9060/transcript^82`, `^84`, `^85`, `^87`, `^95`, `^102` (`7a5b9745-b2a1-4347-9890-ab3f9812f1c2`) | `nmp` | Database is a cache: delete all `persistence_fault` / faulty-disk protection / crash-restore machinery; mark deleted events in the events DB immediately. |
| 2026-08-31 12:41 | `digdig` `1220/transcript^7999` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | No schema versions; flatten everything to version 1. |
| 2026-09-04 09:11 | `digdig` `1153/transcript^3834` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | Avoid starting the event cache with `redb`; use a flexible adapter like SQLite. |
| 2026-09-05 20:11 | `digdig` `946/transcript^5995` (`01a07332-94ab-7980-830b-cc984a9a8d65`) | `fava-new` | Codebase must stay completely free of database schema migrations, legacy support, or prior-version compatibility. |
| 2026-09-11 12:08–15:42 | `digdig` `794/transcript^8000`, `^8036`, `^8296`, `^8427` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Build SQLite event cache adapter; optimize storage, queries, and indexes for all valid NIP-01 filters (`ids`, `#<single-letter-tag>`, `authors`, `since`, `until`); no flush-to-disk per commit for SQLite; use latest SQLite. |
| 2026-09-14 20:01–20:04 | `digdig` `1187/transcript^380`, `^391` (`01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`) | `fava-new` | Delete `redb` store completely; keep SQLite only for now (later joined by `fava-event-store-memory` on 2026-10-09). |
| 2026-09-15 07:26 | `digdig` `1187/transcript^847` (`01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`) | `fava-new` | Never call `fava-event-store-sqlite` "the only engine"; call it "SQLite event cache store". |
| 2026-09-15 09:30 & 15:06 | `digdig` `1189/transcript^45`, `^833` (`01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`) | `fava-new` | Questioned JSON storage and string vs byte IDs/pubkeys in SQLite; completely removed NIP-50 full-text search from everything. |
| 2026-10-19 | `docs/specs/event-store.md` L748–790 (`01a152e2-dbce-7a73-b146-84c23b51e04f`) | `fava-new` | SQLite adapter should decode events once rather than reparsing JSON; store event–relay associations in a separate table without mutating `created_at` (never call them "sightings"); SQLite adapter owns write batching; cache receives resolved deletion markers rather than interpreting kind `5`. |
| 2026-10-22 09:57 | `digdig` `48463/transcript^10` | `fava-new` | **Supersedes earlier filter-count rulings**: completely delete filter-based `.count(filter)` / NIP-45 `COUNT` across the product. |
| 2026-10-22 19:38 & 2026-10-23 | `digdig` `48262/transcript^5009`, `48267/transcript^1500`, `48452/transcript^120` | `fava-new` | Approved parsed SQLite storage, separate confirmed-only `event_relays` (no timestamps, no intended relays), additive duplicate writes, compact integer event sequence ID for associations, and preserving `created_at` sorting. |
| 2026-10-28 13:23–13:46 | `digdig` `48858/transcript^452`, `^488`, `^512` | `fava-new` | Cache serves newest matches via index with `limit`; SQLite adapter must not perform an expensive relay join on reads. |
| 2026-11-02 10:02 | `digdig` `49079/transcript^342` | `fava-new` | Support peeking total events in the event store; keep SQLite-specific flushing concepts off `fava-event-store`. |
| 2026-11-03 14:10 | `digdig` `49112/transcript^1088`, `^1113` | `fava-new` | Capacity limits belong only to the in-memory store, not `fava-event-store-sqlite`. |
| 2026-11-25 12:23 | `digdig` `50905/transcript^493` (`01a21265-d90a-7800-ab5b-895af0b56847`) | `fava-new` | Storage applies caller-supplied `DeletionTarget` markers on `write` (`mark_deleted`) and `stop` (`unmark`) instead of interpreting raw kind `5` deletion events. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and owned by `fava-event-store-sqlite` are encoded in the executable BDD suite (`crates/event-store/sqlite/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Durable file-backed persistence and total count across reopen (Priority: P1)

A caller opens `SqliteStoreBackend` at a filesystem path, writes signed events with arbitrary ordered tags and confirmed relays, closes the database, reopens the same path, and reads back the exact events, tags, confirmed relays, and total event count; hard-deleted events stay absent across reopen.

**Why this priority**: Durable SQLite persistence of parsed events, tags, and relay associations across process restarts is the defining purpose of `fava-event-store-sqlite`.

**Independent Test**: Open a file-backed `SqliteStoreBackend` in a temporary directory, write events with complex tags and confirmed relays, drop and reopen at the same path, verify exact round-trip fields and `count()`, then delete one event, reopen, and verify absence and decremented `count()`.

**Acceptance Scenarios** (`crates/event-store/sqlite/tests/features/durable_persistence.feature`):

1. **Given** an open file-backed SQLite store, **When** note `n1` by `alice` at creation time `1000` with content `"hello sqlite"`, tags `["t", "nostr"]`, `["odd", "", "third"]`, `["t", "nostr"]`, `["alone"]`, and confirmed relays `wss://one.example` and `wss://two.example` is written and the database is reopened, **Then** reading by `n1`'s ID returns `n1` with its exact content, signature, full ordered tags, and confirmed relays `wss://one.example` and `wss://two.example`, and the stored event count is `1`. *(Maps to `FR-001`, `FR-006`)*
2. **Given** a file-backed SQLite store holding notes `n1` and `n2`, **When** a change hard-deletes `n1` and the database is reopened, **Then** reading by `n1`'s ID returns empty, reading by `n2`'s ID returns `n2`, and the stored event count is `1`. *(Maps to `FR-001`, `FR-006`)*

---

### User Story 2 - Parsed indexed NIP-01 filter matching and newest-first limits (Priority: P1)

A caller queries `SqliteStoreBackend::read` with NIP-01 filters combining `ids`, `authors`, `kinds`, inclusive `since`/`until` time bounds, single-letter generic tags (`#t`, `#T`, `#p`), multi-filter OR unions, and `limit`, receiving exact matching records (with newest matches for limited filters) directly from parsed SQLite tables and indexes.

**Why this priority**: Pablo explicitly required proper store-level support for every valid NIP-01 filter and index-backed newest-first `limit` reads without whole-event JSON reparsing.

**Independent Test**: Populate a file-backed `SqliteStoreBackend` with events across multiple authors, kinds, timestamps, and single-letter tags; execute conjunction, union, case-sensitive tag, empty-constraint, and limited queries against `read()`.

**Acceptance Scenarios** (`crates/event-store/sqlite/tests/features/indexed_filtering.feature`):

1. **Given** a file-backed SQLite store holding notes and profiles across `alice` and `bob`, kinds `0` and `1`, timestamps `100`, `200`, `300`, and tags `#t` (`"nostr"`, `"rust"`), `#T` (`"Upper"`), and `#p`, **When** reading by `ids`, by `author` + `kind` + `since`/`until` + `#t`, by `#T`, and by a two-filter union (`author: bob` OR `#t: ["rust"]`), **Then** each read returns the exact matching event set without duplicates. *(Maps to `FR-002`)*
2. **Given** a file-backed SQLite store holding 5 notes (`n1`..`n5`) by `alice` at creation times `10`, `20`, `30`, `40`, `50` all tagged `#t: "nostr"`, **When** reading with `limit: 2`, with `kind: 1` and `limit: 3`, with `#t: ["nostr"]` and `limit: 2`, and with `limit: 0`, **Then** the limited reads return `n5, n4`, `n5, n4, n3`, `n5, n4`, and empty respectively. *(Maps to `FR-002`, `FR-003`)*
3. **Given** a file-backed SQLite store holding note `n1` by `alice`, **When** reading with an empty `ids` set or an empty `#t` value set, **Then** each read returns empty. *(Maps to `FR-002`)*

---

### User Story 3 - Additive confirmed relay merging and signature upgrades across writes (Priority: P1)

Repeated writes of the same event ID add newly confirmed relays into the separate `event_relays` association table and fill in a missing signature when a signed copy arrives, without altering `created_at` or requiring callers to pre-load prior relay history, persisted across reopen.

**Why this priority**: Pablo ruled that `fava-events` unconditionally forwards each arrival to the cache without loading prior relay history, and that confirmed relay associations live separately from immutable event fields.

**Independent Test**: Write the same event ID across multiple relays (including duplicate relay arrivals and unsigned-then-signed-then-unsigned sequences), reopen the database, and verify one record with the original `created_at`, signature intact, and unioned confirmed relays.

**Acceptance Scenarios** (`crates/event-store/sqlite/tests/features/additive_relay_merging.feature`):

1. **Given** an open file-backed SQLite store, **When** signed note `n1` at creation time `1000` is written with confirmed relay `wss://one.example`, written again with `wss://two.example`, and written again with `wss://one.example`, and the database is reopened, **Then** reading by `n1`'s ID returns one record with creation time `1000` and confirmed relays `wss://one.example` and `wss://two.example`. *(Maps to `FR-004`)*
2. **Given** an open file-backed SQLite store, **When** an unsigned copy of note `n1` is written with confirmed relay `wss://one.example`, then the signed copy of `n1` is written with `wss://two.example`, then the unsigned copy is written again with `wss://three.example`, and the database is reopened, **Then** reading by `n1`'s ID returns one signed record carrying confirmed relays `wss://one.example`, `wss://two.example`, and `wss://three.example`. *(Maps to `FR-004`)*

---

### User Story 4 - Persisted deletion markers, coordinate latest-version tracking, and stop rollback (Priority: P1)

`SqliteStoreBackend` persists caller-supplied author-qualified ID deletion markers, monotonic coordinate deletion cutoffs, and coordinate latest-version pointers across database reopen even after the target event row is hard-deleted, and rolls back an unconfirmed event's row, pointer, and matching deletion markers on `stop`.

**Why this priority**: Pablo required deleted events to stay marked deleted across restarts so relays cannot resurrect them, and required storage to apply supplied `DeletionTarget` markers, coordinate latest pointers, and unconfirmed-publication `stop` rollbacks cleanly.

**Independent Test**: Write replaceable/addressable versions, superseded versions, deletion changes with ID and coordinate markers, and `stop` rollbacks to a file-backed SQLite store, reopening after each step and verifying `is_deleted`, `latest`, and `read`.

**Acceptance Scenarios** (`crates/event-store/sqlite/tests/features/deletion_markers_and_coordinates.feature`):

1. **Given** a file-backed SQLite store holding replaceable profile `v1` by `alice` at creation time `100`, **When** a deletion change hard-deletes `v1`, marks `(v1, alice)` deleted, and sets coordinate deletion cutoff `200`, followed by cutoffs `150` and `300`, and the database is reopened, **Then** reading `v1` by ID returns empty, `is_deleted(v1, alice)` is true, `is_deleted(v1, bob)` is false, and `latest` for `alice`'s kind `0` coordinate reports latest rank `v1` and deletion cutoff `300`. *(Maps to `FR-005`)*
2. **Given** an open file-backed SQLite store, **When** addressable article `v1` (`kind: 30023`, `d: "hello"`, time `100`), newer `v2` (time `200`), and superseded `v0` (time `50`, `superseded: true`) by `alice` are written and the database is reopened, **Then** `latest` for `30023:alice:hello` reports `v2`, and reading by ID still finds `v0`, `v1`, and `v2`. *(Maps to `FR-005`)*
3. **Given** a file-backed SQLite store holding profiles `v1` (time `100`) and `v2` (time `200`) by `alice` plus an unconfirmed deletion `d1` marking `(v1, alice)` deleted and setting coordinate cutoff `250`, **When** `stop` runs on `d1` with mismatched cutoff `150`, **Then** `is_deleted(v1, alice)` stays true and cutoff stays `250`; **When** `stop` runs on `d1` with matching markers and `stop` runs on `v2` restoring `v1` and the database is reopened, **Then** `v2` and `d1` are absent, `v1` remains readable, `is_deleted(v1, alice)` is false, and `latest` for `alice`'s kind `0` coordinate reports `v1` with no deletion cutoff. *(Maps to `FR-005`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Durable parsed SQLite persistence across reopen)**: `SqliteStoreBackend` MUST persist parsed event fields (binary ID/pubkey/signature, kind, `created_at`, content, full ordered tags) and confirmed relay associations to disk so closing and reopening the database at the same path returns identical `EventWithRelays` records, without re-validating signatures on read and without whole-event JSON blob reparsing. Hard-deleted events (`EventChange.deletes`) MUST be removed from `events`, `event_tags`, and `event_relays` and remain absent after reopen.
  - Verbatim quotes:
    > "but parsing the json on the way out is a fairly expensive function, if we already parsed it I don't get why we need to store it as json; what's the point of that?"
    *(2026-08-17 15:12 UTC, `digdig` `6937/transcript^45`, `1a41c8d1-2303-4932-9eb3-76e98c9f111d`)*
    > "* events going out from the database MUST NOT BE FUCKING VALIDATED"
    *(2026-08-17 15:29 UTC, `digdig` `6937/transcript^54`, `1a41c8d1-2303-4932-9eb3-76e98c9f111d`)*
    > "* also, the sqlite adapter should probably not store the event as a json thing that needs to be decoded after the fact, right? it should be decoded once and stored as such?"
    *(2026-10-19, `docs/specs/event-store.md` L777, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*
    > "do it"
    *(2026-10-22 19:38 UTC, `digdig` `48262/transcript^5009`, approving parsed SQLite fields, separate `event_relays`, and additive writes)*

- **FR-002 (Indexed NIP-01 filter matching)**: `SqliteStoreBackend::read` MUST support all valid NIP-01 filter dimensions — `ids`, `authors`, `kinds`, inclusive `since`/`until`, and single-letter generic tags (`#<letter>`, case-sensitive) — ANDing dimensions within a filter, ORing alternatives within a dimension, ORing across filters into a deduplicated result set, and returning empty when a filter constrains a field to an empty alternative set.
  - Verbatim quotes:
    > "things like fava-event-cache-{redb,sqlite} need to be optimized on storage, query running, indexes, etc. indexes for event cache stores should support the valid nip-01 filters such that it can search over the cache based on any filter like ids, #<single-letter-tag>, authors, since, until, etc\n\nThis needs PROPER SUPPORT at the store level, not a hack."
    *(2026-09-11 12:21 UTC, `digdig` `794/transcript^8036`, `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`)*
    > "can't we have the events table use a different id that doesn't require the full 32 bytes and every association uses that? like event_relays, event_tags, etc\n\nsorting by created_at is the logical/default sorting so we need to keep the ability to sort by that field"
    *(2026-10-23 08:47 UTC, `digdig` `48452/transcript^120`)*

- **FR-003 (Newest-first filter limits without relay joins)**: When a filter specifies `limit`, `SqliteStoreBackend::read` MUST return at most `limit` newest matching events ordered by `created_at` descending (returning empty for `limit: 0`) without performing a relay-admission SQL join.
  - Verbatim quotes:
    > "fix 124 -- I don't know \"collection-window\" work is, but clearly ignoring limit is wrong"
    *(2026-07-12 18:38 UTC, `digdig` `10871/transcript^21`, `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`)*
    > "the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that."
    *(2026-10-28 13:23 UTC, `digdig` `48858/transcript^452`)*
    > "and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events."
    *(2026-10-28 13:46 UTC, `digdig` `48858/transcript^512`)*

- **FR-004 (Additive same-ID confirmed relay merging and signature fill)**: Writing an event whose ID already exists MUST keep the immutable event fields and `created_at` unchanged, fill in a missing signature if a signed copy arrives (never clearing an existing signature), and union newly supplied confirmed relays into `event_relays` without loading prior history. Confirmed relays hold only relays where the event was published (`OK=true`) or seen (`REQ`), with no timestamps and no intended relays.
  - Verbatim quotes:
    > "the other thing I was thinking is that we shouldn't check \"does the event cache have this event\"; we should just tell the event cache \"this event exists\" and when it comes from different relays it doesn't matter ... fava-events shouldn't need to know apriori \"in which elays has this event been seen?\" before sending it to the event cache, it just always sends it to the cache and the cache might track it in some table or something"
    *(2026-10-19, `docs/specs/event-store.md` L760, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*
    > "right, where we saw the event is added in a different table, right? good, the event doesn't need to \"update its timestamp\", not sure why that would be the case we say \"event id X arrived\" -- the timestamp (created_at) doesn't change; the event id hashes it."
    *(2026-10-19, `docs/specs/event-store.md` L771, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*
    > "why? we should not persist the \"inteded for relay x\" on the cache; on the event cache we only associate event<>relay with where it was published (\"EVENT\" responds with OK=true) or seen (i.e. event returned on a REQ)."
    *(2026-10-23 19:57 UTC, `digdig` `48267/transcript^1500`)*

- **FR-005 (Persisted deletion markers, coordinate latest-version tracking, and stop rollback)**: `SqliteStoreBackend` MUST transactionally persist supplied `DeletionTarget::Id` markers (author-qualified, loaded on open for `is_deleted`), monotonic `DeletionTarget::Coordinate` cutoffs (`deleted_before`), and coordinate `latest` pointers (updated on non-`superseded` writes and preserved even when the event row is deleted), and MUST support `stop` to hard-delete an unconfirmed event, clear matching ID/cutoff markers, and conditionally move/clear the coordinate pointer across reopen.
  - Verbatim quotes:
    > "delete a post => delete from the feed instantly.\n\nand no, it doesn't cost a bunch of fucking checks -- you mark it as deleted in the events database right away"
    *(2026-08-18 21:06 UTC, `digdig` `9060/transcript^95`, `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`)*
    > "for delete events -> retrieve the tagged events from the cache, if found, determine and apply deletions, the event cache is told \"mark event id x\" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told \"event x is now deleted\")"
    *(2026-10-19, `docs/specs/event-store.md` L751, `01a152e2-dbce-7a73-b146-84c23b51e04f`)*
    > "ok, implement the plan using whatever speckkit command is needed"
    *(2026-11-25 12:23 UTC, `digdig` `50905/transcript^493`, authorizing `specs/003-fava-event-deletion-markers/plan.md`)*

- **FR-006 (Total stored event count peek)**: `SqliteStoreBackend::count` MUST return the total number of retained event rows in `events`, excluding coordinate metadata rows and deletion markers.
  - Verbatim quotes:
    > "things I thing we should be able to peek\n\n* total events in event store"
    *(2026-11-02 10:02 UTC, `digdig` `49079/transcript^342`)*

### Key Entities

- **`SqliteStoreBackend`**: Cloneable SQLite `StoreBackend` holding one writer `Connection`, one WAL read-only reader `Connection` (sharing the writer for `:memory:`), and an in-memory `RwLock<HashSet<(EventId, PublicKey)>>` deletion-marker set populated from `deleted_ids` on open.
- **`events` table**: Compact integer `seq` primary key plus `id` (unique 32-byte blob), `pubkey` (32-byte blob), `created_at` (8-byte big-endian blob), `kind`, `content`, nullable `sig` (64-byte blob), and serialized `tags`.
- **`event_tags` table**: Single-letter tag index mapping `(name, value, event_seq)` without rowid.
- **`event_relays` table**: Confirmed event–relay associations `(event_seq, relay)` cascading on `events(seq)` deletion, with no observation timestamp and no intended flag.
- **`coordinates` table**: Per-coordinate `(kind, pubkey, identifier)` metadata storing `latest_id`, `latest_at`, and `deleted_before`.
- **`deleted_ids` table**: Author-qualified exact deletion markers `(event_id, author)`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-event-store-sqlite` or encoded in its BDD suite:

- **Schema migrations, schema version numbers, and prior-version compatibility**: Explicitly forbidden 2026-08-31 (`1220/transcript^7999`: *"I said no more schema versions -- it's all version 1 until any of this crap is usable!"*) and 2026-09-05 (`946/transcript^5995`: *"this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava."*).
- **Disk-fault protection, `persistence_fault` handling, crash-recovery machinery, and per-commit fsync guarantees**: Explicitly rejected 2026-08-18 (`9060/transcript^82`, `^84`, `^85`, `^87`), 2026-08-19 (`9060/transcript^102`: *"the database is just a fucking cache for the most part.., thats why fault tolerance is not important!"*), and 2026-09-11 (`794/transcript^8296`: *"And no, don’t for redb nor sqlite. It’s a cache, if it loses things it’s completely irrelevant"*).
- **`redb` storage engine**: Deleted on 2026-09-14 (`1187/transcript^380`: *"the redb store should be deleted instead of updated -- completely remove it"*); never mention or support `redb`.
- **Filter-based `COUNT` / NIP-45 `count(filter)` and NIP-50 full-text `search`**: Deleted across the whole product on 2026-10-22 (`48463/transcript^10`) and 2026-09-15 (`1189/transcript^833`). (Parameterless `StoreBackend::count()` is the total-events peek requested 2026-11-02, not NIP-45 `COUNT`.)
- **Encryption at rest**: Rejected 2026-08-12 (`17539/transcript^12336`).
- **Signature or ID re-validation on read**: Rejected 2026-08-17 (`6937/transcript^54`).
- **Persisted intended-relay flags or per-relay observation timestamps (`seen_at` / `observed_at`)**: Rejected 2026-10-23 (`48267/transcript^1500`); intended relays live in memory in `fava-event-store`.
- **Storage capacity / LRU eviction settings on SQLite**: Capacity belongs only to `fava-event-store-memory` (`49112/transcript^1088`, `^1113`).
- **Protocol-specific logic (e.g., NIP-29) and calling the crate "the only engine"**: Rejected 2026-07-13 (`16456/transcript^14341`) and 2026-09-15 (`1187/transcript^847`).
- **Logical cache and event-processing responsibilities**: Pending overlay, ephemeral exclusion, default 500 cap, broad-query current-version filtering, NIP-40 expiry deletion, relay admission, kind `5` tag parsing, and deletion authorship checks belong to `fava-event-store` and `fava-events`.

---

## Flagged Gaps & Underdefined / Agent-Chosen Details *(Not in BDD)*

### Known Performance & Operational Gaps (Plan `010`: `specs/010-event-store-indexes-and-consistency/`)

The current `crates/event-store/sqlite/src/` implementation has five concrete scaling and operational gaps tracked in Plan `010` (not yet landed on this branch):

1. **`event_tags` lacks `created_at` in its primary key**: `event_tags` currently uses `PRIMARY KEY(name, value, event_seq) WITHOUT ROWID` and queries via `seq IN (SELECT event_seq FROM event_tags ...)`, forcing limited tag queries (`#e`, `#p`, `#h`, `#t`, `#d`) to scan all matching tag rows and sort in a `TEMP B-TREE` instead of streaming newest-first via `PRIMARY KEY(name, value, created_at, event_seq)` with a `JOIN`.
2. **Missing `(pubkey, created_at)` index on `events`**: `events` has `events_author_kind_time(pubkey, kind, created_at)`, `events_kind_time(kind, created_at)`, and `events_time(created_at)`, but lacks `events_author_time(pubkey, created_at)`, so author-only limited timeline queries (`authors: [a], limit: N`) fall back to a `TEMP B-TREE` sort.
3. **No `busy_timeout` on SQLite connections**: `SqliteStoreBackend::open` configures neither the writer nor the WAL reader with `Connection::busy_timeout(...)`, so brief cross-connection lock contention fails immediately with `SQLITE_BUSY`.
4. **N+1 `latest()` coordinate lookups from `EventStore::query`**: `StoreBackend` currently exposes only single-coordinate `latest(&Coordinate)`, so `EventStore::query` acquires `reader.lock()` and issues an autocommit `SELECT` per distinct replaceable/addressable coordinate outside `records::read`'s WAL snapshot instead of batching coordinate lookups in one read transaction (`read_with_coordinates` / `latest_many`).
5. **Unmemoized `RelayUrl::parse` during `event_relays` hydration**: `records::hydrate` calls `RelayUrl::parse` on every returned `event_relays` row instead of memoizing distinct relay strings per `read()` call.
6. **Full-row hydration in `records::remove`** *(related Plan `010` cleanup)*: `records::remove` currently selects all `EVENT_COLUMNS` (including `content` and `sig`) just to extract single-letter tags before deleting `event_tags` rows, instead of reading only `(seq, created_at, tags)`.

### Agent-Chosen Implementation Details *(Covered by Unit Tests, Not BDD)*

1. **WAL mode, `synchronous = NORMAL`, and separate read-only connection (`docs/specs/event-store.md` A50)**: Chosen by agents for concurrent reader/writer throughput; `:memory:` shares the writer connection.
2. **Exact table schema and `tags` JSON text column (`docs/specs/event-store.md` A43)**: Big-endian 8-byte `created_at` blobs, compact `seq` rowid, JSON text `tags` column, and splitting oversized filter alternative lists across `SQLITE_LIMIT_VARIABLE_NUMBER` are agent implementation decisions.
3. **No grouped write batching yet (`docs/specs/event-store.md` A51)**: Deferred until saturation benchmarks justify it.
4. **Stale README line on empty filter sets**: `crates/event-store/sqlite/README.md` line 76 states *"Empty IDs, authors or kinds leave that field unconstrained"*, whereas `records::read` calls `filter.matches_nothing()` so an explicitly empty `ids`/`authors`/`kinds` set (`Some(empty)`) matches nothing (`None` leaves the field unconstrained), matching `fava-primitives` A19.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements owned by `fava-event-store-sqlite` (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/event-store/sqlite/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded features (migrations, disk-fault recovery, `redb`, NIP-45 `COUNT`, NIP-50 `search`), `fava-event-store` logical-cache rules, or `fava-events` protocol rules.
- **SC-003**: Every file-backed BDD scenario runs against an isolated temporary directory cleaned up automatically on drop.
- **SC-004**: `cargo test -p fava-event-store-sqlite --test bdd`, `rustfmt --edition 2024 --check crates/event-store/sqlite/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-event-store-sqlite --test bdd -- -D warnings` pass cleanly with zero skipped scenarios.
