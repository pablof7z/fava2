# testing

run these commands from the repository root. use repository tooling directly;
no agent-owned files or launchers are required.

## preparation

fetch locked Cargo dependencies explicitly before an offline run:

```sh
tools/cargow fetch --locked
```

for the full workspace or relay-backed E2E packages, also prepare the declared
fixture executables. the ordinary relay lives in its own Cargo workspace and
Bazel dependency graph so its SQLite dependency does not enter the root Cargo
lockfile. library-only tests do not need these fixtures.

```sh
tools/bazelw build //:nostr-rs-relay //:verse-groups-relay \
  //examples/crates/e2e-support:nip01-wire

repo_root="$(git rev-parse --show-toplevel)"
export FAVA_E2E_ORDINARY_RELAY_BIN="$repo_root/$(tools/bazelw cquery --repository_disable_download --output=files //:nostr-rs-relay)"
export FAVA_E2E_GROUP_RELAY_BIN="$repo_root/$(tools/bazelw cquery --repository_disable_download --output=files //:verse-groups-relay)"
export FAVA_E2E_NIP01_WIRE_BIN="$repo_root/$(tools/bazelw cquery --repository_disable_download --output=files //examples/crates/e2e-support:nip01-wire)"

unset FAVA_TEST_RELAY_URL FAVA_READ_RELAY
```

absolute paths matter: Cargo tests can run from their package directories, not
the repository root. the optional external SDK endpoints are unset so this run
uses only owned local fixtures.

## checks

```sh
tools/cargow nextest run --workspace --all-targets --locked --offline
tools/cargow test --workspace --doc --locked --offline
tools/cargow fmt --all -- --check
tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings
tools/check-build-parity.sh
tools/bazelw test //:all --nocache_test_results --repository_disable_download
```

`cargo-nextest` must satisfy the minimum version in `.config/nextest.toml`.
its ordinary default profile applies to every unit and integration test, not
just the owner regressions. each test has a 360-second deadline, followed by a
10-second termination grace period. on Unix, nextest terminates the test's
process group. the 20-minute global deadline bounds test execution, with
termination cleanup afterward; it is not a deadline for Cargo compilation.

retries are disabled. captured failure output is printed immediately and again
in the final summary. tests also fail when inherited stdout/stderr handles
remain open beyond the configured leak timeout. these are native runner
settings, not timeouts added to the SDK.

nextest does not run doctests, so keep the separate Cargo doctest command.
Bazel uses its own native test timeouts; nextest settings do not govern Bazel.

## performance

Performance runs are release-only diagnostics, not part of the gates above.
Generate or refresh the corpora with network access:

```sh
mkdir -p tmp/bench
tools/cargow run -p event-samples --release --bin fetch-events -- \
  --out tmp/bench/real.jsonl --limit 200000
tools/cargow run -p event-samples --release --bin sign-events -- \
  --count 1000000 --out tmp/bench/signed-1m.jsonl \
  --from tmp/bench/real.jsonl
```

Run multiplexing first, then its secondary measures, from an otherwise idle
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
any structurally unavailable cell in the owning change's `benchmarks.md`.

## relay process cleanup

the shared `examples/crates/e2e-support/live/run-supervised.py` launcher owns
real relay process groups, post-bind readiness, a 300-second fixture/app
deadline, and fixture cleanup. nextest's process-group timeout complements
that supervision; its leak check detects inherited stdout/stderr handles,
not arbitrary detached children.

the supervisor-lifetime, fixture-lifetime and ordinary AUTH-decline checks
(including deliberate AUTH rejection) also run in the ordinary workspace and
root Bazel suites. after fixture preparation, their focused commands are:

```sh
tools/cargow nextest run -p e2e-support --test ordinary_checks --locked --offline
tools/bazelw test //examples/crates/e2e-support:ordinary-checks --nocache_test_results --repository_disable_download
```
