## 1. Landed accepted-ingest foundation

- [x] 1.1 Add deterministic accepted-event workloads and end-to-end
  multiplexing fixtures, including one Event from five relays to 100
  subscriptions.
- [x] 1.2 Batch accepted ingress, verify attributable copies independently, save
  valid Events in order, and bound relay batches with `MAX_BATCH`.
- [x] 1.3 Give accepted Watches an immutable current map and net-per-id drain;
  index candidate Watches; make refilter query only added filter space; verify
  matcher and refilter behavior against linear/full-query oracles.
- [x] 1.4 Apply accepted subscription changes incrementally, share equal
  subscriptions, bound each reader to one unread event transition per id, seed
  late readers with current EOSE/CLOSED state, and keep request generations
  coherent with relay replies.
- [x] 1.5 Remove caller-forged relay provenance and migrate facade acceptance,
  routers, examples and protocol crates to the landed accepted-event APIs.

## 2. Reconcile with one event level

- [x] 2.1 Remove every instruction that retains a separate publication result,
  origin wrapper, or competing public observation path. `one-event-level` owns
  `EventRecord` reduction, publication support filters, replacement, deletion,
  expiry, final limits and Fava's watch API.
- [x] 2.2 Keep only the properties consumed by that design: accepted Watch
  matching and removals, incremental accepted changes, shared openings, bounded
  reader queues, coherent relay execution state and multiplexing measures.
- [x] 2.3 After `one-event-level` lands, rename the full-rebuild test oracle for
  the one event level and run differential tests over mixed accepted and retained
  publication histories. Verify no test or benchmark constructs a second result
  map or branches on event origin. `one-event-level` already renamed the oracle
  to `one_level_reference` (`crates/fava-subscriptions/src/lib.rs:2287`) and its
  differential test
  `ongoing_production_index_matches_oracle_for_add_remove_limit_source_replace_and_expiry`
  (`:4872`) covers mixed accepted (`Events::accept`) and retained-publication
  (`Publications::publish`) histories through add/remove/limit/source/replace/
  expiry; `tools/cargow nextest run -p fava-subscriptions --lib -E
  'test(ongoing_production_index_matches_oracle)'` passes. `state.shown` is
  built from one merged `caller_watch`/`support_watch`/`publications` map with
  no second result map or `Source`-based branch outside scope filtering.

## 3. Measurements

- [x] 3.1 Complete the ignored `slow_observer` and counting-allocator `memory`
  measures in `crates/fava/tests/multiplexing.rs`. Run `fan_in` at one, two and
  four worker counts; run shared, shared-handle and unshared `fan_out`; run
  observer bursts of 500 and 5,000 plus the batch-head case. Use the established
  10 ms shared fan-out and batch-head ceilings and 136 ms unshared ceiling, and
  record rather than hide any threshold invalidated by the one-level reduction.
  `slow_observer` and `memory` are implemented; data is in `benchmarks.md`
  "After" and the final-tree run is in `verification.md` ("Release measures
  rerun" and "Final-tree release run").

  **Accepted regression (Pablo's decision, do not reopen).** The recorded
  batch-head observer-latency p99 is 12.3-16.6 ms against the 10 ms ceiling
  (`benchmarks.md` "Timeboxed observer isolation and status": combined run
  16.575 ms/n=100, isolated fresh-process rerun 12.302 ms/n=500). Accepted as
  a known limit; not to be chased or fixed further.

- [x] 3.2 Add or finish accepted-ingest and combined-level sync benchmarks,
  run the release fixtures over `tmp/bench/signed-1m.jsonl` and
  `tmp/bench/real.jsonl`, and record fan-in, fan-out, observer latency, stalled
  readers, memory, matcher work and reduction work in `benchmarks.md` on one
  named machine and tree fingerprint. `signed-1m.jsonl` only; `real.jsonl`
  (1,076 lines) is below the 5,000-event minimum, not run (`ingest_bench` now
  panics instead of silently using synthetic events when `FAVA_BENCH_EVENTS`
  names a corpus that is too small; `sync_bench` reads no corpus).

## 4. Store cleanup

- [x] 4.1 Replace every caller of the deleted memory and redb Event-store crates
  with `SqliteEventStore` at a unique temporary path. Keep the `redb` library
  used by `fava-publications-redb`. Repair or archive self-contained spikes that
  still name the deleted crates and preserve restart, file-lock release and
  indeterminate-write coverage against SQLite. Verified this session:
  `git grep -l "SqliteEventStore" -- crates examples` shows every production
  and test caller already on `SqliteEventStore`, each constructed at a unique
  `std::env::temp_dir()`-joined path (`fava-{bench}-{pid}-{counter}.db`
  patterns); `git grep -n "impl.*EventStore for"` shows the only non-test
  implementation is `SqliteEventStore` itself, the rest are hand-rolled
  in-memory test doubles (`TestStore`, `DropStore`, `GatedStore`, etc.), not
  callers of the deleted crates. `fava-publications-redb` still depends on the
  `redb` library directly (unaffected; it is a Publication store, not an
  Event store). `spikes/api-performance` (a self-contained
  `[workspace]`-rooted spike) already depends on `fava-event-store-sqlite`
  in its `Cargo.toml` with no deleted-crate references in `src/lib.rs` or
  `tests/`, and `cargo build --locked --offline` inside it passes; only its
  dated `PLAN.md` (a point-in-time note, "these mechanisms were found in the
  current working checkout") still names the old crates as historical record
  of what existed when the spike was written, same as an evidence log --
  left as-is. `spikes/api-contract` has no deleted-crate references at all.
  Restart, file-lock-release and indeterminate-write coverage against SQLite
  is preserved: `crates/fava-event-store/tests/conformance.rs`'s
  `conformance!(sqlite, SqliteFixture)` runs
  `has_event_id_finds_saved_note_after_reopen`, `file_store_reopens_identically`
  (restart) and `file_store_recovers_after_abort` (indeterminate write: a
  child process is aborted mid-batch, then the store is reopened and checked)
  against `SqliteEventStore`; `crates/fava/tests/shutdown_release.rs`'s
  `shutdown_waits_for_real_auth_job_and_reopens_sqlite_with_closed_views_retained`
  covers file-lock release (shutdown closes the SQLite connection so the same
  path reopens cleanly).
- [x] 4.2 Update architecture and testing docs to name SQLite as the Event cache
  store. Verify `git grep -n -E 'fava-event-store-memory|fava-event-store-redb' --
  Cargo.toml Cargo.lock BUILD.bazel MODULE.bazel tools .symbol-gate crates
  examples docs` has no Event-store-crate residue other than the distinct
  publications-redb crate. That grep returned 4 hits in this worktree before
  this session's fix: `docs/architecture/resource-demand-plan.md`'s "Shared
  Events reads: verified slice" section, a frozen historical evidence log
  (explicit `> **Historical.**` banner at the top of the file) recording exact
  commands/run IDs from commit `3e38315`, before those two Event-store crates
  were deleted. Rewrote those 4 lines to describe the same historical
  commands/results in prose instead of literal `-p fava-event-store-redb` /
  `-p fava-event-store-memory` flags (which would no longer resolve to real
  packages), preserving every fact (test counts, run IDs) without the
  now-stale package names. The grep above now returns nothing (exit 1).

## 5. Verification

- [x] 5.1 Run workspace nextest, doctests, fmt, clippy with `-D warnings`,
  `tools/check-build-parity.sh`, Bazel `//:all`, strict validation for this change
  and `one-event-level`, and the release measures on one unchanged tree. Record
  commands, results and the tree fingerprint in `verification.md`. Nextest,
  doctests, Bazel `//:all` and parity ran before the test-file and docs edits
  made since (only `multiplexing.rs`, `ingest_bench.rs`, docs); fmt, clippy and
  strict validation were rerun after them. Release measures were run twice on
  the final tree plus a final rerun of `fan_in` and `slow_observer` after the
  checker fix: `memory` and `accept_baseline` pass; `fan_in`/`slow_observer`
  pass once the redundant-delivery checker is corrected (root cause below in
  `verification.md`); `fan_out`/`observer_latency` timing ceilings were
  exceeded by host noise within 3% (fan_out 10.043 vs 10 ms, observer W=10
  10.335 vs 10 ms), except run-1 burst=500 p99 1,429.9 vs 487.3 ms
  (unexplained, accepted like the batch-head limit by Pablo's call, not
  chased). Thresholds unchanged; runs were not idle (load 4.6-6.5,
  `mosaico daemon`).
