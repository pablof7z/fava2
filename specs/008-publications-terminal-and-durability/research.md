# Research & Design Decisions: Publications Terminality, Enumeration, Drop Teardown, and Crash-Safe JSON Durability

## 1. Separating Local Give-Up (`gave_up`) from Factual Relay Answers (`answers`)

- **Problem**: `docs/specs/publications.md` carries two historical constraints that appeared in tension:
  1. **User ruling (2026-08-15, `01a004ac`, `docs/specs/publications.md:161, 968`)**: *"once the write intent has been executed across the relays it was meant to go to (including a GaveUp because one of the relays was not reachable, etc) it should be deleted."*
  2. **Factual relay answers (A9 / `0b8394b4`, `docs/specs/publications.md:1619-1621, 1639-1640`)**: `RelayAnswer` must remain strictly factual (`Accepted` or `Refused` from the relay itself), never an invented refusal, and a late factual answer arriving on an already-open connection must still be recorded.
- **Decision**: Add `pub gave_up: BTreeSet<RelayUrl>` on `PublicationRecord` (rather than adding a `RelayAnswer::GaveUp` variant).
- **Rationale**:
  - Preserves `RelayAnswer` as pure relay-supplied facts (`Accepted`, `Refused`), honoring A9 without breaking any match exhaustiveness on `RelayAnswer`.
  - Excludes gave-up relays from `unanswered_relays()`, which simultaneously fixes all four downstream bugs in one place:
    1. `is_terminal()` becomes `true` once signed, `routing_finished`, and all targets are in `answers ∪ gave_up` -> `JsonPublicationStore::save` deletes `<id>.json`.
    2. `start_sends()` skips gave-up relays (no restart retry loop).
    3. `emit_intended()` stops projecting dead relays into `fava-events` / `fava-event-store` (`update()` checks `publication.gave_up != before.record.gave_up`).
    4. `RelayDelivery::status()` reports `"gave up"` instead of staying stuck at `"waiting"`.
  - When a late factual answer arrives via the released `SendReply` (or manual `answer()`), `answer()` records it in `answers` and removes `relay` from `gave_up`, preserving `gives_up_locally_after_twenty_attempts_and_keeps_late_relay_facts` (`crates/fava-publications/src/lib.rs:2654`).
  - No serde compatibility shim (`#[serde(default)]`) is required under Constitution Principle V (*"fava2 has no external consumers ... Compatibility shims, aliases and migrations for superseded fava2 implementations are prohibited"*).
- **Alternatives considered**:
  - Adding `RelayAnswer::GaveUp`: rejected because `RelayAnswer` represents what a relay answered, not local retry exhaustion, and would pollute `accepted_relays()` / `answers` semantics.
  - Keeping `gave_up` in-memory only: rejected because a restart before all other relays finish would retry the already-given-up relay, and `JsonPublicationStore::save(&PublicationRecord)` only inspects `PublicationRecord::is_terminal()`.

## 2. Keeping `fava-publications-store-memory` Unchanged

- **Decision**: Do **not** evict terminal records inside `MemoryPublicationStore::save`.
- **Rationale**: Phase 3 verification (`verify-3-core-store-crypto.md` §2b) confirmed that `crates/publications-store/memory/README.md:11-12, 46-49` explicitly documents and doctests that saving a `stopped = true` record retains it in `MemoryPublicationStore::load()`. `MemoryPublicationStore` is a volatile test/REPL adapter; changing it would violate its documented contract.

## 3. Single-Door `publications()` Enumeration

- **Decision**: Add `pub fn publications(&self) -> Vec<Live<PublicationState>>` on `FavaPublications`, forwarded by `Fava::publications(&self) -> Vec<Live<PublicationState>>` and projected on `Fava` for Swift as `publications() -> Vec<Arc<LivePublication>>`.
- **Rationale**:
  - Mirrors `publication(&self, id: PublicationId) -> Option<Live<PublicationState>>` directly: callers get live handles to every retained publication in `PublicationId` map order with a single lock acquisition.
  - Satisfies `docs/specs/publications.md` A16 without adding a `PublicationsSnapshot` wrapper type, a `for_event(EventId)` duplicate accessor, or cursor pagination — respecting Constitution Principle III (One Way to Do a Thing) and Principle IV (Build the Smallest Sound Design).
  - Callers wanting to filter by event ID, status, or unfinished state simply filter the returned `Vec<Live<PublicationState>>` via `.snapshot().record`.

## 4. Removing Dead `Result<(), StoreFailure>` Across Public and Internal Helpers

- **Decision**: Remove `Result<(), StoreFailure>` from:
  - `FavaPublications::stop` (`crates/fava-publications/src/lib.rs:758`)
  - `FavaPublications::answer` (`crates/fava-publications/src/lib.rs:730`)
  - Internal helpers `change`, `record_relay_answer`, `add_targets`, and `apply_route` (returning `bool` directly) (`crates/fava-publications/src/lib.rs:777, 1080, 1134, 1145`)
  - `Fava::stop_publication` (`crates/fava/src/lib.rs:471`)
  - `Fava::uniffi_stop_publication` (`crates/fava/src/uniffi.rs:157`)
- **Rationale**:
  - `change()` (`lib.rs:784`) intentionally discards `self.store.save(&state.record)` errors (`let _ = self.store.save(...)`) per `docs/specs/publications.md` A17 (*"That is the only place a store failure reaches a caller. After admission each transition updates memory and notifies observers whatever the store's result"*).
  - Returning `Ok(())` unconditionally forced Rust callers, tests, REPL bindings, and Swift `try fava.stopPublication(id)` to handle an error path that can never execute.
  - `FavaPublications::open`, `Fava::new`, `FavaPublications::publish`, and `PublishBuilder::start` keep their `Result` signatures unchanged because `load()` and initial admission `save()` genuinely surface `StoreFailure`.

## 5. Panic-Safe Delivery `Drop` Guard Without Unwind Respawn

- **Decision**: Wrap `deliver()` inside a stack-allocated `DeliveryGuard { inner: Weak<Inner>, id: PublicationId }` in the spawned Tokio task in `FavaPublications::resume()`.
- **Rationale**:
  - Holding `Weak<Inner>` rather than a strong `FavaPublications` clone guarantees the guard itself never prevents `Inner::drop` from firing when external handles drop.
  - When `self.inner.upgrade()` returns `None` (`Inner` has already dropped), `Drop` exits immediately as a no-op without mutating state, touching the store, or spawning work.
  - When `Inner` is still alive and exiting normally, `Drop` reconstructs `FavaPublications { inner }` and calls `finish_delivery(self.id)` (which removes `id` from `running`, checks `SignerUnavailable` + bound signer, and calls `resume(id)` if a signer was bound concurrently).
  - When `Inner` is still alive and `std::thread::panicking()` is `true`, `Drop` removes `self.id` from `running` and `signers` ONLY, and explicitly **skips** `resume(self.id)`.
  - Why skipping `resume` on panic matters: if a custom `Router` or `Signer` panics deterministically, auto-resuming during unwind would spawn an unbounded hot panic loop. Clearing `running` and `signers` unblocks future explicit recovery (e.g., `bind_signer` or `stop`) with zero respawn storm.
  - Lock safety on panic: `running` and `signers` locks are never held across `.await` points inside `deliver()`, so they will not be poisoned by a panic inside a router, signer, or relay call.

## 6. Atomic `JsonPublicationStore::save`, Resilient `load()`, and `SIGKILL` Proof

- **Decision**:
  1. **Atomic `save()`**: Write JSON bytes to `<directory>/<id>.json.<pid>.<seq>.tmp` using a process-wide `static SEQUENCE: AtomicU64 = AtomicU64::new(0)`, then `fs::rename(&temp, &target)`. If `fs::write` or `fs::rename` fails, attempt `let _ = fs::remove_file(&temp)` before returning `Err(StoreFailure)`.
  2. **Resilient `load()`**: Keep `NotFound -> Ok(Vec::new())` and propagate directory-level `read_dir` errors as `Err(StoreFailure)`. Ignore non-`.json` files (including any stray `*.tmp` from interrupted writes). For individual `*.json` files, if `fs::read` or `serde_json::from_slice` fails on one corrupt file, skip that file rather than aborting the entire `load()` and bricking `Fava::new()`.
  3. **Cross-process `SIGKILL` test**: Add one self-re-executing integration test (spawning `std::env::current_exe()` with a helper env var, avoiding any extra binary crate or build complexity) that writes records via `JsonPublicationStore` in a loop, signals readiness after committing baseline records, receives `SIGKILL` from the parent, and verifies the parent reopens `JsonPublicationStore` cleanly with every committed baseline record intact and zero startup failure from any interrupted write.
- **Rationale**:
  - Matches the original design intent (`1127/transcript^191`: *"Each save replaces that file through a temporary write and rename"*).
  - Adding `<pid>.<seq>` prevents concurrent saves for the same `PublicationId` from racing on the same `.tmp` path.
  - Skipping a corrupt individual `.json` file matches `docs/specs/publications.md` A17 (losing a damaged persistence entry is preferable to trapping the app on launch forever).
  - No `sync_all` / `fsync` directory ceremony or WAL machinery is added — atomic same-directory temp-write + `rename` solves process-crash tearing cleanly with minimal code.

## 7. Drop-Triggered Delivery Teardown (`Arc<Inner>` + Shutdown `CancellationToken` + `Weak<Inner>`)

- **Problem**: `FavaPublications` currently holds nine separate `Arc` fields (`crates/fava-publications/src/lib.rs:397-411`) with no `Drop`, and `resume()` (`:901-925`) spawns detached Tokio tasks owning strong clones of `FavaPublications` and `Delivery` (`FavaRouting`, `relay_for` capturing `FavaRelayPools`), plus live `Route`, `SendHandle`, `SendReply`, and `SignerFuture` handles. If any publication is still retrying an unreachable relay, waiting on a slow/offline signer, awaiting an unfinished route, or awaiting a late `SendReply` when `Fava` (and all external `FavaPublications` handles) drops, the detached task stays alive indefinitely and pins `FavaPublications`, `FavaRouting`, `OutboxRouter`, `FavaRelayPools`, `FavaEvents`, and `EventStore` worker threads. Closing this leak is required for `specs/006-outbox-router-correctness/`'s full `Fava` drop trace and `specs/013-blossom-cli-and-e2e-hardening/`'s `teardown` proof with parked publications (user confirmed 2026-12-03, `docs/specs/publications.md` A45).
- **Decision**:
  1. Consolidate `FavaPublications` behind one `Arc<Inner>` owning all shared state plus a top-level `shutdown: CancellationToken` (already available via `tokio-util`, zero new dependencies).
  2. Implement `Drop for Inner` to call `self.shutdown.cancel()` synchronously.
  3. Allocate per-publication cancellation tokens as children of `shutdown` (`self.inner.shutdown.child_token()`), so `stop(id)` cancels only that publication while `Inner::drop` cancels every active delivery task at once.
  4. Pass only `Weak<Inner>` into spawned delivery tasks, `signed_event()`, and `DeliveryGuard`. Upgrade `Weak<Inner>` only around synchronous state transitions (including cloning `Delivery` transiently when opening a `Route` or starting sends) and drop `Arc<Inner>` before every `.await`.
  5. Use `biased;` in `deliver()`'s `tokio::select!` with `_ = cancellation.cancelled() => { sends.abort_all(); replies.abort_all(); return; }` first.
  6. Keep drop-triggered shutdown strictly in-memory: never set `PublicationRecord.stopped = true`, never call `PublicationStore::save()`, never delete `<id>.json`, and never invoke `on_stop`, `on_event`, or `on_intended_relays`.
- **Rationale**:
  - **Synchronous `Inner::drop` with no Tokio runtime requirement**: `CancellationToken::cancel()` is lock-free and works outside any Tokio runtime, preserving `FavaPublications::open(store)`'s documented contract ("Needs no Tokio runtime").
  - **Zero strong cycle across `.await`**: Because no spawned task, `signed_event()` future, or `DeliveryGuard` holds an `Arc<Inner>` across an `.await`, dropping `Fava` (and any external `FavaPublications` clones) brings `Inner`'s strong count to `0` synchronously and cancels `shutdown` immediately.
  - **Transient `Delivery` access**: Reading `Delivery` only under short-lived `Weak::upgrade()` avoids pinning `FavaRouting` or `FavaRelayPools` while a task is parked on a `PendingSigner` or waiting on a late `SendReply`; any active `Route`, `SendHandle`, `SendReply`, and `SignerFuture` still drop promptly as the cancelled task exits.
  - **Biased cancellation + post-await `Weak::upgrade()` check**: Prevents a concurrent completion (e.g., signer resolving or relay answering right as `Fava` drops) from writing to `PublicationStore` or invoking callbacks after teardown has started.
  - **Durable restart contract preserved**: Leaving persisted `<id>.json` files intact (`stopped == false`) guarantees that dropping and reopening `Fava` against the same `JsonPublicationStore` resumes unfinished publications normally — cleanly separating process/handle teardown from explicit `stop(id)`.
  - **External `Live<PublicationState>` handles**: Dropping `Inner::records` drops the `Value<PublicationState>` owners; callers still holding `Live<PublicationState>` retain their last snapshot and observe `changed().await` closing cleanly without retaining `Inner`.
  - **Consistent with `fava2` RAII teardown**: Matches `fava-relay`'s `Arc<Inner>` + `Drop` shutdown pattern (`crates/fava-relay/src/relay.rs:554`) and `fava-subscriptions`'s drop-driven demand release.
- **Alternatives considered**:
  - Adding an explicit `FavaPublications::shutdown()` / `Fava::close()` method: rejected because `fava2` uses Rust `Drop` for runtime teardown across `fava-relay`, `fava-subscriptions`, and `fava-router-outbox`, and requiring an explicit call creates a second lifecycle door apps can forget.
  - Storing `tokio::task::JoinHandle`s in `Inner` and aborting them in `Inner::drop`: rejected because `Inner::drop` would have to lock a `Mutex`, would not compose cleanly with per-publication `stop(id)` child tokens, and would bypass cooperative cancellation at the `select!` boundary.
  - Calling `stop(id)` for every active publication inside `Inner::drop`: rejected because `stop(id)` sets `PublicationRecord.stopped = true` and causes `JsonPublicationStore` to delete `<id>.json`, destroying offline-first restart durability.
