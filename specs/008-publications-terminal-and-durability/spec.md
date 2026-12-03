# Feature Specification: Publications Terminality, Enumeration, Drop Teardown, and Crash-Safe JSON Durability

- **Feature Branch**: `008-publications-terminal-and-durability`
- **Created**: 2026-12-01
- **Updated**: 2026-12-03
- **Status**: Draft
- **Audit Source**: [NMP vs `fava2` Verified Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `008`)
- **Primary Specs**: [Publications](../../docs/specs/publications.md) (A12, A13, A16, A17, A18, A19, A45), [Fava](../../docs/specs/fava.md)

## Problem & Goal

Six concrete durability, lifecycle, and API defects currently affect `fava-publications`, `fava-publications-store-json`, and `fava`:

1. **20-attempt give-up never becomes terminal**: When `wait_for_send` gives up after 20 connection attempts on an unreachable relay (once another relay has accepted the event), `PublicationRecord` records nothing. `unanswered_relays()` stays non-empty, `is_terminal()` stays `false`, `JsonPublicationStore::save` never deletes `<id>.json`, every restart retries the dead relay 20 more times, `RelayDelivery::status()` stays stuck at `"waiting"`, and `emit_intended()` continues projecting the dead relay into the event cache. This violates the user's 2026-08-15 ruling (`docs/specs/publications.md:161, 968`): *"once the write intent has been executed across the relays it was meant to go to (including a GaveUp because one of the relays was not reachable, etc) it should be deleted"*.
2. **No way to list active or restored publications**: Callers have `publication(id)` and `stop_publication(id)`, but no way to discover restored or in-flight publications after restart (`docs/specs/publications.md:1667-1671`, A16).
3. **Dead `Result<(), StoreFailure>` return types**: `FavaPublications::stop`, `FavaPublications::answer`, internal helpers (`change`, `record_relay_answer`, `add_targets`, `apply_route`), `Fava::stop_publication`, and `uniffi_stop_publication` all return `Result<(), StoreFailure>` even though `change()` discards `self.store.save(...)` errors and always returns `Ok(())`. Callers and Swift bindings are forced to handle an impossible error (`docs/specs/publications.md:1674-1681`, A17).
4. **Panic inside `deliver()` wedges `running`**: `FavaPublications::resume` inserts `id` into `self.running` before spawning `deliver()`, and only calls `finish_delivery(id)` afterward. Under default Rust `panic = "unwind"`, a panic inside `deliver()` leaves `id` in `running` forever so future `resume(id)` calls return early.
5. **Non-atomic `JsonPublicationStore::save` and brittle `load()`**: `JsonPublicationStore::save` overwrites `<id>.json` in place with `fs::write`. A crash mid-write leaves a truncated `.json` file that aborts `JsonPublicationStore::load()`, `FavaPublications::open()`, and `Fava::new()` on every subsequent launch.
6. **Detached delivery tasks leak the `Fava` runtime on drop**: `FavaPublications` holds nine separate `Arc` fields with no `Drop`, and `resume()` spawns detached Tokio tasks owning strong clones of `FavaPublications` and `Delivery` (`FavaRouting`, `FavaRelayPools`), plus active `Route`/`SendHandle`/`SendReply` handles and pending `SignerFuture`s. When `Fava` (and all external `FavaPublications` handles) drops while any publication is still retrying an unreachable relay, waiting on a signer, awaiting routing, or awaiting a late `SendReply`, the detached task keeps `FavaPublications`, `FavaRouting`, `OutboxRouter`, `FavaRelayPools`, `FavaEvents`, and `EventStore` worker threads alive indefinitely. Closing this leak is also required for `specs/006-outbox-router-correctness/`'s full `Fava` drop trace and `specs/013-blossom-cli-and-e2e-hardening/`'s `teardown` proof with parked publications (user confirmed 2026-12-03, `docs/specs/publications.md` A45).

This feature resolves all six defects in one pragmatically small, independently landable change while preserving `fava-publications-store-memory`'s intentional terminal-record retention (doctested in `crates/publications-store/memory/README.md`), preserving on-disk durability across `Fava` drop vs explicit `stop()`, and keeping `publications()` as a single-door enumeration method.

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

1. **Given** a delivery task that panics during `deliver()` while `FavaPublications` is still alive, **When** the task unwinds, **Then** the `Weak<Inner>`-backed `Drop` guard upgrades `Inner`, removes `id` from `running` and `signers`, and does **not** call `resume(id)` while `std::thread::panicking()`.
2. **Given** a delivery task that exits normally with `SignError::SignerUnavailable` after a signer was bound concurrently (while `FavaPublications` is still alive), **When** the guard drops without panicking, **Then** `finish_delivery(id)` preserves the existing re-resume behavior.
3. **Given** a delivery task exiting or unwinding after the last `FavaPublications` handle has already dropped, **When** the guard drops, **Then** `Weak::upgrade()` returns `None` and the guard exits as a no-op without mutating state or spawning work.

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

### User Story 6 — Drop-Triggered Delivery Teardown Without Altering Durable State (Priority: P1)

When an app drops `Fava` (and any external `FavaPublications` handles) while one or more publications are still in flight — retrying an unreachable relay, waiting on a slow/offline signer, awaiting an unfinished route, or awaiting a late `SendReply` — every detached delivery task stops promptly and drops its `Route`, `SendHandle`, `SendReply`, and `SignerFuture` handles so `FavaPublications`, `FavaRouting`, `OutboxRouter`, `FavaRelayPools`, `FavaEvents`, and `EventStore` worker threads tear down cleanly. Crucially, drop-triggered shutdown stops only in-memory delivery: it does **not** mark any publication `stopped`, does **not** delete or modify its persisted `<id>.json` record on disk, and emits no callbacks, so reopening `Fava` against the same `PublicationStore` resumes unfinished publications normally.

**Why this priority**: Without drop-triggered teardown, any single parked publication pins the entire `Fava` runtime, relay sockets, and OS worker threads forever — breaking both `specs/006-outbox-router-correctness/`'s full `Fava` teardown and `specs/013-blossom-cli-and-e2e-hardening/`'s `teardown` verification.

**Independent Test**: Construct `FavaPublications` (and `Fava`) backed by `JsonPublicationStore` with publications parked in (a) retrying an unreachable relay, (b) waiting on a `PendingSigner`, (c) waiting on an unfinished `Route`, and (d) waiting on a late `SendReply` after give-up. Drop the `Fava` / `FavaPublications` handle and assert the delivery tasks exit, `SignerFuture` / `Route` / `SendHandle` / `FavaRouting` / `Relay` / `EventCache` handles drop (`Weak::strong_count == 0` / drop signals fire), unfinished `<id>.json` files remain on disk with `stopped == false`, and reopening resumes and completes delivery.

**Acceptance Scenarios**:

1. **Given** a publication actively retrying an unreachable or silent relay, **When** the last `FavaPublications` (or `Fava`) handle drops, **Then** `Inner::drop` cancels the top-level shutdown `CancellationToken`, the delivery task aborts its `sends`/`replies` `JoinSet`s and drops all `SendHandle`s, the persisted `<id>.json` remains on disk with `stopped == false`, no `on_stop` callback fires, and reopening `FavaPublications` against the same `JsonPublicationStore` resumes delivery.
2. **Given** an unsigned publication waiting inside `signer.signature(&event).await` (e.g., an offline remote signer), **When** the last `FavaPublications` (or `Fava`) handle drops, **Then** the delivery task wakes on cancellation and drops the pinned signing future and its `Arc<dyn Signer>`, leaving the unsigned record unstopped on disk so reopening and calling `bind_signer` / `log_in` completes signing and delivery.
3. **Given** a routed publication waiting on an unfinished `Route` (or a gave-up publication whose `replies` `JoinSet` still awaits a late `SendReply`), **When** the last `FavaPublications` (or `Fava`) handle drops, **Then** the delivery task exits, dropping its `Route` (releasing `FavaRouting` / `OutboxRouter`) and aborting `replies` without altering persisted state.
4. **Given** two active publications `A` and `B`, **When** the app explicitly calls `stop(A)` while keeping `FavaPublications` alive, **Then** only `A`'s child cancellation token is cancelled, `A` is marked `stopped = true` and saved (deleting `A`'s `<id>.json` in `JsonPublicationStore`), `on_stop` fires if applicable, and `B` continues delivering unaffected.
5. **Given** `FavaPublications::open(store)` constructed outside any Tokio runtime (no `start_delivery` called), **When** the last handle drops, **Then** `Inner::drop` cancels its `CancellationToken` synchronously without panicking or requiring a Tokio runtime.

---

### Edge Cases

- **Late answer after give-up**: Calling `answer(id, relay, ...)` (or receiving a late `OK` on the released `SendReply`) for a relay already in `record.gave_up` inserts the factual `RelayAnswer` into `record.answers` and removes `relay` from `record.gave_up`.
- **Give-up before `routing_finished` is `true`**: Recording `relay` in `record.gave_up` stops further retries to `relay` immediately, while `is_terminal()` stays `false` until `routing_finished` also becomes `true` and all remaining targets are settled.
- **Give-up with `stopped == true`**: Already terminal; `is_terminal()` remains `true`.
- **Concurrent `JsonPublicationStore::save` for the same `PublicationId`**: Distinct `<pid>.<seq>` temp filenames ensure two concurrent saves cannot truncate each other's temp file before `fs::rename`.
- **Directory-level I/O error in `JsonPublicationStore::load()`**: `NotFound` still returns `Ok(Vec::new())`; unreadable directory permissions still return `Err(StoreFailure)`.
- **`fava-publications-store-memory` unchanged**: Saving a terminal record (including a gave-up terminal record) in `MemoryPublicationStore` retains it in memory, preserving its documented contract and doctest.
- **Drop vs explicit `stop(id)` durability boundary**: Drop-triggered shutdown never mutates `PublicationRecord.stopped`, never calls `PublicationStore::save()`, and never invokes `on_stop`, `on_event`, or `on_intended_relays`. Only explicit `stop(id)` sets `stopped = true` and triggers terminal persistence.
- **No strong `Arc<Inner>` held across `.await`**: Neither `deliver()`, `signed_event()` (specifically across `signer.signature(&event).await`), nor `DeliveryGuard` may hold a strong `Arc<Inner>` across an `.await` point; otherwise `Inner::drop` can never run.
- **Transient `Delivery` access vs in-flight `Route`/`SendHandle`**: Reading `Delivery` (`FavaRouting`, `relay_for`) briefly under `Weak::upgrade()` when opening a route or starting sends avoids pinning `FavaRouting` or `FavaRelayPools` while a task is parked on a signer or after routing has finished; active `Route` and `SendHandle` handles still drop promptly as the cancelled task exits.
- **Biased cancellation select and shutdown race**: Placing `_ = cancellation.cancelled() =>` first in a `biased;` `tokio::select!` inside `deliver()`, combined with `Weak::upgrade()` returning `None` on every post-await state transition, ensures a future becoming ready concurrently with `Inner::drop` cannot write to the store or emit callbacks after shutdown.
- **Terminal publication with open `replies`**: Even after 20-attempt give-up transitions `is_terminal()` to `true` and `JsonPublicationStore` deletes `<id>.json`, a delivery task still awaiting a late `SendReply` on an open connection exits promptly when `Inner::drop` cancels `shutdown`.
- **Held `Live<PublicationState>` handles across drop**: Dropping `FavaPublications` drops `Inner::records` (`Value<PublicationState>`); any caller still holding a `Live<PublicationState>` keeps reading its last snapshot and sees `changed().await` close normally without keeping `Inner` alive.

## Requirements

### Functional Requirements

- **FR-001**: Add `pub gave_up: BTreeSet<RelayUrl>` to `PublicationRecord` (serialized with `PublicationRecord`), recording relays where local delivery gave up after >= 20 connection attempts once accepted elsewhere, while keeping `PublicationRecord::answers` strictly factual (`Accepted` / `Refused`).
- **FR-002**: Update `PublicationRecord::unanswered_relays()` to yield target relays absent from both `answers` and `gave_up`, so `PublicationRecord::is_terminal()`, `FavaPublications::start_sends()`, and `FavaPublications::emit_intended()` treat gave-up relays as settled automatically.
- **FR-003**: Update `RelayDelivery` with `pub gave_up: bool` and update `RelayDelivery::status()` to return `"gave up"` when `answer.is_none() && gave_up`, `"waiting"` when `answer.is_none() && !gave_up`, and `answer.to_string()` when `answer.is_some()`.
- **FR-004**: When `SendResult::GaveUp(reply)` occurs in `FavaPublications::deliver`, persist `relay` into `record.gave_up` (triggering `save()`, terminal deletion in `JsonPublicationStore` if now terminal, and `emit_intended()` update) while still awaiting `reply` on the open connection so any late factual answer is recorded into `answers` and removed from `gave_up`.
- **FR-005**: Expose single-door enumeration `FavaPublications::publications(&self) -> Vec<Live<PublicationState>>`, forwarded by `Fava::publications(&self) -> Vec<Live<PublicationState>>` and projected for Swift as `Fava::publications() -> Vec<Arc<LivePublication>>`. Do not add duplicate `for_event` lookups or cursor pagination.
- **FR-006**: Remove dead `Result<(), StoreFailure>` return types from `FavaPublications::stop`, `FavaPublications::answer`, internal helpers (`change`, `record_relay_answer`, `add_targets`, `apply_route`), `Fava::stop_publication`, and `uniffi_stop_publication`. Retain `Result` error returns on `FavaPublications::open`, `Fava::new`, `FavaPublications::publish`, and `PublishBuilder::start`.
- **FR-007**: Guard spawned delivery tasks in `FavaPublications::resume` with a `Weak<Inner>`-backed `Drop` guard that, when `Inner` is still alive, removes `id` from `running` and `signers` on panic unwind without calling `resume(id)` when `std::thread::panicking()`, preserves `SignerUnavailable` auto-resume on normal exit, and is a no-op once `Inner` has dropped.
- **FR-008**: Make `JsonPublicationStore::save` atomic via sibling temp file `<id>.json.<pid>.<seq>.tmp` (using an `AtomicU64` sequence counter) + `fs::rename`, cleaning up the temp file on write/rename error. Make `JsonPublicationStore::load` ignore non-`.json` files (including `.tmp`) and skip corrupt/unparseable individual `.json` files rather than aborting startup.
- **FR-009**: Keep `fava-publications-store-memory` (`MemoryPublicationStore`) completely unchanged regarding terminal-record retention.
- **FR-010**: Reconcile `docs/specs/publications.md` (A12, A13, A16, A17, A18, A19, A45), `docs/EXPLICIT_REQUIREMENTS.md`, and affected crate READMEs (`crates/fava-publications/README.md`, `crates/publications-store/json/README.md`, `crates/fava/README.md`).
- **FR-011**: Consolidate `FavaPublications` behind a single `Arc<Inner>` owning a top-level `shutdown: CancellationToken` cancelled in `Inner::drop` (lock-free and requiring no Tokio runtime). Allocate per-publication cancellation tokens as children of `shutdown` (`shutdown.child_token()`), and pass only `Weak<Inner>` into spawned delivery tasks, `signed_event()`, and `DeliveryGuard` — upgrading `Weak<Inner>` only around synchronous state transitions (including cloning `Delivery` transiently when opening routes or starting sends) and dropping `Arc<Inner>` before every `.await`.
- **FR-012**: On drop-triggered shutdown (`Inner::drop`), cancel all in-flight delivery tasks and drop their `Route`, `SendHandle`, `SendReply`, and `SignerFuture` handles without setting `PublicationRecord.stopped = true`, calling `PublicationStore::save`, deleting persisted `<id>.json` files, or firing `on_stop` / `on_event` / `on_intended_relays` callbacks, so reopening `Fava` / `FavaPublications` against the same `PublicationStore` resumes unfinished publications normally.

## Success Criteria

- **SC-001**: After 20 connection attempts to an unreachable relay with acceptance elsewhere, `record.is_terminal()` transitions to `true`, `JsonPublicationStore` deletes `<id>.json`, reopening loads zero retries for that publication, `RelayDelivery::status()` reports `"gave up"`, and `emit_intended` drops the unreachable relay.
- **SC-002**: Late factual answers after give-up still overwrite `"gave up"` with factual `Accepted` or `Refused` in `answers`.
- **SC-003**: `Fava::publications()` and `FavaPublications::publications()` return all retained publications (restored and in-session) without extra persistence or duplicate lookup APIs.
- **SC-004**: `stop`, `answer`, and `stop_publication` return `()` in Rust and `Void` in Swift; all in-repo callers and doctests compile with zero warnings.
- **SC-005**: A panicking delivery task clears `running` and `signers` on unwind without respawning itself in a loop.
- **SC-006**: Cross-process `SIGKILL` durability test against `JsonPublicationStore` passes deterministically, and corrupt `.json` / stray `.tmp` files never abort `JsonPublicationStore::load()`.
- **SC-007**: `fava-publications-store-memory` doctests pass untouched.
- **SC-008**: Dropping `Fava` or the last `FavaPublications` handle while publications are actively retrying relays, waiting on a `PendingSigner`, awaiting an unfinished `Route`, or awaiting a late `SendReply` tears down all detached delivery tasks and releases `FavaPublications`, `FavaRouting`, `FavaRelayPools`, `FavaEvents`, and `EventStore` without marking persisted publications `stopped` or deleting `<id>.json`, and reopening against the same `JsonPublicationStore` resumes unfinished publications normally.
