# Feature Specification: `fava-publications-store-json`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-publications-store-json`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/specs/publications.md` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-publications-store-json` (`crates/publications-store/json`) is the default durable `fava_publications::PublicationStore` adapter, persisting unfinished publication intents as one plain JSON file per publication inside an app-provided directory.

- **Owns**:
  - Concrete `PublicationStore` implementation (`JsonPublicationStore::new(directory)`) keeping physical storage concerns completely outside `fava-publications`.
  - Per-publication plain JSON file layout (`<directory>/<publication-id>.json`), creating the directory lazily on the first non-terminal save and updating that file on subsequent progress saves.
  - Reloading all saved `*.json` `PublicationRecord`s across restarts via `load()`, returning an empty list cleanly when the directory is missing or empty and ignoring non-`.json` files.
  - Adapter-owned terminal retention policy: deleting `<directory>/<publication-id>.json` when `save(&publication)` receives a record with `publication.is_terminal() == true` (whether stopped or finished across all targets), succeeding cleanly if the file is already absent.
  - Plain, unversioned JSON serialization with no schema version wrappers, migration paths, or disk-fault fail-safety machinery.
  - Swift UniFFI constructor (`jsonPublicationStore(directory:) -> Arc<dyn AnyPublicationStore>`) behind the `uniffi` feature.
- **Does NOT own**:
  - Publication lifecycle, signing, routing, relay delivery, `PublicationRecord::is_terminal()` predicates, 20-attempt give-up, or in-memory inspection of terminal publications during a running process (`fava-publications`).
  - Volatile in-memory publication storage (`fava-publications-store-memory`, which intentionally retains terminal records in memory).
  - Event caching, observation queries, or event-to-relay provenance (`fava-events`, `fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`).
  - Embedded database storage (`redb` / `lmdb`), transactional commit guarantees, or schema migration machinery.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-15 09:24 | `digdig` `17772/transcript^329` (`01a004ac`) | `nmp` | Finished write intents (including give-up on unreachable relays) should be deleted once executed across their relays. |
| 2026-08-18 20:16–20:39 | `digdig` `9060/transcript^82`, `^84`, `^87`, `^88`, `^90`, `^91` (`7a5b9745`) | `nmp` | Offline-first durability across restart is required; "persistence_fault" / faulty-disk fail-safety machinery is 100% deleted; floated keeping unfinished publications in a simple JSON file instead of a database. |
| 2026-08-19 08:34–08:50 | `digdig` `10794/transcript^5`, `^6`, `^7`, `^10` (`cf8ca4ba`) | `nmp` | Durable publishing stays, but transactional guarantees and attempt tracking are unnecessary; a handful of unpublished events should live in something simpler than `redb`. |
| 2026-09-01 14:49 | `digdig` `1220/transcript^7999` (`034e23e7`) | `fava-old` | No schema versions or read paths for old shapes until the codebase has consumers. |
| 2026-09-04 09:34 | `digdig` `1153/transcript^3961` (`01a066cf`) | `fava-new` | **Supersedes 09:26 no-adapter answer**: writing directly from `fava-publications` to a database is massive coupling; storage goes behind a `PublicationStore` adapter. |
| 2026-09-06 13:16 | `digdig` `946/transcript^5995` (`01a07332`) | `fava-new` | Zero database schema changes, legacy support, or backwards-compatibility code while there are no external consumers. |
| 2026-09-30 14:35 | `digdig` `1127/transcript^8` | `fava-new` | **Kills `fava-publications-redb`**: replace the `redb` adapter with a very simple plain file. |
| 2026-10-01 08:47 | `docs/specs/publications.md` L1165 (`01a0f28b`) | `fava-new` | Persist advances in state until a publication becomes terminal in any way (finished, stopped, or failed), then stop persisting it. |
| 2026-10-07 08:12 | `digdig` `5/transcript^3760` | `fava-new` | Storage format and terminal retention belong to the adapter: create `fava-publications-store-json` saving `<app-provided-path>/<publication-id>.json`, deleting or GCing terminated files (KISS). |
| 2026-10-10 09:31 | `digdig` `2716/transcript^1221` (`01a11608`) | `fava-new` | Reject three-case crash-restoration taxonomy: adapter saves the event (signed or unsigned) and later progress updates (signature, routes); restart simply reloads what landed and resumes. |
| 2026-10-23 10:01 | `digdig` `48262/transcript^6251` | `fava-new` | Ordered resolving the inconsistency where the JSON adapter still kept terminal files instead of deleting them immediately (`docs/specs/publications.md` A33). |
| 2026-11-06 14:09–14:11 | `digdig` `49962/transcript^1151`, `^1216` | `fava-new` | Confirmed `fava-publications-redb` is deleted and moved `fava-publications-store-json` into `crates/publications-store/json`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and owned by `fava-publications-store-json` are encoded in the executable BDD suite (`crates/publications-store/json/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Persist unfinished publications per file and reload across restart (Priority: P1)

An app configures `JsonPublicationStore::new(directory)` with a path of its choosing. Loading from a missing or empty directory succeeds cleanly with zero records (and ignores non-JSON files) without creating the directory. Saving an unfinished `PublicationRecord` creates `<directory>/<publication-id>.json`, subsequent saves overwrite that same file with updated progress (signature, additional routed targets, `routing_finished`, partial relay answers), and opening a fresh `JsonPublicationStore` over the same directory after restart reloads every full record intact.

**Why this priority**: Offline-first durability of unfinished publications across app restarts in simple per-publication JSON files is the primary purpose of `fava-publications-store-json`.

**Independent Test**: Construct `JsonPublicationStore` over disposable temporary directories, exercise `load()` on missing/empty directories, save unsigned and updated signed `PublicationRecord`s, inspect `<id>.json` files on disk, and reopen a fresh `JsonPublicationStore` on the same path to verify lossless round-tripping.

**Acceptance Scenarios** (`crates/publications-store/json/tests/features/persistence_and_restart.feature`):

1. **Given** a `JsonPublicationStore` pointed at a directory that does not exist, **When** `load()` runs, **Then** loading succeeds with 0 publications and the directory still does not exist; **Given** an empty directory containing a non-JSON file `"notes.txt"`, **When** `load()` runs, **Then** loading succeeds with 0 publications. *(Maps to `FR-004`)*
2. **Given** a `JsonPublicationStore` in a fresh directory, **When** an unfinished publication authored by `alice` with session `alice` targeting `wss://relay1.example` is saved, **Then** `<directory>/<publication-id>.json` exists; **When** a fresh `JsonPublicationStore` opens the same directory and loads, **Then** 1 publication is loaded matching the original content, unsigned event, session `alice`, unfinished routing, unstopped state, and target `wss://relay1.example`. *(Maps to `FR-001`, `FR-002`)*
3. **Given** a `JsonPublicationStore` in a fresh directory, **When** an unfinished publication authored by `bob` with session `alice` targeting `wss://r1.example` is saved, then updated with a signature, second target `wss://r2.example`, `routing_finished = true`, and an `Accepted { message: "stored" }` answer from `wss://r1.example`, and saved again, **Then** only 1 JSON file exists in the directory; **When** a fresh `JsonPublicationStore` opens the same directory and loads, **Then** 1 publication is loaded with the signed event by `bob`, session `alice`, `routing_finished = true`, targets `[wss://r1.example, wss://r2.example]`, and relay answer `wss://r1.example -> accepted: stored`. *(Maps to `FR-001`, `FR-002`, `FR-005`)*

---

### User Story 2 - Remove JSON files once publications become terminal or stopped (Priority: P1)

When a publication transitions to a terminal state (`PublicationRecord::is_terminal() == true`) — either because the user stopped it or because it is signed with routing finished and every target answered — saving that record removes `<directory>/<publication-id>.json` while leaving other unfinished publications intact. Saving a terminal record whose file was never created (or was already deleted) succeeds cleanly without creating the directory.

**Why this priority**: Keeping only unfinished publications on disk prevents completed or cancelled intents from accumulating forever or resurfacing after restart.

**Independent Test**: Save multiple unfinished records, mark one stopped and another fully answered (accepted + refused), save each terminal record, verify its `<id>.json` is removed while sibling files survive, reopen a fresh store to verify only unfinished records reload, and save a terminal record against a non-existent directory.

**Acceptance Scenarios** (`crates/publications-store/json/tests/features/terminal_retention.feature`):

1. **Given** two saved unfinished publications `"keep-me"` and `"stop-me"`, **When** `"stop-me"` is marked stopped and saved, **Then** `"stop-me"`'s JSON file is removed while `"keep-me"`'s JSON file remains, and reopening a fresh `JsonPublicationStore` loads only `"keep-me"`. *(Maps to `FR-003`)*
2. **Given** a saved signed publication `"finish-me"` with `routing_finished = true`, targets `wss://r1.example` and `wss://r2.example`, and `Accepted` from `wss://r1.example`, **Then** its JSON file still exists; **When** `"finish-me"` receives `Refused { message: "blocked" }` from `wss://r2.example` and is saved, **Then** its JSON file is removed and reopening a fresh `JsonPublicationStore` loads 0 publications. *(Maps to `FR-003`)*
3. **Given** a `JsonPublicationStore` in a directory that does not exist, **When** a stopped publication `"never-saved"` is saved, **Then** `save()` succeeds, the directory is not created, and `load()` returns 0 publications. *(Maps to `FR-003`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Separate per-publication JSON file adapter in an app-provided directory)**: `fava-publications-store-json` MUST implement `fava_publications::PublicationStore` outside `fava-publications`, saving each non-terminal `PublicationRecord` as one plain JSON file at `<directory>/<publication-id>.json` inside an app-provided directory (creating the directory lazily on first non-terminal save).
  - Verbatim quotes:
    > "this should be up to the adapter that's used to persist this kind of stuff. fava-publications shouldn't know/care about what's the algorithm/storage that keeps this information. We should, initially, have a simple fava-publications-store-json that saves a $app-provided-path/<publication-id>.json with the status -- when something is terminated we can either delete or do some type of period GC on those files or something -- KISS, we dont need something super complex, we just need to ensure that a storage concern/details doesn't muddy the waters of the fava-publications crate (or whatever that existing crate is called)"
    *(2026-10-07 08:12 UTC, `digdig` `5/transcript^3760`, `docs/EXPLICIT_REQUIREMENTS.md` L2569)*
    > "publications has a redb adapter??? I don't want that, I want a fucking very simple little nothing file that keeps this kind of stuff, not some lmdb shit"
    *(2026-09-30 14:35 UTC, `digdig` `1127/transcript^8`, `docs/EXPLICIT_REQUIREMENTS.md` L2365)*
    > "yes, fucking move it" *(moving the crate into `crates/publications-store/json`)*
    *(2026-11-06 14:11 UTC, `digdig` `49962/transcript^1216`)*

- **FR-002 (Save progress updates and reload full records across restart)**: `JsonPublicationStore::save` MUST persist the full `PublicationRecord` (signed or unsigned `event`, `session`, `targets`, `answers`, `routing_finished`, `stopped`) and replace `<directory>/<publication-id>.json` when the same publication advances; `JsonPublicationStore::load` on a reopened store MUST return every saved unfinished record intact.
  - Verbatim quotes:
    > "no, the offline-first part *is* needed, stuff like that *is* important"
    *(2026-08-18 20:35 UTC, `digdig` `9060/transcript^87`, `docs/specs/publications.md` L992)*
    > "I didnt say kill durable publish; I'm saying I don't think it MUST be stored in a redb if something simpler would ddo the job  -- all we need is to write it somewhere durable, but those items should always just be in memory"
    *(2026-08-19 08:41 UTC, `digdig` `10794/transcript^7`, `docs/specs/publications.md` L1015)*
    > "2. fava's publishing store adapter saves whatever event we received (i.e. signed, unsigned, whatever) to disk, returns the publication id
    > 3. say a few seconds later a signature arrives, fava sees the signature coming and will persist it, or routing results arrive and will persist it in the file, if it crashes when it was about to write that then, whatever, next time the app restarts it will see the unpublished event without a signature, or without the routes that were received, and it will simply resume the publication process from where it was left off"
    *(2026-10-10 09:31 UTC, `digdig` `2716/transcript^1221`, `docs/specs/publications.md` L1226–1227)*

- **FR-003 (Delete file when a publication becomes terminal or stopped)**: When `publication.is_terminal()` is `true` (explicitly stopped, or signed with routing finished and every target answered), `JsonPublicationStore::save` MUST remove `<directory>/<publication-id>.json`, succeed cleanly if the file is already absent, and leave other unfinished publications' files untouched.
  - Verbatim quotes:
    > "once the write intent has been executed across the relays it was meant to go to (including a GaveUp because one of the relays was not reachable, etc) it should be deleted"
    *(2026-08-15 09:24 UTC, `digdig` `17772/transcript^329`, `docs/specs/publications.md` L968)*
    > "I honestly think NONE of the publish queue should be on a database, it should literally just be a json file or something like that where we keep the events that still haven't achieved \"terminality\" -- I don't know, it should just be simple"
    *(2026-08-18 20:36 UTC, `digdig` `9060/transcript^88`, `docs/specs/publications.md` L998)*
    > "1. yes, the publication should just persist advances in state, but once it becomes terminal in some way we don't keep persisting it"
    *(2026-10-01 08:47 UTC, `docs/specs/publications.md` L1165, Codex `01a0f28b-b64c-79b0-99bd-da5d5317a8bd`)*
    > "1.1. either ask me or resolve the inconsistency of publication persistence."
    *(2026-10-23 10:01 UTC, `digdig` `48262/transcript^6251`, `docs/specs/publications.md` L1344)*

- **FR-004 (Missing or empty directory loads cleanly)**: `JsonPublicationStore::load` MUST return `Ok(Vec::new())` when the configured directory does not yet exist (without creating it) or contains no `.json` files, ignoring non-`.json` entries in the directory.
  - Provenance: Operational behavior of a lazily created app-provided path (`$app-provided-path/<publication-id>.json`, `digdig` `5/transcript^3760`, 2026-10-07) on first launch and after all terminal files are deleted.

- **FR-005 (Plain unversioned JSON, no migrations or fail-safety machinery)**: `JsonPublicationStore` MUST encode and decode `PublicationRecord` directly as plain JSON without schema version fields, migration code, legacy readers, transactional WALs, or disk-fault recovery machinery.
  - Verbatim quotes:
    > "this is 100% not needed. 100%. Complete deletion. Any type of \"persistence error\" is completely fine to just lose the data."
    *(2026-08-18 20:29 UTC, `digdig` `9060/transcript^84`, `docs/specs/publications.md` L982)*
    > "The transactional guarantee of \"publish this\" is NOT needed."
    *(2026-08-19 08:37 UTC, `digdig` `10794/transcript^6`, `docs/specs/publications.md` L1011)*
    > "I said no more schema versions -- it's all version 1 until any of this crap is usable! very far from it"
    *(2026-09-01 14:49 UTC, `digdig` `1220/transcript^7999`, `docs/specs/publications.md` L1040)*
    > "this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava."
    *(2026-09-06 13:16 UTC, `digdig` `946/transcript^5995`, `docs/specs/publications.md` L1059)*

### Key Entities

- **`JsonPublicationStore`**: Cloneable `PublicationStore` adapter holding a `PathBuf` directory and mapping each `PublicationId` to `<directory>/<publication-id>.json`.
- **`PublicationRecord`** (`fava-publications`): Complete durable publication intent (`id`, `event`, `session`, `targets`, `answers`, `routing_finished`, `stopped`) serialized directly as JSON; `is_terminal()` tells the adapter when to delete the file.
- **`StoreFailure`** (`fava-publications`): Opaque persistence error returned when directory I/O or JSON serialization/deserialization fails.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-publications-store-json` or encoded as requirements in its BDD suite:

- **`redb` / `lmdb` or any embedded database engine**: Explicitly killed 2026-09-30 (`1127/transcript^8`) and confirmed deleted 2026-11-06 (`49962/transcript^1151`).
- **Disk-fault "fail safety" machinery, `persistence_fault` states, fsync/WAL transactions, or crash-position taxonomies**: Explicitly rejected 2026-08-18 (`9060/transcript^82`, `^84`, `^87`, `^90`), 2026-08-19 (`10794/transcript^6`), and 2026-10-10 (`2716/transcript^1221`).
- **Schema versions, migrations, or legacy format decoders (including old numeric `PublicationId` files)**: Explicitly forbidden 2026-09-01 (`1220/transcript^7999`), 2026-09-06 (`946/transcript^5995`), and `docs/specs/publications.md` A42.
- **Periodic background GC timer**: Pablo offered immediate deletion or periodic GC on 2026-10-07 (`5/transcript^3760`); immediate deletion on terminal `save()` was selected (`docs/specs/publications.md` A19, A33).
- **In-memory volatile storage retaining terminal records**: Owned by sibling crate `fava-publications-store-memory` (`crates/publications-store/memory`, requested 2026-11-06 `49094/transcript^5620`).
- **Persisting relay attempt counts or acknowledgment timestamps**: Rejected 2026-08-17 (`9060/transcript^47`) and 2026-08-19 (`10794/transcript^10`).

---

## Flagged Gaps & Underdefined Edges *(Not in BDD yet — Tracked in Plan `008`)*

The following gaps exist in current `crates/publications-store/json/src/lib.rs` (tracked in [`specs/008-publications-terminal-and-durability/spec.md`](../../008-publications-terminal-and-durability/spec.md) Defect 5 & Defect 1) and are deliberately NOT encoded as failing BDD scenarios while `src/` is untouched:

1. **Non-atomic `fs::write` in `JsonPublicationStore::save()` (Plan `008` Defect 5)**:
   - *Current code*: `crates/publications-store/json/src/lib.rs:63` overwrites `<directory>/<id>.json` in place with `fs::write`. A process crash or `SIGKILL` mid-write can leave a truncated `.json` file on disk.
   - *Plan `008` proposal*: Write to a unique sibling temp file `<id>.json.<pid>.<seq>.tmp` and atomically replace `<id>.json` via `fs::rename`, cleaning up the temp file on error.
   - *Note for Pablo*: Pablo rejected heavy "faulty disk protection" / "fail safety" machinery without asking first (2026-08-18, `9060/transcript^87`, `^90`), while also expecting a crash mid-save to resume cleanly on next launch (2026-10-10, `2716/transcript^1221`). Temp+rename is a small (~10-line, zero-dependency) POSIX write pattern tracked in Plan `008`.
2. **Truncated or corrupt `.json` file aborts `JsonPublicationStore::load()` (Plan `008` Defect 5)**:
   - *Current code*: `crates/publications-store/json/src/lib.rs:44-48` uses `.collect::<Result<Vec<_>, StoreFailure>>()` over every `*.json` file. One truncated or malformed `.json` file fails `load()`, which aborts `FavaPublications::open()` and `Fava::new()` on every subsequent app launch.
   - *Plan `008` proposal*: Skip individual unreadable or corrupt `.json` files during `load()` (while still ignoring `.tmp` files and returning `Err(StoreFailure)` on directory-level errors other than `NotFound`) so one bad file cannot permanently brick startup.
3. **20-attempt give-up does not yet trigger terminal file deletion (Plan `008` Defect 1, upstream in `fava-publications`)**:
   - *Current code*: `JsonPublicationStore::save` rightly delegates terminality to `publication.is_terminal()`, but because `fava-publications` currently does not mark 20-attempt give-up on `PublicationRecord`, `is_terminal()` stays `false` and `<id>.json` is never removed for gave-up publications until Plan `008` Defect 1 lands in `fava-publications`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified implemented user-described requirements (`FR-001` through `FR-005`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/publications-store/json/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded/superseded behaviors (`redb`, schema migrations, disk-fault fail-safety machinery, or `fava-publications` lifecycle logic outside the store adapter).
- **SC-003**: Plan `008` gaps (non-atomic `fs::write` vs temp+rename, truncated `.json` aborting `load()`, and upstream give-up terminality) are explicitly flagged without altering `src/`.
- **SC-004**: `cargo test -p fava-publications-store-json --test bdd`, `rustfmt --edition 2024 --check crates/publications-store/json/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-publications-store-json --test bdd -- -D warnings` pass cleanly with zero warnings.
