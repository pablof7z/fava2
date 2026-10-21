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

## performance

Performance runs are release-only diagnostics, not part of the gates above.
Generate or refresh the corpora with network access (`event-samples` is currently usable):

```sh
mkdir -p tmp/bench
tools/cargow run -p event-samples --release --bin fetch-events -- \
  --out tmp/bench/real.jsonl --limit 200000
tools/cargow run -p event-samples --release --bin sign-events -- \
  --count 1000000 --out tmp/bench/signed-1m.jsonl \
  --from tmp/bench/real.jsonl
```

As of this check, none of the consumer commands below have a target to run: `crates/fava/tests/
multiplexing.rs`, `fava-events`'s `matcher` module, `crates/fava-events/tests/ingest_bench.rs` and
`crates/fava-subscriptions/tests/sync_bench.rs` are not present in the tree. Restoring them is
separate, unrelated work; the commands are kept here as the last-documented intent. Run
multiplexing first, then its secondary measures, from an otherwise idle
checkout. `FAVA_BENCH_EVENTS` may point at either corpus; threshold-scale runs
need at least the requested number of removal-safe distinct events.

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava --release --test multiplexing --locked --offline -- \
  --ignored --nocapture

FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava-events --release --lib matcher::tests::bench \
  --locked --offline -- --ignored --nocapture
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava-events --release --test ingest_bench \
  --locked --offline -- --ignored --nocapture
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava-subscriptions --release --test sync_bench \
  --locked --offline -- --ignored --nocapture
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
