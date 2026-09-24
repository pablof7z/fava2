# Verification

## Deviations from the plan

1. **`reedline` is pinned to `=0.49.0`, not `=0.51.0`.**
   - Evidence: `tools/cargow build -p e2e-repl` with `reedline = "=0.51.0"` fails with `reedline@0.51.0 requires rustc 1.95.0`. The workspace pins `rust-version = "1.90"` (`Cargo.toml`) and Bazel's `fava_rust_toolchain` is 1.90 (`BUILD.bazel:12`). `~/.cargo/registry/src/*/reedline-0.49.0/Cargo.toml` has `rust-version = "1.63.0"`.
   - design.md decision 2 named 0.51.0 without checking its `rust-version`. 0.49.0 offers what the REPL uses (`Reedline::create`, `read_line`, `DefaultPrompt`, `Signal`).
2. **An `input` module exists beside `line`, `output`, `run`, `account`.** It holds the `Input` trait, `Terminal` (reedline, crossterm), `Script` and the `Reader` thread. design.md decision 1 listed the reading code under `run`; it is its own file to keep `run.rs` to the engine. No public surface changes.
3. **A rejected secret is passed by `$env.NAME` in the test, not typed.** The `e2e-repl` spec says scripted mode echoes each line as written and that neither stream shows a rejected secret. A literal `/account add-signer not-a-real-key` is echoed by design, so the test supplies the bad key through `$env.BAD_KEY` (`examples/e2e/account/tests/scenarios.rs`, `rejected_input_is_not_printed`). The error message (`invalid secret key`) carries no input.
4. **`Secret` parses any text; `/account add-signer` rejects an invalid key.** design.md decision 4 has the `Secret` value parser fail. `Secret` is generic (also an argument for later verticals), so validity is the command's; the error carries no text (`examples/crates/e2e-repl/src/account.rs`, `AddSigner`). clap-level `ValueValidation` errors are rendered without the rejected text (`clap_error` in `run.rs`, tested by `a_rejected_argument_is_reported_without_its_text`).

## Part 1

Tree: `git rev-parse HEAD` = `686d3198e5d04105666743e512993344db81f515`, `git status --porcelain` empty at start and end of every command below. Fixtures prepared as in `docs/testing.md` (`tools/bazelw fetch //:all` with network first; the three fixture executables built and exported by absolute path; `FAVA_TEST_RELAY_URL` and `FAVA_READ_RELAY` unset).

| Command | Exit | Result |
| --- | --- | --- |
| `tools/cargow fetch --locked` | 0 | |
| `tools/cargow nextest run --workspace --all-targets --locked --offline --no-fail-fast` | 0 | 598 run, 598 passed, 12 skipped (ignored benchmarks) |
| `tools/cargow test --workspace --doc --locked --offline` | 0 | 7 passed, 0 failed |
| `tools/cargow fmt --all -- --check` | 0 | |
| `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | 0 | |
| `tools/check-build-parity.sh` | 0 | `23 production crates + 10 e2e apps + fixture inputs` |
| `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | 0 | 48 of 48 tests pass, including `//examples/crates/e2e-repl:tests` and `//examples/e2e/account:accounts` |

- The first nextest run of this tree exited 100: `e2e-support::ordinary_checks supervised_ordinary_fixture_lifetime_checks_pass` failed with `owned resistant process survived` (`check-supervisor-lifetime.py:60`), a process-group cleanup check under the load of 598 tests. The same test passed twice alone (`tools/cargow nextest run -p e2e-support --test ordinary_checks`, 2 of 2), and a second full run of the unchanged tree passed 598 of 598, which is the row above. Nothing in this change touches `e2e-support`.
- Task-level verifies: `tools/cargow build -p e2e-repl --locked --offline`, `tools/bazelw build //examples/crates/e2e-repl:lib --repository_disable_download`, `tools/cargow nextest run -p e2e-repl --locked --offline` (33 passed), `tools/cargow clippy -p e2e-repl --all-targets --locked --offline -- -D warnings`, `tools/cargow nextest run -p fava2-account --test accounts --locked --offline` (5 passed) and `tools/bazelw test //examples/e2e/account:accounts --nocache_test_results --repository_disable_download` (passed) all exited 0.
- Task 1.6 greps, on the tree: the call search finds `accounts.add_signer`, `accounts.add_account` and `accounts.select_account` in `examples/crates/e2e-repl/src/account.rs`; the passthrough search prints nothing (exit 1); the `grep -v -E "accounts(\(\))?\."` filter prints nothing.

## Part 2: deviations and findings

5. **The `Session` is built inside the Tokio runtime.** `Publications::new`, called from `Fava::new`, does not panic outside a runtime but its publications never progress: with the session built before `runtime.block_on`, `/profile set` stayed at its first `PublicationState` (signature zero, no answer) until the 30 s deadline (`line 25: /profile set: did not finish within the 30 s command deadline`). Built inside `block_on` (`run` in `examples/crates/e2e-repl/src/run.rs`) it answers at once. This is a fava2 finding, not a REPL change: nothing in fava2 says a `Fava` must be built on a runtime.
6. **`ReadArgs` without relays reads with `FavaHandle::query`, not `subscribe`.** design.md decision 7 says subscribe with `relays: Some(false)` and read the snapshot. `FavaHandle::query` (`crates/fava/src/lib.rs`, `pub fn query`) is the same read with results in hand (`Subscriptions::query` opens the subscription with `relay_work = false` and returns its results, `crates/fava-subscriptions/src/lib.rs`), so the REPL does not need a wait. `--no-cache` still reaches it through the scope's `cache`.
7. **`/profile show` names the missing current account with a plain `NoCurrentAccount` message.** No fava2 call fails there: the REPL reads `Accounts::snapshot().current()` (`examples/e2e/account/src/main.rs`, `subject`). The text is `SignError::NoCurrentAccount`'s name, and the spec scenario asks for that name.
8. **`accounts.txt` removes accounts between phases.** Accounts list in public-key order, so `$l.accounts.0` is a known account only when a single one exists. "Removing the current account clears it", "Reading an item of a list" and "An added account has no signer" all assert `accounts.0` of a one-account list, and "Adding two signers and selecting" needs two, so the script runs the two-signer scenario first and removes accounts before the single-account ones.

## Review fixes (after Part 2)

Applied on top of the Part 2 gate, from the independent review and Pablo's own words:

- **A. Secret machinery removed.** `Secret`, `Output::Secret`, redaction, the no-echo prompt and `crossterm` are gone (`Cargo.toml`, `Cargo.lock`, `MODULE.bazel.lock`); `/key generate` returns the `nsec` as text; the `nsec1` assertions and the rejected-secret tests are deleted, replaced by an environment-value test. The spec requirement "Secrets are usable and never shown" is deleted.
- **B. `--kind` is required** on `/account sign`. A missing kind is asked for interactively by the existing missing-argument prompt and fails in a script (`tests/scenarios.rs`, `failures_end_the_script`, `/account sign hi` names `kind`). Every sign line in the scripts carries `--kind 1`.
- **C. `/relay-list` deleted** (command, script lines, spec requirement, design and task mentions). `/profile set|show` stays. The proposal and design no longer say contacts or NIP-05 are owed to this app.
- **D. Quote corrected** in `proposal.md` and `design.md` decision 6 to the 2026-08-27 message; the invented phrase is gone from the e2e-repl README and `examples/e2e/README.md`.
- **E.** `failure()` in `args.rs` inlined. `watch.txt` now asserts two distinct accounts (`accounts.0` differs from `accounts.1`); absence checks in both scripts compare an item with itself, so they pass only when the reference itself fails.

## fava2 findings, not fixed here

- **`fava-publications` returns silently without a Tokio runtime.** `Handle::try_current() ... else { return }` at `crates/fava-publications/src/lib.rs` (search `try_current`): a `Fava` built off-runtime accepts publishes that never progress. This build hit it (deviation 5).
- **Not exercised: a query that recompiles when the account switches** (Pablo, 2026-08-30, a `$currentPubkey` reactive in the filter). It is the account app's next command.

## Review fixes gate

Tree: `git rev-parse HEAD` = `17b86485e2b87148c3cc5d09ca4bb7c47ec3c9e2`, `git status --porcelain` empty before and after. Same fixture preparation as Part 1.

| Command | Exit | Result |
| --- | --- | --- |
| `tools/cargow fetch --locked` | 0 | |
| `tools/cargow nextest run --workspace --all-targets --locked --offline --no-fail-fast` | 0 | 591 run, 591 passed, 12 skipped (ignored benchmarks) |
| `tools/cargow test --workspace --doc --locked --offline` | 0 | 7 passed, 0 failed |
| `tools/cargow fmt --all -- --check` | 0 | |
| `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | 0 | |
| `tools/check-build-parity.sh` | 0 | `23 production crates + 9 e2e apps + fixture inputs` |
| `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | 0 | 48 of 48 pass |
| `openspec validate e2e-account-repl --strict` | 0 | valid |
