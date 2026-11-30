# Feature Specification: Publications Terminality, Enumeration, and Crash-Safe JSON Durability

- **Feature Branch**: `008-publications-terminal-and-durability`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Source**: [NMP vs `fava2` Verified Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `008`)
- **Primary Specs**: [Publications](../../docs/specs/publications.md) (A12, A13, A16, A17, A18, A19), [Fava](../../docs/specs/fava.md)

## Problem & Goal

Five concrete durability and API defects currently affect `fava-publications`, `fava-publications-store-json`, and `fava`:

1. **20-attempt give-up never becomes terminal**: When `wait_for_send` gives up after 20 connection attempts on an unreachable relay (once another relay has accepted the event), `PublicationRecord` records nothing. `unanswered_relays()` stays non-empty, `is_terminal()` stays `false`, `JsonPublicationStore::save` never deletes `<id>.json`, every restart retries the dead relay 20 more times, `RelayDelivery::status()` stays stuck at `"waiting"`, and `emit_intended()` continues projecting the dead relay into the event cache. This violates the user's 2026-08-15 ruling (`docs/specs/publications.md:161, 968`): *"once the write intent has been executed across the relays it was meant to go to (including a GaveUp because one of the relays was not reachable, etc) it should be deleted"*.
2. **No way to list active or restored publications**: Callers have `publication(id)` and `stop_publication(id)`, but no way to discover restored or in-flight publications after restart (`docs/specs/publications.md:1667-1671`, A16).
3. **Dead `Result<(), StoreFailure>` return types**: `FavaPublications::stop`, `FavaPublications::answer`, internal helpers (`change`, `record_relay_answer`, `add_targets`, `apply_route`), `Fava::stop_publication`, and `uniffi_stop_publication` all return `Result<(), StoreFailure>` even though `change()` discards `self.store.save(...)` errors and always returns `Ok(())`. Callers and Swift bindings are forced to handle an impossible error (`docs/specs/publications.md:1674-1681`, A17).
4. **Panic inside `deliver()` wedges `running`**: `FavaPublications::resume` inserts `id` into `self.running` before spawning `deliver()`, and only calls `finish_delivery(id)` afterward. Under default Rust `panic = "unwind"`, a panic inside `deliver()` leaves `id` in `running` forever so future `resume(id)` calls return early.
5. **Non-atomic `JsonPublicationStore::save` and brittle `load()`**: `JsonPublicationStore::save` overwrites `<id>.json` in place with `fs::write`. A crash mid-write leaves a truncated `.json` file that aborts `JsonPublicationStore::load()`, `FavaPublications::open()`, and `Fava::new()` on every subsequent launch.

This feature resolves all five defects in one pragmatically small, independently landable change while preserving `fava-publications-store-memory`'s intentional terminal-record retention (doctested in `crates/publications-store/memory/README.md`) and keeping `publications()` as a single-door enumeration method.

## User Scenarios & Testing

### User Story 1 — 20-Attempt Give-Up Completes Delivery and Deletes JSON State (Priority: P1)

An app publishes an event to two relays: one accepts it, and the second is unreachable. After 20 connection attempts to the unreachable relay, `fava-publications` gives up locally on that relay, marks it as gave up on `PublicationRecord` without fabricating a relay `Accepted`/`Refused` answer, updates UI status from `"waiting"` to `"gave up"`, clears that relay from intended-relay projections, transitions `is_terminal()` to `true` once signed and routing is finished, and lets `JsonPublicationStore` delete `<id>.json` so restarting the app does not retry the dead relay.

**Why this priority**: Directly fixes a violation of an explicit user requirement, stops infinite restart retry loops, prevents `<id>.json` file leaks, and fixes stuck `"waiting"` UI and stale intended-relay state.

**Independent Test**: Using `fava-transport-mock` and `JsonPublicationStore`, publish to an accepting relay and an unreachable relay, advance 20 failed connection attempts, and verify `record.gave_up` contains the unreachable relay, `record.answers` does not, `RelayDelivery::status()` returns `"gave up"`, `is_terminal()` is `true`, `<id>.json` is removed from disk, intended-relay projection clears the dead relay, reopening loads zero unfinished records, and a late factual answer arriving on an already-open connection still records in `answers` and clears `gave_up`.

**Acceptance Scenarios**:

1. **Given** a signed publication with `routing_finished == true` targeting relays `A` and `B`, where `A` has `Accepted` and `B` has reached 20 connection attempts without answering, **When** `wait_for_send` returns `SendResult::GaveUp`, **Then** `B` is recorded in `record.gave_up`, `B` is absent from `record.answers` and `record.unanswered_relays()`, `record.is_terminal()` is `true`, and `JsonPublicationStore::save` removes `<id>.json`.
2. **Given** the same publication before a late answer arrives, **When** an app reads `record.deliveries()`, **Then** `B`'s `RelayDelivery` has `answer == None`, `gave_up == true`, and `status() == "gave up"`.
3. **Given** a publication that gave up on `B` while `B`'s existing connection stayed open and later sends a factual `OK` frame (or `FavaPublications::answer` is called for `B`), **When** the factual answer is recorded, **Then** `B` is added to `record.answers`, removed from `record.gave_up`, and `RelayDelivery::status()` reflects the factual `accepted` or `refused` answer.
4. **Given** a publication where `B` is in `record.gave_up`, **When** `emit_intended` projects unfinished targets, **Then** `B` is omitted from the intended-relay set.
5. **Given** `MemoryPublicationStore`, **When** a terminal record (stopped, answered, or gave-up) is saved, **Then** `MemoryPublicationStore` continues retaining the record unchanged (preserving its documented contract and README doctest).

---

### User Story 2 — Enumerate Current Publications Through One Door (Priority: P1)

An app opens `Fava` (or `FavaPublications`) backed by `JsonPublicationStore` after a restart and lists every currently retained publication — both restored unfinished intents and in-session publications — so it can render publication progress cards or stop stale intents without having persisted `PublicationId`s separately.

**Why this priority**: Without enumeration, restored publications from `JsonPublicationStore` are unreachable through `Fava::publication(id)`.

**Independent Test**: Publish two intents to `JsonPublicationStore`, reopen `Fava` / `FavaPublications` in a fresh handle, call `publications()`, and assert both live publication states are returned with matching `PublicationId`s and reactive updates.

**Acceptance Scenarios**:

1. **Given** a `FavaPublications` or `Fava` instance with restored and newly published intents, **When** the caller invokes `publications()`, **Then** it receives `Vec<Live<PublicationState>>` containing one live view per retained publication, ordered by `PublicationId`.
2. **Given** a Swift caller using the `uniffi` projection, **When** it calls `fava.publications()`, **Then** it receives `[LivePublication]` matching `fava.publication(id:)`.
3. **Given** an empty store with no publications, **When** `publications()` is called, **Then** it returns an empty vector.

---

### User Story 3 — Infallible Post-Admission Transitions (Priority: P2)

Callers stopping a publication (`Fava::stop_publication`, `FavaPublications::stop`) or reporting an external relay answer (`FavaPublications::answer`) do not unwrap or catch a phantom `StoreFailure` that can never be returned.

**Why this priority**: Removes misleading error plumbing across Rust and Swift surfaces and aligns code with `docs/specs/publications.md` A17.

**Independent Test**: Call `fava.stop_publication(id)`, `publications.stop(id)`, and `publications.answer(id, relay, answer)` without `?` or `.unwrap()` across unit tests, doctests, and UniFFI tests; confirm `Fava::new`, `FavaPublications::open`, `FavaPublications::publish`, and `PublishBuilder::start` retain their `Result` error types.

**Acceptance Scenarios**:

1. **Given** a running publication, **When** the caller invokes `publications.stop(id)`, `publications.answer(id, relay, answer)`, or `fava.stop_publication(id)`, **Then** the call returns `()` directly.
2. **Given** a store whose `save()` fails on post-admission transitions, **When** `stop`, `answer`, `add_targets`, or `apply_route` runs, **Then** in-memory state updates and notifies observers as before without returning an error.
3. **Given** a Swift caller invoking `fava.stopPublication(id)`, **Then** the generated method is non-throwing (`Void`).

---

### User Story 4 — Panic-Safe Delivery Cleanup Without Respawn Loops (Priority: P2)

If a delivery task panics while unwinding (for example, inside a buggy custom `Router` or `Signer` implementation), `fava-publications` clears `id` from `running` and `signers` via a `Drop` guard so the publication is not permanently wedged — and does not auto-resume during unwind so a deterministic panic cannot spin in an infinite respawn loop.

**Why this priority**: Eliminates a permanent runner deadlock under Rust's default unwind mode while avoiding a panic respawn storm.

**Independent Test**: Inject a panicking test signer/relay factory inside a Tokio task, let `deliver()` panic, verify `id` is removed from `running` and `signers` without respawning a second task automatically, and verify a subsequent explicit `bind_signer` / `resume` can run cleanly once the panic condition is resolved.

**Acceptance Scenarios**:

1. **Given** a delivery task that panics during `deliver()`, **When** the task unwinds, **Then** the `Drop` guard removes `id` from `running` and `signers` and does **not** call `self.resume(id)` while `std::thread::panicking()`.
2. **Given** a delivery task that exits normally with `SignError::SignerUnavailable` after a signer was bound concurrently, **When** the guard drops without panicking, **Then** `finish_delivery(id)` preserves the existing re-resume behavior.

---

### User Story 5 — Crash-Safe Atomic `JsonPublicationStore` Writes and Resilient Startup Load (Priority: P1)

When an app process crashes or receives `SIGKILL` mid-save, `<id>.json` is never half-written: writes go to a unique sibling `.tmp` file and atomically replace `<id>.json` via `fs::rename`. On restart, `JsonPublicationStore::load()` ignores stray `.tmp` files and skips any corrupt individual `.json` file so one damaged record cannot brick `Fava::new()`.

**Why this priority**: Protects durable write intents across real OS process crashes and guarantees app launch cannot be permanently bricked by a truncated file.

**Independent Test**: Run a cross-process `SIGKILL` durability test that spawns a child process publishing and updating records in a real `JsonPublicationStore` directory, kills it with `SIGKILL`, and verifies the parent reopens `JsonPublicationStore` / `FavaPublications::open` cleanly with all pre-kill committed records intact; also verify unit tests for stray `.tmp` files and corrupt `.json` files alongside valid `.json` files.

**Acceptance Scenarios**:

1. **Given** a non-terminal `PublicationRecord`, **When** `JsonPublicationStore::save` persists it, **Then** it writes serialized JSON to `<id>.json.<pid>.<seq>.tmp` in the same directory and atomically renames it to `<id>.json`, removing the `.tmp` file if writing or renaming fails.
2. **Given** a directory containing valid `<id>.json` files alongside leftover `*.tmp` files and a truncated/corrupt `<bad>.json` file, **When** `JsonPublicationStore::load()` runs, **Then** it ignores the `.tmp` files, skips the corrupt `.json` file without aborting startup, and returns all valid `PublicationRecord`s.
3. **Given** a real child process committing records through `JsonPublicationStore` and killed via `SIGKILL`, **When** the parent process reopens `JsonPublicationStore`, **Then** `load()` succeeds and every publication committed before `SIGKILL` reloads intact.

---

### Edge Cases

- **Late answer after give-up**: Calling `answer(id, relay, ...)` (or receiving a late `OK` on the released `SendReply`) for a relay already in `record.gave_up` inserts the factual `RelayAnswer` into `record.answers` and removes `relay` from `record.gave_up`.
- **Give-up before `routing_finished` is `true`**: Recording `relay` in `record.gave_up` stops further retries to `relay` immediately, while `is_terminal()` stays `false` until `routing_finished` also becomes `true` and all remaining targets are settled.
- **Give-up with `stopped == true`**: Already terminal; `is_terminal()` remains `true`.
- **Concurrent `JsonPublicationStore::save` for the same `PublicationId`**: Distinct `<pid>.<seq>` temp filenames ensure two concurrent saves cannot truncate each other's temp file before `fs::rename`.
- **Directory-level I/O error in `JsonPublicationStore::load()`**: `NotFound` still returns `Ok(Vec::new())`; unreadable directory permissions still return `Err(StoreFailure)`.
- **`fava-publications-store-memory` unchanged**: Saving a terminal record (including a gave-up terminal record) in `MemoryPublicationStore` retains it in memory, preserving its documented contract and doctest.

## Requirements

### Functional Requirements

- **FR-001**: Add `pub gave_up: BTreeSet<RelayUrl>` to `PublicationRecord` (serialized with `PublicationRecord`), recording relays where local delivery gave up after >= 20 connection attempts once accepted elsewhere, while keeping `PublicationRecord::answers` strictly factual (`Accepted` / `Refused`).
- **FR-002**: Update `PublicationRecord::unanswered_relays()` to yield target relays absent from both `answers` and `gave_up`, so `PublicationRecord::is_terminal()`, `FavaPublications::start_sends()`, and `FavaPublications::emit_intended()` treat gave-up relays as settled automatically.
- **FR-003**: Update `RelayDelivery` with `pub gave_up: bool` and update `RelayDelivery::status()` to return `"gave up"` when `answer.is_none() && gave_up`, `"waiting"` when `answer.is_none() && !gave_up`, and `answer.to_string()` when `answer.is_some()`.
- **FR-004**: When `SendResult::GaveUp(reply)` occurs in `FavaPublications::deliver`, persist `relay` into `record.gave_up` (triggering `save()`, terminal deletion in `JsonPublicationStore` if now terminal, and `emit_intended()` update) while still awaiting `reply` on the open connection so any late factual answer is recorded into `answers` and removed from `gave_up`.
- **FR-005**: Expose single-door enumeration `FavaPublications::publications(&self) -> Vec<Live<PublicationState>>`, forwarded by `Fava::publications(&self) -> Vec<Live<PublicationState>>` and projected for Swift as `Fava::publications() -> Vec<Arc<LivePublication>>`. Do not add duplicate `for_event` lookups or cursor pagination.
- **FR-006**: Remove dead `Result<(), StoreFailure>` return types from `FavaPublications::stop`, `FavaPublications::answer`, internal helpers (`change`, `record_relay_answer`, `add_targets`, `apply_route`), `Fava::stop_publication`, and `uniffi_stop_publication`. Retain `Result` error returns on `FavaPublications::open`, `Fava::new`, `FavaPublications::publish`, and `PublishBuilder::start`.
- **FR-007**: Guard spawned delivery tasks in `FavaPublications::resume` with a `Drop` guard that removes `id` from `running` and `signers` on panic unwind without calling `self.resume(id)` when `std::thread::panicking()`, while preserving `SignerUnavailable` auto-resume on normal exit.
- **FR-008**: Make `JsonPublicationStore::save` atomic via sibling temp file `<id>.json.<pid>.<seq>.tmp` (using an `AtomicU64` sequence counter) + `fs::rename`, cleaning up the temp file on write/rename error. Make `JsonPublicationStore::load` ignore non-`.json` files (including `.tmp`) and skip corrupt/unparseable individual `.json` files rather than aborting startup.
- **FR-009**: Keep `fava-publications-store-memory` (`MemoryPublicationStore`) completely unchanged regarding terminal-record retention.
- **FR-010**: Reconcile `docs/specs/publications.md` (A12, A13, A16, A17, A18, A19) and affected crate READMEs (`crates/fava-publications/README.md`, `crates/publications-store/json/README.md`, `crates/fava/README.md`).

## Success Criteria

- **SC-001**: After 20 connection attempts to an unreachable relay with acceptance elsewhere, `record.is_terminal()` transitions to `true`, `JsonPublicationStore` deletes `<id>.json`, reopening loads zero retries for that publication, `RelayDelivery::status()` reports `"gave up"`, and `emit_intended` drops the unreachable relay.
- **SC-002**: Late factual answers after give-up still overwrite `"gave up"` with factual `Accepted` or `Refused` in `answers`.
- **SC-003**: `Fava::publications()` and `FavaPublications::publications()` return all retained publications (restored and in-session) without extra persistence or duplicate lookup APIs.
- **SC-004**: `stop`, `answer`, and `stop_publication` return `()` in Rust and `Void` in Swift; all in-repo callers and doctests compile with zero warnings.
- **SC-005**: A panicking delivery task clears `running` and `signers` on unwind without respawning itself in a loop.
- **SC-006**: Cross-process `SIGKILL` durability test against `JsonPublicationStore` passes deterministically, and corrupt `.json` / stray `.tmp` files never abort `JsonPublicationStore::load()`.
- **SC-007**: `fava-publications-store-memory` doctests pass untouched.
