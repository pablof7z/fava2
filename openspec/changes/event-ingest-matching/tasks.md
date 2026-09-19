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
- [ ] 2.3 After `one-event-level` lands, rename the full-rebuild test oracle for
  the one event level and run differential tests over mixed accepted and retained
  publication histories. Verify no test or benchmark constructs a second result
  map or branches on event origin.

## 3. Measurements

- [ ] 3.1 Complete the ignored `slow_observer` and counting-allocator `memory`
  measures in `crates/fava/tests/multiplexing.rs`. Run `fan_in` at one, two and
  four worker counts; run shared, shared-handle and unshared `fan_out`; run
  observer bursts of 500 and 5,000 plus the batch-head case. Use the established
  10 ms shared fan-out and batch-head ceilings and 136 ms unshared ceiling, and
  record rather than hide any threshold invalidated by the one-level reduction.
- [ ] 3.2 Add or finish accepted-ingest and combined-level sync benchmarks,
  run the release fixtures over `tmp/bench/signed-1m.jsonl` and
  `tmp/bench/real.jsonl`, and record fan-in, fan-out, observer latency, stalled
  readers, memory, matcher work and reduction work in `benchmarks.md` on one
  named machine and tree fingerprint.

## 4. Store cleanup

- [ ] 4.1 Replace every caller of the deleted memory and redb Event-store crates
  with `SqliteEventStore` at a unique temporary path. Keep the `redb` library
  used by `fava-publications-redb`. Repair or archive self-contained spikes that
  still name the deleted crates and preserve restart, file-lock release and
  indeterminate-write coverage against SQLite.
- [ ] 4.2 Update architecture and testing docs to name SQLite as the Event cache
  store. Verify `git grep -n -E 'fava-event-store-memory|fava-event-store-redb' --
  Cargo.toml Cargo.lock BUILD.bazel MODULE.bazel tools .symbol-gate crates
  examples docs` has no Event-store-crate residue other than the distinct
  publications-redb crate.

## 5. Verification

- [ ] 5.1 Run workspace nextest, doctests, fmt, clippy with `-D warnings`,
  `tools/check-build-parity.sh`, Bazel `//:all`, strict validation for this change
  and `one-event-level`, and the release measures on one unchanged tree. Record
  commands, results and the tree fingerprint in `verification.md`.
