# Verification

## Final gates

- `tools/cargow nextest run --workspace --all-targets --locked --offline` with the three declared fixture executables: 429 passed, 12 ignored benchmarks.
- `tools/cargow test --workspace --doc --locked --offline`: passed, including both negative facade API examples.
- `tools/cargow fmt --all -- --check`: passed.
- `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings`: passed.
- `tools/check-build-parity.sh`: passed for 23 production crates, 9 E2E apps, and fixture inputs.
- `tools/bazelw test //:all --nocache_test_results --repository_disable_download`: 46 of 46 targets passed.
- `tools/cargow tree -p fava-scope --locked --offline`: `fava-scope` remains a leaf over `nostr`.
- `openspec validate scoped-fava-defaults --strict`: passed.

## Baseline and environment failures encountered

The first full Cargo run had 418 passing tests and 10 fixture-backed tests that stopped before execution because the required fixture executable environment variables were absent. The first Bazel runs stopped before tests because generated external repositories for `cc` 1.4.5 and 1.2.55 were missing their `src/target` modules. Restoring those generated cache files from the identical Cargo registry packages allowed Bazel to build the declared fixtures. The two then-executed E2E failures exposed and led to fixes for live group relay demand and scoped group publication destinations. Final Cargo and Bazel runs are fully green above.
