# testing

run these commands from the repository root. use repository tooling directly;
no agent-owned files or launchers are required.

Bazel builds, runs and checks repository code. `tools/bazelw` runs Bazel with a per-checkout
output root and the shared disk cache from `.bazelrc`, so worktrees share build
results and keep their own outputs. Cargo manifests and lockfiles describe packages and
dependencies for Crate Universe and for library consumers. Crate Universe uses Cargo internally
to resolve dependencies.

On macOS, `tools/bazelw` resolves the native compiler and SDK together. It prefers
Command Line Tools when installed, otherwise the active developer tools. Explicit
`DEVELOPER_DIR`, `CC` and `SDKROOT` selections take precedence; existing compile/link
options follow the default SDK flags. Bazel tracks the resolved inputs for native
compilation and Rust linking, including host proc macros.

## preparation

Bazel builds the fixture executables its tests need and passes them through declared runfiles.
The ordinary relay lives in its own Cargo workspace and Bazel dependency graph so its SQLite
dependency does not enter the root Cargo lockfile.

For a manual fixture run, use the REPL's `with-relay` target. Its first argument is the existing
fixture profile; the remaining arguments go to the REPL:

```sh
tools/bazelw run //examples/fava-repl:with-relay -- ordinary --var 'relay={relay}'
```

The target supplies the built REPL and relay to the existing supervisor as declared runfiles.
The supervisor starts no build. Its other profiles are documented in
[`live/README.md`](../examples/crates/e2e-support/live/README.md).

For a standalone program, use `tools/fava-repl`. Bundled `run!("relays/ordinary")` starts a
disposable relay when the program needs one and registers its owner's session-exit cleanup;
the owner's absolute TTL defaults to 180 seconds. The close-on-EOSE showcase uses this path.
`tools/fava-repl` runs in the directory you call it from, so file arguments
are relative to it (`tools/fava-repl examples/fava-repl/showcase/<slug>/<slug>.fava`).

## checks

```sh
tools/bazelw test //crates/... //examples/... --nocache_test_results --repository_disable_download
tools/bazelw build --config=fmt-check //crates/... //examples/...
tools/bazelw build --config=clippy //crates/... //examples/...
```

The first command runs every test target under `//crates` and `//examples`,
unit, integration, end-to-end and doctests. A new test target is picked up
without listing it anywhere. Each crate's `doc` target compiles and runs the
Rust samples in its `README.md`, which the crate root includes as its
documentation; a sample that needs a relay or an endless loop is `no_run`, so
it still compiles. `--keep_going` shows every failure in one run;
`--test_output=errors` prints a failing test's output at once, and each target
keeps its own `test.log` under `bazel-testlogs`.

Bazel gives each test target its own timeout.

## bdd

Executable Gherkin scenarios run with `cucumber` (cucumber-rs). Layout, per crate that has scenarios:

- `crates/<crate>/tests/features/*.feature`: the scenarios.
- `crates/<crate>/tests/bdd.rs`: world and step definitions; `main` runs
  `W::cucumber().fail_on_skipped().run_and_exit(<CARGO_MANIFEST_DIR>/tests/features)`. It reads
  `CARGO_MANIFEST_DIR` at runtime, which Bazel supplies in its runfiles tree.
- a `bdd` test target in the crate's `BUILD.bazel`, and a `[[test]] name = "bdd"` with
  `harness = false` in its `Cargo.toml`.
- `crates/fava-test-support`: deterministic accounts and signed events (`TestAccount`) shared by
  scenarios and tests. It signs with `fava-signer-local`, so a crate under
  test other than those and `fava-primitives` may use it.
- `crates/fava-transport-mock`: an in-memory `fava_relay::Transport` the test controls: what each
  relay holds and sends and when, how it answers an EVENT, and every REQ, CLOSE and EVENT written
  ([verification](specs/verification.md) A30). Any crate above `fava-relay` may use it, and
  `fava-relay`'s integration tests.

Run the selected deletion-authorship scenarios with
`tools/bazelw test //crates/fava-events:bdd`.
`//crates/...` picks up each crate's `bdd` target. Adding a crate:

1. `Cargo.toml` dev-dependencies: `cucumber.workspace = true`, `tokio.workspace = true`,
   `fava-test-support.workspace = true` (if used); add the `[[test]]` entry above. Preserve
   discovery or explicit registration of the crate's other integration tests.
2. `BUILD.bazel`: copy the `bdd` `rust_test` from `crates/fava-event-store/BUILD.bazel`
   (`use_libtest_harness = False`, `data = glob(["tests/features/**/*.feature"])`, `:lib` and the
   support crate in `deps`).
3. Add `tests/bdd.rs` and `tests/features/`. Select product scenarios case by case from the user's
   expectations; ask the user when inclusion is unclear ([verification](specs/verification.md)).

The accepted-event visibility scenario in `fava-event-store` runs with
`tools/bazelw test //crates/fava-event-store:bdd`.
Its controlled backend keeps the physical writer blocked while the real cache is queried.

The three request-sharing scenarios in `fava-relay` run with
`tools/bazelw test //crates/fava-relay:bdd`. They check pending author aggregation, shared wire
subscription lifetime, and separation of distinct-author limited filters through the public
`fava-relay` API and recorded `fava-transport-mock` messages.

## performance

Performance runs are release-only diagnostics, not part of the gates above.
Run the self-contained `fava-observations` burst diagnostic in an otherwise idle
checkout:

```sh
tools/bazelw test -c opt //crates/fava-observations:tests --nocache_test_results --test_output=streamed \
  --test_arg=observation_burst --test_arg=--ignored --test_arg=--nocapture --test_arg=--test-threads=1
```

It generates 640 stored backfill events and 1,024 distinct live events, delivering each live
event from two relays followed by an unchanged duplicate, to 128, 1,024 and 4,096 observers.
It measures incremental output with backfill-only limits and verifies growing membership against
a plain selection oracle. The report compares the snapshot-producing indexed baseline at its
recorded revision with the same workload. Separate signed-resubmission and removal phases exercise
held events. Partitioned and overlapping filters exercise routing and output fanout. The output records
candidate/predicate work, held-event checks, arrival latency, steady phase latency, output changes,
retained/peak requested live bytes, and cumulative allocation requests. Conditions, before/after results and
metric definitions are in [the measurement report](measurements/observation-burst.md).

For the full ingestion pipeline with a fresh file-backed SQLite database:

```sh
tools/bazelw test -c opt //crates/fava-observations:tests --nocache_test_results --test_output=streamed \
  --test_arg=sqlite_ingestion --test_arg=--ignored --test_arg=--nocapture --test_arg=--test-threads=1
```

This diagnostic feeds preconstructed events through `FavaEvents::accept`, its real worker,
the read-visible cache, physical SQLite transactions and incremental observation callbacks.
It records producer handoff, app-visible delivery and physical completion separately, then
checks held membership and reopened storage against a plain event-rule oracle. It also measures
backfill, filtered queries, Rust allocation requests, process RSS and database layout. Run it alone;
`ps` must be available for the untimed RSS samples. The workload and captured baseline are in
[the SQLite ingestion report](measurements/sqlite-ingestion.md).

For separate corpus-driven experiments, generate or refresh the corpora with network access:

```sh
mkdir -p tmp/bench
tools/bazelw run -c opt //examples/crates/event-samples:fetch-events -- \
  --out "$PWD/tmp/bench/real.jsonl" --limit 200000
tools/bazelw run -c opt //examples/crates/event-samples:sign-events -- \
  --count 1000000 --out "$PWD/tmp/bench/signed-1m.jsonl" \
  --from "$PWD/tmp/bench/real.jsonl"
```

Record commands, corpus size, machine core count, every threshold result, and
any structurally unavailable cell in `docs/specs/verification.md`.

## relay process cleanup

the shared `examples/crates/e2e-support/live/run-supervised.py` launcher owns
real relay process groups, post-bind readiness, a 300-second fixture/app
deadline, and fixture cleanup. Bazel's test timeout bounds the whole run.

the supervisor-lifetime and fixture-lifetime checks run in Bazel. their focused command is:

```sh
tools/bazelw test //examples/crates/e2e-support:ordinary-checks --nocache_test_results --repository_disable_download
```
