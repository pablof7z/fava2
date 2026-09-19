# Verification

## Before

### Task 1.3 — red tests at `ef6e1f5`

Command:

```sh
tools/cargow nextest run -p fava-subscriptions --test stream --locked --offline \
  -E 'test(a_relays_eose_is_for_the_request_the_results_show) | test(a_reader_started_after_eose_yields_it)'
```

Both failed on the pre-built carry tree:

```text
FAIL [   0.013s] (1/2) fava-subscriptions::stream a_relays_eose_is_for_the_request_the_results_show
  stderr:
    thread 'a_relays_eose_is_for_the_request_the_results_show' panicked at crates/fava-subscriptions/tests/stream.rs:645:5:
    R must show no EOSE: its EOSE was for the request the results no longer reflect

FAIL [   2.016s] (2/2) fava-subscriptions::stream a_reader_started_after_eose_yields_it
  stderr:
    thread 'a_reader_started_after_eose_yields_it' panicked at crates/fava-subscriptions/tests/stream.rs:39:10:
    the subscription yielded nothing: Elapsed(())

Summary [2.016s] 2 tests run: 0 passed, 2 failed, 17 skipped
```

The first failure is the immediate read after changing the author to Bob. The
second timeout is the assertion that the late reader yields R's EOSE after its
current event. No `next()` is called before the steps specified by task 1.3.

## Before, on master

Current-world note: this checkout is branch `integration` at `e393409`, the
task's requested post-dependency baseline. Per-relay status items landed since
the carry tree, so the tests retain the event and EOSE assertions and also
assert the seeded `RelayAdded` item between them.

Command:

```sh
tools/cargow nextest run -p fava-subscriptions --test stream --locked --offline \
  -E 'test(a_relays_eose_is_for_the_request_the_results_show) | test(a_reader_started_after_eose_yields_it)'
```

Result: expected failure, exit 100; 0 passed, 2 failed, 27 skipped.

```text
FAIL [   0.026s] (1/2) fava-subscriptions::stream a_relays_eose_is_for_the_request_the_results_show
  stderr:
    thread 'a_relays_eose_is_for_the_request_the_results_show' panicked at crates/fava-subscriptions/tests/stream.rs:1082:5:
    R must show no EOSE: its EOSE was for the request the results no longer reflect

FAIL [   2.031s] (2/2) fava-subscriptions::stream a_reader_started_after_eose_yields_it
  stderr:
    thread 'a_reader_started_after_eose_yields_it' panicked at crates/fava-subscriptions/tests/stream.rs:65:10:
    the subscription yielded nothing: Elapsed(())

Summary [2.031s] 2 tests run: 0 passed, 2 failed, 27 skipped
```

The failures remain at the specified semantic steps: the immediate post-change
snapshot still shows the prior request's EOSE, and the late reader receives no
EOSE after its current event and seeded relay-status item.


## Group 1 adaptations and focused verification

### Adaptations

- The carry tree's memory-store assembly was replaced by
  `Events<SqliteEventStore>`, created at a unique temporary path. SQLite is
  the only store in the landed tree. No benchmark needs a manual clock because
  timed inputs exclude expiration.
- The removed source-bearing facade acceptance path became one direct
  `Events::accept(events, source)` call. The accept baseline uses that owner.
- Timed corpus inputs exclude replaceable, addressable, deletion, and expiring
  Events so the accepted-ingest baseline measures delivery rather than the
  combined-level reduction now owned by `one-event-level`.
- Subscription tests retain their event/EOSE assertions and additionally assert
  the landed `RelayAdded` status item. Both still avoid `next()` until the
  task-prescribed read step.
- The benchmark observer reads current `Item::Event(EventRecord)` values by
  Event id; frame timing is recorded per id so copies use the first relay frame.
- The carry artifacts called the workload design decision 11; references were
  corrected to the current decision 9 numbering.
- Task 1.4 remains owned by relay-subscription-sharing. Neither its old
  `a_second_search_gets_what_the_first_received` test nor the deleted
  `seen_on` cache is present in current `crates/fava-relay/src`, so nothing
  was carried.

### Focused results

- Task 1.1:
  `tools/cargow nextest run -p fava-events --locked --offline` — pass,
  27 passed, 0 skipped.
- Task 1.2:
  release measures — pass, 3 passed, 0 failed in 291.98 s; Bazel
  `//crates/fava:multiplexing` and `//crates/fava-events:workload` — build
  pass.
- Task 1.3: expected red baseline — 0 passed, 2 failed at the specified semantic
  assertions; full output is recorded above.
- Task 1.4 handoff check:
  `rg -n "a_second_search_gets_what_the_first_received|seen_on" crates/fava-relay/src`
  — exit 1, no matches.
- Task 1.5 accept baseline — pass; `a50=155.542 us`,
  `s99=77,955.833 us`, derived `MAX_BATCH=30`. The p99 regression is noted
  in `benchmarks.md`.


## Group 1 gates

- `tools/cargow nextest run -p fava-events -p fava -p
  fava-subscriptions --locked --offline` — expected nonzero: 78 passed, the
  two task 1.3 baseline tests failed, 4 ignored. No other failure or leak
  remained.
- The same focused run excluding exactly those two named red baselines — pass:
  78 passed.
- Full workspace/all-targets run with the three fixture paths prepared per
  `docs/testing.md`, excluding exactly the two task 1.3 red baselines — pass:
  **345 passed**, 8 skipped. This is 336+ with no failure outside the specified
  red baseline; an unexcluded workspace run necessarily cannot be green while
  task 1.3 remains intentionally red for task 4.1.
- `tools/cargow fmt --all -- --check` — pass.
- `tools/cargow clippy -p fava-events -p fava -p fava-subscriptions
  --all-targets --locked --offline -- -D warnings` — pass.
- `tools/bazelw build //crates/fava:multiplexing
  //crates/fava-events:workload --repository_disable_download` — pass.
- Fixture preparation initially exposed a generated Bazel external-tree issue:
  `cc 1.2.55` lacked its four locked `src/target/*.rs` modules, and macOS
  `xcrun` could not write the inherited temp directory. Regenerating the
  output, restoring those generated-cache files from the exact locked Cargo
  source, and using workspace-local `TMPDIR` made all three fixture targets
  build. No repository source was changed for this workaround.
- `openspec validate event-ingest-matching --strict` — pass.
- OpenSpec apply status — 4/21 tasks complete: 1.1, 1.2, 1.3, and 1.5.

## Group 5 — facade, routers, callers, and end-to-end multiplexing

### Current-tree adaptations

- `Fava::events()` and the two-argument `Events::accept(event, source)` had
  already been removed by the landed dependency changes. Group 5 adds the four
  facade methods and verifies that no old facade/caller shape remains.
- Publications' one-item `Source::Local` batch, its batch test acceptors, and
  the assembly's `Arc<dyn EventAcceptor>` coercion were already present and
  were verified rather than rewritten.
- `Relay::req` is already replies-only after `relay-subscription-sharing`, so
  Outbox's indexer lookups need no different constructor. Outbox now obtains
  its cache watch through `fava.watch(..)`.
- The deleted `examples/e2e/events-lifecycle` example and its Bazel target are
  intentionally not recreated. Its stale row was removed from the e2e README,
  and the task's multiplexing proof is covered by
  `crates/fava/tests/multiplexing.rs` instead.
- No remaining `Results::events` caller required conversion to `BTreeMap`.

### Grep interpretations

- `git grep -n "pub fn events(" -- crates/fava/src` — empty.
- `git grep -n -E "\.events\(\)" -- crates examples` — empty.
- `git grep -n -E "(fava|events)\.accept\(.*,[[:space:]]*(None|Some\()" -- crates examples`
  — empty; this is the old optional-source facade form.
- The contradictory broad `pub fn accept(` check is interpreted as the old
  source-bearing public signature. Searching for an `accept` signature with a
  `source` or `Option<RelayUrl>` parameter is empty; the required new
  `Fava::accept(&self, event: Event)` remains.
- `git grep -n "fn wait_for_ids" -- examples` — empty.
- `git grep -n "Item::" -- examples/e2e/relay-query-routing-explorer/QUERY-MILESTONE.md`
  — empty.
- `git grep -n "source occurrence" -- examples/e2e/README.md` — empty.
- Router sources, tests, and READMEs contain neither `.events()` nor direct
  `fava_events::{Events, Watch, Change}` paths. Router tests use an aliased
  `fava_events` owner only at the assembly seam; all router behavior calls the
  `Fava` facade or the held `Watch` obtained from it.

### Per-task verification

- Task 5.1:
  `tools/cargow nextest run -p fava --lib -p fava-publications -p fava-publications-redb --locked --offline`
  — pass, **58 passed**, 0 skipped.
- Task 5.2:
  `tools/cargow nextest run -p fava-router-outbox -p fava-router-hints --locked --offline`
  — pass, **11 passed**, 0 skipped.
- Task 5.3, after preparing fixture executables exactly as documented in
  `docs/testing.md`:
  `tools/cargow nextest run --workspace --all-targets --locked --offline`
  — pass, **403 passed**, 8 intentionally skipped, zero failures.
- Task 5.3 Bazel adaptation:
  `tools/bazelw test //examples/e2e/relay-query-routing-explorer:test //examples/e2e/relay-query-routing-explorer:e2e --nocache_test_results --runs_per_test=5 --repository_disable_download`
  — pass, both targets passed all five runs. The deleted events-lifecycle
  target was omitted.
- Task 5.4:
  `tools/cargow nextest run -p fava --test multiplexing --locked --offline --retries 0`
  — **20/20 independent runs passed**; every run reported 6 passed and 4
  intentionally ignored. No leak-detection flake or retry occurred.

### Group 5 gates

- `tools/cargow fmt --all -- --check` — pass.
- `tools/cargow clippy -p fava -p fava-router-outbox -p fava-router-hints -p fava2-relay-query-routing-explorer --all-targets --locked --offline -- -D warnings`
  — pass.
- `tools/check-build-parity.sh` — pass: 23 production crates, 9 e2e apps, and
  fixture inputs.
- `tools/bazelw test //crates/fava:tests //crates/fava:multiplexing //crates/fava-router-outbox:outbox //crates/fava-router-hints:routed_reads //examples/e2e/relay-query-routing-explorer:test //examples/e2e/relay-query-routing-explorer:e2e --nocache_test_results --repository_disable_download`
  — pass, **6/6 targets**.
- OpenSpec apply status — 16/21 tasks complete; tasks 5.1–5.4 complete.

## Group 6 — final performance measures

### Shared fan-out diagnosis and repair

- `Fava::accept` was not the bottleneck. The failing run's accept p50/p99 was
  0.121/0.934 ms; almost all latency followed acceptance.
- Every awakened reader re-entered `Core::sync`, contending on the same lock.
  Empty queues also discarded their reusable slab, reader pops updated an
  `OrdMap` under the Core lock, and per-reader channels were woken while that
  lock remained held.
- The repair gives each reader an O(1) reusable slab slot, shares the final
  `OrdMap` once per sync by pointer identity, performs one batched push pass
  under the Core lock, and wakes blocked readers after unlocking. `run_watch`
  also retains its cursor so an event cannot land between drain and cursor
  reattachment. Sync does not rebuild reader slabs.
- The benchmark's direct-accept readers no longer perform a nonexistent relay
  frame lookup, which had added 10,000 contended fixture-map locks. Known-frame
  workloads use an immutable per-run frame registry.

The exact final combined command reached the originally failing shared
k=10,000 cell at **2.394 ms p50 / 3.928 ms p99** and completed all fan-out
assertions. The relay-frame k=10,000 row was 2.693/4.044 ms. The k=1 shared
p99 fell from the suspicious 9.802 ms floor to **1.423 ms**. Unshared
k=10,000 passed at 27.155/38.041 ms; both shared and unshared slope guards
passed.

### Timeboxed observer isolation and status

The final standalone 100-trial observer run passed batch head at
1.595/8.757/9.162 ms p50/p99/max. In the exact combined command after fan-out,
the same row failed:

```text
observer_latency batch head D=1000: p50=1.912ms p99=16.575ms max=16.867ms (n=100)
observer_latency batch head p99 16.575 ms exceeds 10.000 ms
```

Per the user-directed timebox, one fresh-process isolation experiment increased
the row to 500 samples:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  FAVA_BENCH_BATCH_HEAD_TRIALS=500 \
  tools/cargow test -p fava --release --test multiplexing --locked --offline -- \
  --ignored --nocapture observer_latency
```

It also failed, verbatim:

```text
observer_latency batch head D=1000: p50=1.881ms p99=12.302ms max=20.809ms (n=500)
observer_latency batch head p99 12.302 ms exceeds 10.000 ms
```

The same isolation run passed its single-event and D=500/D=5,000 formula
bounds. This proves post-fan-out process state worsens the tail but is not its
only cause. No second isolation experiment, threshold edit, formula edit, or
assertion weakening was made. **Task 6.1 remains incomplete.**

### Remaining recorded measures

- `fan_in`: R=50 without copies passed 4,815.4 events/s against its 3,866.4
  floor; R=10 with copies passed 10,208.0 frames/s against its 5,983.9 floor.
- `slow_observer`: both slow-reader variants passed their paired-baseline
  spread/10% margins.
- `memory`: 234.5 B per queued item (limit 382 B), 0 B retained after catch-up
  (limit 670,000 B), longest measured Core lock hold 69.696 ms.
- Matcher: linear 30.815 ms, indexed 3.108 ms, 156,256 equal pairs.
- SQLite ingest: D=500 total 169.987 ms and D=5,000 total 2.637 s, recorded as
  required with `MAX_BATCH=30`.
- Subscription sync: one-event update p99 10.209 us (limit 50 us), cached read
  p99 375 ns (limit 1 us).
- The real corpus contained only 1,076 rows, so threshold-scale real-corpus
  cells were not run or presented as comparable values.
- The exact commands and complete tables are in `benchmarks.md`; the three
  secondary release commands passed. The multiplexing combined command did
  not pass because of the isolated batch-head threshold above.

## Group 7 — documentation

- Updated `events.md` for batch acceptance, the matcher, watch current/net
  state, refiltering, and facade calls.
- Updated `subscriptions.md` for `OrdMap` identity, one-lock sync, reader
  seeding/slabs, and shared Cores; updated `relays.md`, `routing.md`, `API.md`,
  and the performance section of `docs/testing.md` as specified.
- `grep -n "fava\.events()" docs/architecture/*.md` — empty.
- `tools/cargow test --workspace --doc --locked --offline` — pass: 4 doctests,
  zero failures.
- **Task 7.1 complete.**

## Group 8 — final fingerprinted gates

Implementation/docs fingerprint (SHA-256 over the Git-visible binary diff and
every untracked file, excluding only this result ledger and `tasks.md`, which
necessarily change when results are recorded):

`59a9d6a8f5be54705ea544a3d945a550827cb765482842b0933ede6ff18784c5`

On that unchanged implementation tree:

- `tools/cargow nextest run --workspace --all-targets --locked --offline` —
  pass, **407/407**, 12 intentionally ignored benchmarks.
- `tools/cargow test --workspace --doc --locked --offline` — pass, 4 doctests.
- `tools/cargow fmt --all -- --check` — pass.
- `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings`
  — pass.
- `tools/check-build-parity.sh` — pass: 23 production crates, 9 e2e apps, and
  fixture inputs.
- `openspec validate event-ingest-matching --strict` — pass.
- `tools/bazelw test //:all --nocache_test_results --repository_disable_download`
  had already passed **46/46** before the final ignored-benchmark sample-count
  knob and ledger edit. On the final fingerprint, its first run passed 45/46;
  `relay-query-routing-explorer:e2e` exceeded its ten-second application
  deadline, then its exact target passed immediately alone in 0.9 s. A final
  root rerun under heavier host load reported 42 passes, three Bazel timeout
  classifications, and the relay batch-head timing test failed. The timed-out
  test logs themselves completed successfully in 165.93–177.43 s, while the
  Bazel summary classified their processes as timeouts after about 1,180 s.
  This is not a green final-fingerprint root gate.

The implementation fingerprint remained
`59a9d6a8f5be54705ea544a3d945a550827cb765482842b0933ede6ff18784c5`
after the gates. Because the exact Bazel root gate did not pass on this final
fingerprint, **task 8.1 remains incomplete**. No gate retry, timeout, or
assertion was weakened.

OpenSpec apply status — **17/21 tasks complete**. Tasks 6.1 and 8.1 remain open
for the recorded threshold/gate failures; task 7.1 is complete.
