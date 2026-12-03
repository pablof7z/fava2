# Implementation Plan: Publications Terminality, Enumeration, Drop Teardown, and Crash-Safe JSON Durability

- **Branch**: `008-publications-terminal-and-durability`
- **Date**: 2026-12-01
- **Updated**: 2026-12-03
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land six tightly scoped fixes across `fava-publications`, `fava-publications-store-json`, and `fava`:
1. Persist local 20-attempt give-up in `PublicationRecord::gave_up` so `unanswered_relays()`, `is_terminal()`, `RelayDelivery::status()`, `emit_intended()`, and `JsonPublicationStore` deletion all treat give-up as settled while preserving late factual relay answers.
2. Add single-door `publications()` enumeration on `FavaPublications` and `Fava` (plus UniFFI projection).
3. Remove dead `Result<(), StoreFailure>` from `stop`, `answer`, internal mutation helpers, `Fava::stop_publication`, and `uniffi_stop_publication`.
4. Add a `Weak<Inner>`-backed `Drop` guard around `deliver()` that clears `running` and `signers` on panic without calling `resume(id)` while `std::thread::panicking()`, and is a no-op once `Inner` has dropped.
5. Make `JsonPublicationStore::save()` atomic via `<id>.json.<pid>.<seq>.tmp` + `fs::rename`, make `load()` resilient to stray `.tmp` and corrupt `.json` files, and add one cross-process `SIGKILL` durability test.
6. Consolidate `FavaPublications` behind a single `Arc<Inner>` with a top-level shutdown `CancellationToken` cancelled in `Inner::drop`, child per-publication tokens, and `Weak<Inner>` in spawned delivery tasks so dropping `Fava` or the last `FavaPublications` handle tears down all detached delivery tasks and releases `FavaRouting`, `OutboxRouter`, `FavaRelayPools`, `FavaEvents`, and `EventStore` without marking persisted records `stopped`, deleting `<id>.json`, or firing callbacks.

Leave `fava-publications-store-memory` untouched.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99.1` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Modified crates | `fava-publications`, `fava-publications-store-json`, `fava` (plus caller updates in `examples/fava-repl`) |
| Unchanged crates | `fava-publications-store-memory` (terminal retention stays intact per README doctest) |
| New dependencies | None (uses existing `tokio_util::sync::CancellationToken` plus `std::sync::{Weak, atomic::AtomicU64}`, `std::thread::panicking`, `std::process::Command`) |
| Validation | `fava-publications` unit + doctests (including drop-teardown tests), `fava-publications-store-json` unit + doctests + cross-process `SIGKILL` test, `fava-publications-store-memory` doctests, `fava` unit + `scoped-sdk` + doctests, `examples/fava-repl` build/tests, full workspace build |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly enforces the 2026-08-15 user ruling (`docs/specs/publications.md:161, 968`) that give-up deletes durable write intents, the 2026-10-14 20-attempt rule, A17's post-admission store-error rule, and the 2026-12-03 user confirmation to tear down detached `fava-publications` delivery tasks on `Fava` drop (`docs/specs/publications.md` A45). Updates A12, A13, A16, A17, A18, A19, and A45 in `docs/specs/publications.md` alongside the change. |
| II. One Owner per Concern | `fava-publications` owns publication state transitions (`gave_up`, `is_terminal()`, `publications()`, `deliver()` lifecycle, and `Inner::drop` delivery teardown). `fava-publications-store-json` owns atomic file replacement and resilient JSON loading. `fava-publications-store-memory` retains its own volatile policy. `fava` only forwards `publications()` and `stop_publication()`. |
| III. One Way to Do a Thing | One enumeration method `publications()` returning `Vec<Live<PublicationState>>` (no `for_event`, no cursor pagination). One terminality predicate `PublicationRecord::is_terminal()` shared by delivery, intended-relay projection, and store deletion. One drop-based teardown path via `Inner::drop` (no separate `close()` / `shutdown()` API). |
| IV. Build the Smallest Sound Design | Surgical field addition (`gave_up: BTreeSet<RelayUrl>`), single `Arc<Inner>` with existing `tokio-util` `CancellationToken` child hierarchy + `Weak<Inner>`, one stack `Drop` guard, one temp-file + `fs::rename` helper, and dead `Result` removal. Zero new crates, zero WAL/fsync machinery, zero background GC timers. |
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
  - `FavaPublications` (`:397-411`) & `Inner`:
    - Consolidate the nine separate `Arc` fields behind a single `inner: Arc<Inner>` owning `store`, `records`, `emitted`, `stopped`, `intended`, `delivery`, `running`, `signers`, `bound_signers`, and a top-level `shutdown: CancellationToken`.
    - Implement `Drop for Inner` calling `self.shutdown.cancel()` synchronously (lock-free, requiring no Tokio runtime so `FavaPublications::open` outside a runtime drops cleanly).
    - Drop-triggered shutdown must **not** mutate `PublicationRecord.stopped`, call `PublicationStore::save`, delete persisted `<id>.json` files, or invoke `on_stop` / `on_event` / `on_intended_relays`.
  - `FavaPublications::publications(&self) -> Vec<Live<PublicationState>>` (next to `publication` at `:725-731`): lock `self.inner.records`, return `records.values().map(Value::live).collect()`.
  - `FavaPublications::answer` (`:744-760`): change return type to `()`; when inserting a first factual answer into `publication.answers`, also call `publication.gave_up.remove(&relay)`.
  - `FavaPublications::stop` (`:772-786`): change return type to `()`. Cancelling the per-publication child token stops only that publication while setting `stopped = true`, saving, and firing `on_stop` when appropriate.
  - Internal helpers: change `change` (`:791`), `record_relay_answer` (`:1094`), `add_targets` (`:1148`) to return `()`, and `apply_route` (`:1159`) to return `bool`; remove unreachable `Err(_) => return` branches in `deliver()` (`:986-995, 1035-1044, 1050-1074, 1081-1088`) and `.ok()?` in `signed_event()` (`:1131-1135`).
  - `FavaPublications::update` (`:838-843`): include `|| publication.gave_up != before.record.gave_up` in the condition that triggers `self.emit_intended(publication.event.id, &records)`.
  - `FavaPublications::resume` (`:901-925`):
    - Check that `delivery` is installed without capturing `Delivery` long-term in the spawned task.
    - Allocate per-publication cancellation via `let cancellation = self.inner.shutdown.child_token();`.
    - Downgrade `let weak = Arc::downgrade(&self.inner);` and move only `weak` (never a strong `FavaPublications` clone or `Delivery`) into the spawned Tokio task.
    - Install `struct DeliveryGuard { inner: Weak<Inner>, id: PublicationId }` before awaiting `deliver(weak, id, cancellation)`. In `impl Drop for DeliveryGuard`:
      - Upgrade `self.inner.upgrade()`; if `None` (`Inner` already dropped), return immediately as a no-op.
      - Otherwise reconstruct `FavaPublications { inner }`; if `std::thread::panicking()`, remove `self.id` from `running` and `signers` only (do **not** call `resume`); otherwise call `finish_delivery(self.id)`.
  - `deliver(weak: Weak<Inner>, id: PublicationId, cancellation: CancellationToken)` (`:960-1092`) and `signed_event(weak: Weak<Inner>, id: PublicationId, event: Arc<Event>)` (`:1113-1146`):
    - Upgrade `weak` strictly around synchronous state transitions (including cloning `Delivery` transiently when opening a `Route` or calling `start_sends`) and drop `Arc<Inner>` before every `.await` (`signer.signature(&event).await`, `route_progress.changed().await`, `sends.join_next()`, `replies.join_next()`).
    - If `weak.upgrade()` returns `None` at any step, abort `sends`/`replies` and return without writing to the store or firing callbacks.
    - Use `biased;` in `tokio::select!` with `_ = cancellation.cancelled() => { sends.abort_all(); replies.abort_all(); return; }` as the first arm so shutdown wins any readiness race and drops `Route`, `SendHandle`, `SendReply`, and the pinned `signing` future (`SignerFuture` + `Arc<dyn Signer>`).
    - On `SendResult::GaveUp(reply)` (`:1075-1077`):
      - Upgrade `weak` synchronously and call `record_give_up(id, relay.clone())` (via `change`, inserting `relay` into `publication.gave_up` if `!publication.answers.contains_key(&relay)`).
      - Still spawn `replies.spawn(async move { (relay, reply.await) })` so any late factual answer on the current connection is still captured by `record_relay_answer` (and aborted promptly on `Inner::drop` or `stop(id)`).
  - Update doctests (`:464-476`) and unit tests (`:1254+`):
    - Remove `.unwrap()` on `publications.stop(...)` / `publications.answer(...)`.
    - Extend `gives_up_locally_after_twenty_attempts_and_keeps_late_relay_facts` (`:2685`) to assert `record.gave_up.contains(&unreachable_relay)`, `record.is_terminal()`, `RelayDelivery::status() == "gave up"`, `emit_intended` removes `unreachable_relay`, and late answer removes `unreachable_relay` from `gave_up` and records `answers`.
    - Add tests for `publications()` enumeration (empty, populated, restored), panic unwind in `deliver()` clearing `running` & `signers` without respawning, explicit `stop(A)` leaving `B` running, non-runtime `FavaPublications::open` drop, and drop-triggered teardown across all four parked states (retrying unreachable relay, waiting on `PendingSigner`, waiting on unfinished `Route`, waiting on late `SendReply` after give-up) asserting `Weak` / handle drop, untouched `<id>.json` (`stopped == false`, zero `on_stop` callbacks), and successful resume on reopen.
- **`crates/fava-publications/src/uniffi.rs`**:
  - Add `uniffi_gave_up_relays(&self) -> Vec<RelayUrl>` on `PublicationRecord` (`:94`).
- **`crates/fava-publications/README.md`**:
  - Document `gave_up`, `"gave up"` delivery status, `publications()`, infallible `stop`/`answer`, and drop-triggered delivery teardown vs `stop(id)`.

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
  - Add `pub fn publications(&self) -> Vec<Live<PublicationState>> { self.inner.publications.publications() }` next to `publication` (`:541-543`).
  - Change `pub fn stop_publication(&self, id: PublicationId)` (`:545-547`) to return `()`.
  - Add a drop-teardown test confirming dropping `Fava` with parked publications tears down detached delivery tasks and releases `FavaRouting`, `FavaRelayPools`, `FavaEvents`, and `EventStore` while leaving unfinished `<id>.json` records intact on disk for restart.
- **`crates/fava/src/uniffi.rs`**:
  - Add `#[uniffi::method(name = "publications")] fn uniffi_publications(&self) -> Vec<Arc<LivePublication>>` (`:210`).
  - Change `uniffi_stop_publication` (`:214-216`) to return `()`.
- **In-repo caller & doc updates**:
  - `crates/fava/tests/scoped_sdk.rs:398` (drop `.unwrap()` on `stop_publication`, add test for `fava.publications()` across reopen).
  - `crates/fava/README.md:226, 476` (drop `?` on `stop_publication`, mention `publications`).
  - `examples/fava-repl/modules/fava/mod.rs:692-700` (update `stop_publication` signature & binding from `Result` to unit; optionally expose `publications`).
  - `examples/fava-repl/modules/fava_publications/README.md:95` (drop `?` on `stop_publication`).

### 4. Canonical Spec Updates

- **`docs/specs/publications.md`** & **`docs/EXPLICIT_REQUIREMENTS.md`**:
  - Reconcile A12 (`:1630-1641`) and A13 (`:1642-1646`): record that 20-attempt give-up records `gave_up` on `PublicationRecord` (keeping `RelayAnswer` strictly factual), settles that target for `unanswered_relays()` / `is_terminal()` / `emit_intended()`, and allows `JsonPublicationStore` to delete the file while still recording any late factual answer on the current connection.
  - Reconcile A16 (`:1667-1671`): record single-door `publications() -> Vec<Live<PublicationState>>`.
  - Reconcile A17 (`:1674-1681`): confirm `stop` and `answer` return `()` (only `open` and `publish` return `Result`).
  - Reconcile A18 (`:1682-1695`): record atomic temp-write + rename and resilient `load()` for `fava-publications-store-json`.
  - Confirm A19 (`:1696-1703`): note `fava-publications-store-memory` intentionally retains terminal records.
  - Mark A45 (drop-triggered delivery teardown via `Arc<Inner>` + shutdown `CancellationToken` + `Weak<Inner>`, already recorded alongside the 2026-12-03 ledger entry) as implemented once code lands.
