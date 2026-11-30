# Implementation Plan: Publications Terminality, Enumeration, and Crash-Safe JSON Durability

- **Branch**: `008-publications-terminal-and-durability`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land five tightly scoped fixes across `fava-publications`, `fava-publications-store-json`, and `fava`:
1. Persist local 20-attempt give-up in `PublicationRecord::gave_up` so `unanswered_relays()`, `is_terminal()`, `RelayDelivery::status()`, `emit_intended()`, and `JsonPublicationStore` deletion all treat give-up as settled while preserving late factual relay answers.
2. Add single-door `publications()` enumeration on `FavaPublications` and `Fava` (plus UniFFI projection).
3. Remove dead `Result<(), StoreFailure>` from `stop`, `answer`, internal mutation helpers, `Fava::stop_publication`, and `uniffi_stop_publication`.
4. Add a `Drop` guard around `deliver()` that clears `running` and `signers` on panic without calling `resume(id)` while `std::thread::panicking()`.
5. Make `JsonPublicationStore::save()` atomic via `<id>.json.<pid>.<seq>.tmp` + `fs::rename`, make `load()` resilient to stray `.tmp` and corrupt `.json` files, and add one cross-process `SIGKILL` durability test.

Leave `fava-publications-store-memory` untouched.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99.1` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Modified crates | `fava-publications`, `fava-publications-store-json`, `fava` (plus caller updates in `examples/fava-repl`) |
| Unchanged crates | `fava-publications-store-memory` (terminal retention stays intact per README doctest) |
| New dependencies | None (uses `std::sync::atomic::AtomicU64`, `std::thread::panicking`, `std::process::Command`) |
| Validation | `fava-publications` unit + doctests, `fava-publications-store-json` unit + doctests + cross-process `SIGKILL` test, `fava-publications-store-memory` doctests, `fava` unit + `scoped-sdk` + doctests, `examples/fava-repl` build/tests, full workspace build |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly enforces the 2026-08-15 user ruling (`docs/specs/publications.md:161, 968`) that give-up deletes durable write intents, the 2026-10-14 20-attempt rule, and A17's post-admission store-error rule. Updates A12, A13, A16, A17, A18, A19 in `docs/specs/publications.md` alongside the change. |
| II. One Owner per Concern | `fava-publications` owns publication state transitions (`gave_up`, `is_terminal()`, `publications()`, `deliver()` lifecycle). `fava-publications-store-json` owns atomic file replacement and resilient JSON loading. `fava-publications-store-memory` retains its own volatile policy. `fava` only forwards `publications()` and `stop_publication()`. |
| III. One Way to Do a Thing | One enumeration method `publications()` returning `Vec<Live<PublicationState>>` (no `for_event`, no cursor pagination). One terminality predicate `PublicationRecord::is_terminal()` shared by delivery, intended-relay projection, and store deletion. |
| IV. Build the Smallest Sound Design | Surgical field addition (`gave_up: BTreeSet<RelayUrl>`), one stack `Drop` guard, one temp-file + `fs::rename` helper, and dead `Result` removal. Zero new crates, zero WAL/fsync machinery, zero background GC timers. |
| V. Prefer Clean Breaks to Technical Debt | Removes dead `Result<(), StoreFailure>` signatures cleanly across all in-repo Rust, REPL, and UniFFI callers in the same change without compatibility aliases or serde migration shims. |

All five constitution principles pass.

## Concrete File-by-File Changes

### 1. `fava-publications` (`crates/fava-publications`)

- **`crates/fava-publications/src/lib.rs`**:
  - `RelayDelivery` (`:114-128`): add `pub gave_up: bool`; update `status(&self)` to return `"gave up"` when `answer.is_none() && gave_up`, `"waiting"` when `answer.is_none() && !gave_up`, and `answer.to_string()` otherwise.
  - `PublicationRecord` (`:137-207`):
    - Add `pub gave_up: BTreeSet<RelayUrl>` (initialized `BTreeSet::new()` in `publish()` at `:673-681`).
    - Update `unanswered_relays(&self)` (`:202-206`) to exclude both `self.answers.contains_key(*relay)` and `self.gave_up.contains(*relay)`.
    - `is_terminal(&self)` (`:164-169`) automatically becomes `true` when signed, `routing_finished`, and `unanswered_relays().next().is_none()` (or `stopped`).
    - Update `deliveries(&self)` (`:190-199`) to include `self.gave_up.iter()` and populate `gave_up: answer.is_none() && self.gave_up.contains(relay)`.
  - `FavaPublications::publications(&self) -> Vec<Live<PublicationState>>` (next to `publication` at `:711-717`): lock `self.records`, return `records.values().map(Value::live).collect()`.
  - `FavaPublications::answer` (`:730-746`): change return type to `()`; when inserting a first factual answer into `publication.answers`, also call `publication.gave_up.remove(&relay)`.
  - `FavaPublications::stop` (`:758-772`): change return type to `()`.
  - Internal helpers: change `change` (`:777`), `record_relay_answer` (`:1080`), `add_targets` (`:1134`) to return `()`, and `apply_route` (`:1145`) to return `bool`; remove unreachable `Err(_) => return` branches in `deliver()` (`:973-981, 1022-1030, 1035-1060, 1068-1074`) and `.ok()?` in `signed_event()` (`:1117-1121`).
  - `FavaPublications::update` (`:824-829`): include `|| publication.gave_up != before.record.gave_up` in the condition that triggers `self.emit_intended(publication.event.id, &records)`.
  - `FavaPublications::deliver` (`:1061-1063`): on `SendResult::GaveUp(reply)`:
    - Call `self.record_give_up(id, relay.clone())` (via `self.change`, inserting `relay` into `publication.gave_up` if `!publication.answers.contains_key(&relay)`).
    - Still spawn `replies.spawn(async move { (relay, reply.await) })` so any late factual answer on the current connection is still captured by `record_relay_answer`.
  - `FavaPublications::resume` (`:906-910`): install `struct DeliveryGuard { publications: FavaPublications, id: PublicationId }` before awaiting `deliver()`; in `impl Drop for DeliveryGuard`:
    - If `std::thread::panicking()`, remove `self.id` from `running` and `signers` only (do **not** call `resume`).
    - Otherwise call `self.publications.finish_delivery(self.id)`.
  - Update doctests (`:464-470`) and unit tests (`:1230+`):
    - Remove `.unwrap()` on `publications.stop(...)` / `publications.answer(...)`.
    - Extend `gives_up_locally_after_twenty_attempts_and_keeps_late_relay_facts` (`:2654`) to assert `record.gave_up.contains(&unreachable_relay)`, `record.is_terminal()`, `RelayDelivery::status() == "gave up"`, `emit_intended` removes `unreachable_relay`, and late answer removes `unreachable_relay` from `gave_up` and records `answers`.
    - Add tests for `publications()` enumeration (empty, populated, restored) and panic unwind in `deliver()` clearing `running` & `signers` without respawning.
- **`crates/fava-publications/src/uniffi.rs`**:
  - Add `uniffi_gave_up_relays(&self) -> Vec<RelayUrl>` on `PublicationRecord` (`:94`).
- **`crates/fava-publications/README.md`**:
  - Document `gave_up`, `"gave up"` delivery status, `publications()`, and infallible `stop`/`answer`.

### 2. `fava-publications-store-json` (`crates/publications-store/json`)

- **`crates/publications-store/json/src/lib.rs`**:
  - Add `static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);`.
  - In `save()` (`:51-65`):
    - Keep `if publication.is_terminal() { /* remove_file, NotFound => Ok */ }` unchanged (now triggers automatically on give-up terminality).
    - For non-terminal saves, construct sibling temp path `self.directory.join(format!("{}.{}.{}.tmp", publication.id, std::process::id(), TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)))`, write bytes, and `fs::rename(&temp, &target)`. On write or rename error, remove `&temp` (ignoring cleanup error) and return `Err(StoreFailure)`.
  - In `load()` (`:31-49`):
    - Keep `NotFound => Ok(Vec::new())` and directory-level `read_dir` error propagation.
    - Keep `.filter(|path| path.extension().is_some_and(|ext| ext == "json"))` (ignores `.tmp` automatically).
    - Replace fatal per-file `.map(...).collect::<Result<_, _>>()` with `.filter_map(...)` that reads and deserializes each `.json` file and skips individual unreadable or corrupt files instead of failing startup.
  - Update existing test at `:154` (`publications.stop(stopped);` without `.unwrap()`).
  - Add unit tests:
    - Give-up terminal record deletes `<id>.json` and does not reload.
    - Stray `.tmp` files and a corrupt `.json` file alongside a valid `.json` file still load the valid record cleanly.
    - Cross-process `SIGKILL` durability test (child process invoked via `std::env::current_exe()` with helper env var commits records to `JsonPublicationStore`, signals parent, loops updating records, parent sends `SIGKILL`, parent reopens `JsonPublicationStore` and asserts all pre-kill committed records reload intact and `load()` succeeds).
- **`crates/publications-store/json/README.md`**:
  - Document atomic temp-write + rename and resilient `load()` skipping corrupt `.json` files and ignoring `.tmp` files.

### 3. `fava` (`crates/fava`) & In-Repo Callers

- **`crates/fava/src/lib.rs`**:
  - Add `pub fn publications(&self) -> Vec<Live<PublicationState>> { self.publications.publications() }` next to `publication` (`:467-469`).
  - Change `pub fn stop_publication(&self, id: PublicationId)` (`:471-473`) to return `()`.
- **`crates/fava/src/uniffi.rs`**:
  - Add `#[uniffi::method(name = "publications")] fn uniffi_publications(&self) -> Vec<Arc<LivePublication>>` (`:154`).
  - Change `uniffi_stop_publication` (`:157-159`) to return `()`.
- **In-repo caller & doc updates**:
  - `crates/fava/tests/scoped_sdk.rs:398` (drop `.unwrap()` on `stop_publication`, add test for `fava.publications()` across reopen).
  - `crates/fava/README.md:226, 476` (drop `?` on `stop_publication`, mention `publications`).
  - `examples/fava-repl/modules/fava/mod.rs:692-700` (update `stop_publication` signature & binding from `Result` to unit; optionally expose `publications`).
  - `examples/fava-repl/modules/fava_publications/README.md:95` (drop `?` on `stop_publication`).

### 4. Canonical Spec Updates

- **`docs/specs/publications.md`**:
  - Reconcile A12 (`:1630-1641`) and A13 (`:1642-1646`): record that 20-attempt give-up records `gave_up` on `PublicationRecord` (keeping `RelayAnswer` strictly factual), settles that target for `unanswered_relays()` / `is_terminal()` / `emit_intended()`, and allows `JsonPublicationStore` to delete the file while still recording any late factual answer on the current connection.
  - Reconcile A16 (`:1667-1671`): record single-door `publications() -> Vec<Live<PublicationState>>`.
  - Reconcile A17 (`:1674-1681`): confirm `stop` and `answer` return `()` (only `open` and `publish` return `Result`).
  - Reconcile A18 (`:1682-1695`): record atomic temp-write + rename and resilient `load()` for `fava-publications-store-json`.
  - Confirm A19 (`:1696-1703`): note `fava-publications-store-memory` intentionally retains terminal records.
