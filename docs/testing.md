# testing

run these commands from the repository root. use repository tooling directly;
no agent-owned files or launchers are required.

Bazel is the only test runner. `tools/bazelw` runs Bazel with a per-checkout
output root and the shared disk cache from `.bazelrc`, so worktrees share build
results and keep their own outputs. Cargo builds and runs the apps and the
release benchmarks by hand; it runs no gate.

On macOS, `tools/bazelw` resolves the native compiler and SDK together. It prefers
Command Line Tools when installed, otherwise the active developer tools. Explicit
`DEVELOPER_DIR`, `CC` and `SDKROOT` selections take precedence; existing compile/link
options follow the default SDK flags. Bazel tracks the resolved inputs for native
compilation and Rust linking, including host proc macros.

## preparation

Bazel builds the fixture executables its tests need. To run an app or a
launcher by hand with Cargo, build the declared fixtures and export their
paths. the ordinary relay lives in its own Cargo workspace and Bazel dependency
graph so its SQLite dependency does not enter the root Cargo lockfile.

```sh
tools/bazelw build //:nostr-rs-relay //:verse-groups-relay \
  //examples/crates/e2e-support:nip01-wire

repo_root="$(git rev-parse --show-toplevel)"
export FAVA_E2E_ORDINARY_RELAY_BIN="$repo_root/$(tools/bazelw cquery --repository_disable_download --output=files //:nostr-rs-relay)"
export FAVA_E2E_GROUP_RELAY_BIN="$repo_root/$(tools/bazelw cquery --repository_disable_download --output=files //:verse-groups-relay)"
export FAVA_E2E_NIP01_WIRE_BIN="$repo_root/$(tools/bazelw cquery --repository_disable_download --output=files //examples/crates/e2e-support:nip01-wire)"
```

absolute paths matter: a Cargo-run app can start from its package directory,
not the repository root.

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

Bazel gives each test target its own timeout. The batch-head latency test in
`fava-relay` shares the `//crates/fava-relay:tests` target, which is tagged
`exclusive` so nothing else runs beside its 10 ms bound.

## bdd

Executable Gherkin scenarios run with `cucumber` (cucumber-rs). Layout, per crate that has scenarios:

- `crates/<crate>/tests/features/*.feature`: the scenarios.
- `crates/<crate>/tests/bdd.rs`: world and step definitions; `main` runs
  `W::cucumber().fail_on_skipped().run_and_exit(<CARGO_MANIFEST_DIR>/tests/features)`. It reads
  `CARGO_MANIFEST_DIR` at runtime, which resolves under Cargo and in the Bazel runfiles tree.
- a `bdd` test target in the crate's `BUILD.bazel`, and a `[[test]] name = "bdd"` with
  `harness = false` in its `Cargo.toml`.
- `crates/fava-test-support`: deterministic accounts and signed events (`TestAccount`) shared by
  scenarios and tests. It signs through `fava-accounts` with `fava-signer-local`, so a crate under
  test other than those and `fava-primitives` may use it.

Run the selected deletion-authorship scenarios with
`tools/bazelw test //crates/fava-events:bdd` or `cargo test -p fava-events --test bdd`.
`//crates/...` picks up each crate's `bdd` target. Adding a crate:

1. `Cargo.toml` dev-dependencies: `cucumber.workspace = true`, `tokio.workspace = true`,
   `fava-test-support.workspace = true` (if used); add the `[[test]]` entry above and set
   `autotests = false` if the crate does not already.
2. `BUILD.bazel`: copy the `bdd` `rust_test` from `crates/fava-event-store/BUILD.bazel`
   (`use_libtest_harness = False`, `data = glob(["tests/features/**/*.feature"])`, `:lib` and the
   support crate in `deps`).
3. Add `tests/bdd.rs` and `tests/features/`. Select product scenarios case by case from the user's
   expectations; ask the user when inclusion is unclear ([verification](specs/verification.md)).

The accepted-event visibility scenario in `fava-event-store` runs with
`tools/bazelw test //crates/fava-event-store:bdd` or `cargo test -p fava-event-store --test bdd`.
Its controlled backend keeps the physical writer blocked while the real cache is queried.

## performance

Performance runs are release-only diagnostics, not part of the gates above.
Run the self-contained `fava-observations` burst diagnostic in an otherwise idle
checkout:

```sh
tools/cargow test -p fava-observations --release observation_burst -- \
  --ignored --nocapture --test-threads=1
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
tools/cargow test -p fava-observations --release sqlite_ingestion -- \
  --ignored --nocapture --test-threads=1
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
tools/cargow run -p event-samples --release --bin fetch-events -- \
  --out tmp/bench/real.jsonl --limit 200000
tools/cargow run -p event-samples --release --bin sign-events -- \
  --count 1000000 --out tmp/bench/signed-1m.jsonl \
  --from tmp/bench/real.jsonl
```

Record commands, corpus size, machine core count, every threshold result, and
any structurally unavailable cell in `docs/specs/verification.md`.

## relay process cleanup

the shared `examples/crates/e2e-support/live/run-supervised.py` launcher owns
real relay process groups, post-bind readiness, a 300-second fixture/app
deadline, and fixture cleanup. Bazel's test timeout bounds the whole run.

the supervisor-lifetime, fixture-lifetime and ordinary AUTH-decline checks
(including deliberate AUTH rejection) run in Bazel. their focused command is:

```sh
tools/bazelw test //examples/crates/e2e-support:ordinary-checks --nocache_test_results --repository_disable_download
```
