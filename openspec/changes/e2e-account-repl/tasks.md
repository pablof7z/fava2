> Reconciled with master on 2026-09-24: no other change gates either part; the
> account app calls `Fava`, `FavaHandle` and `Accounts` as they are.

Commands run from the repository root.

**Two parts, in build order (design decision 13).**
- **Part 1, group 1: the engine and the account app's first cut.** Built against `Fava::new`, `Fava::accounts`, `Fava::shutdown`, `Accounts` and `Live` as they are.
- **Part 2, groups 2 and 3: the rest of the account app.** Starts after part 1's checks pass. It adds `Accounts::{remove_account, clear_current_account}`, `Account::can_sign`, `Fava::scoped` with `Scope` and `FavaHandle::{sign, publish, subscribe}`, all on master.

**Lock file.** The first command after a `Cargo.toml` change runs without `--locked`; later commands use `--locked`.

## 1. The engine and the account app's first cut

- [ ] 1.1 Confirm the surface part 1 uses still exists. Verify:
  - `grep -n -E "pub fn (new|accounts|shutdown)\(" crates/fava/src/lib.rs` finds all three;
  - `grep -n -E "pub fn (add_signer|add_account|select_account|live)\(" crates/fava-accounts/src/lib.rs` finds all four;
  - `grep -n -E "pub (async )?fn (level|changed)\(" crates/fava-live/src/lib.rs` finds both;
  - `grep -n -E "pub fn (value|revision|is_closed)\(" crates/fava-live/src/lib.rs` finds all three (`Level`'s among them).

  If a change has reshaped one of these first, part 1 uses the landed shape; it never keeps the old one.
- [ ] 1.2 Create `examples/crates/e2e-repl`:
  - **Package setup.** Package `e2e-repl` (`publish = false`), `BUILD.bazel` with `rust_library` `lib` and `rust_test` `tests`, and a README naming its modules and public surface (design decisions 1, 4, 13).
  - **Registration.** Add it as a workspace member, add its `:tests` to `//:all`, and add it to `tools/check-build-parity.sh` beside `e2e-support` (its file checks and its manifest in the list). It is neither a production crate nor an e2e app, so the script's closing count does not change.
  - **Dependencies.** Add `clap = { version = "=4.6.6", features = ["derive"] }`, `reedline = { version = "=0.51.0", default-features = false }` and `crossterm = "=0.29.0"` to the root workspace dependencies, and `fava`, `fava-accounts`, `fava-events`, `fava-event-store-sqlite`, `fava-publications`, `fava-live`, `fava-signer-local` as the assembly and commands need. Fetch once with network: `tools/cargow fetch`, then a networked `tools/bazelw build //examples/crates/e2e-repl:lib`.
  - **Verify:**
    - `tools/cargow build -p e2e-repl --locked --offline`;
    - `tools/bazelw build //examples/crates/e2e-repl:lib --repository_disable_download`;
    - `tools/check-build-parity.sh`.
- [ ] 1.3 Implement `line` (design decision 3): word splitting with quotes, `$name = ` binding, references `$name(.field|.N)*` and `$env.NAME`, and `#` and blank lines. Unit tests, one per scenario of `e2e-repl` requirements:
  - "One line grammar for people and scripts": the quoted-word and comment scenarios at word level;
  - "A command's whole result binds to a variable": reading a list item, a position past the end, a quoted reference, an unbound variable, a record as argument, a value with spaces staying one argument, a mixed-case name, and a failed command leaving the old value;
  - "Environment values are read by name": both scenarios.

  Verify: `tools/cargow nextest run -p e2e-repl --locked --offline`.
- [ ] 1.4 Implement `output`: `Output`, `Secret`, JSON rendering, and `npub` and hex forms (design decision 4). Unit tests:
  - a secret renders as `"<secret>"` inside nested records and lists;
  - a `PublicKey` given as hex and as `npub` parses to the same key.

  Verify: `tools/cargow nextest run -p e2e-repl --locked --offline`.
- [ ] 1.5 Implement `run` (design decisions 4, 5, 6, 7, 13):
  - **Modes and output.** The mode chosen by whether stdin is a terminal; scripted echo `> line`; stop at the first failure with the line number on stderr; exit 0 or 1.
  - **Input.** reedline for a terminal and plain line reading for a script, each on a dedicated thread.
  - **Missing arguments.** Computed from the subcommand's required arguments, then prompted for with `crossterm` no-echo input for `Secret` arguments, or failed in scripts.
  - **Assertions.** Scalar `/expect`, `/expect-failure`, `/help`.
  - **Deadline.** The 30 s command deadline.
  - **Session.** `Session` is public; its `watches` map, `last_watch` and `Session::{add_watch, watch, remove_watch}` are crate-private (design decisions 4, 7, 13). Commands receive `&mut Session`.

  Unit tests through a private test `Input` and a test-only `Commands` enum in the test module:
  - every scenario of requirements "A script stops at its first failure", "A missing required argument is asked for or fails, never defaulted" (both modes, for a positional and an option), "Assertions are ordinary commands" and "Every command ends within the command deadline", using a command that never finishes under a paused Tokio clock;
  - a secret prompt is read with echo off;
  - a rejected `Secret` argument's error does not contain the given text;
  - two secrets compare by value in `/expect`, and a mismatch prints neither;
  - account watches, calling `add_watch`, `watch` and `remove_watch` on a `Session` with `Accounts::new().live()`: a number given by `add_watch` reaches the same watch; a number with no watch and one already removed each fail naming the number;
  - watch numbers: the first is 1; add, remove, then add again gives a greater number, and the removed one still fails.

  Verify: `tools/cargow nextest run -p e2e-repl --locked --offline`.
- [ ] 1.6 Implement the owned `Fava` and the first shared commands (design decisions 7, 9, 13):
  - **The owned `Fava`.** Built with `Fava::new(accounts, events, publications)` over `Events::new(SqliteEventStore::create(<per-process temp file>, Default::default())?)` and `MemoryPublicationStore`, as `examples/e2e/reactive-feed/main.rs` (`assembly`) builds it. It is a private field of `Session`; no public accessor exists in part 1. The temp file is removed when the session ends, best effort.
  - **`/shutdown`,** which awaits `Fava::shutdown` and returns `null`, with later lines still running and account watches still kept. End of input drops every account watch, then awaits `Fava::shutdown` unless `/shutdown` already did.
  - **`KeyCommand`:** `/key generate`.
  - **`AccountCommand`, first cut:** `/account add-signer|add|select|list|watch|changed`. Every transition and read goes through `Fava::accounts()`. `list`, `watch` and `changed` read one `Live::level()` and return `revision`, `current` and each account's `public_key`; `can_sign` arrives with part 2. `watch` keeps its `Live<AccountsSnapshot>` with `Session::add_watch`, and `changed` reads it with `Session::watch` and calls `Session::remove_watch` once the level is closed.

  Verify:
  - `tools/cargow clippy -p e2e-repl --all-targets --locked --offline -- -D warnings`;
  - `git grep -n -E "\.(add_signer|add_account|select_account)\(" -- examples/crates/e2e-repl/src` finds each call (the same syntax as the searches below, so they can hit);
  - `git grep -n -E "\.(log_in|switch_account|log_out|current_account|account_state|replace_signer|can_sign_as)\(" -- examples/crates/e2e-repl` prints nothing: no `Fava` passthrough is used, and neither is `Accounts::current_account` or `Accounts::replace_signer`;
  - `git grep -n -E "(add_signer|add_account|select_account)\(" -- examples/crates/e2e-repl/src | grep -v -E "accounts(\(\))?\."` prints nothing: each call is on `accounts()` or on an `Accounts` bound as `accounts`, never on the `Fava`.

  Behaviour is verified end to end by 1.8.
- [ ] 1.7 Create `examples/e2e/account`:
  - **Package setup.** Package `fava2-account` with binary `account`: `src/main.rs` holding the `AccountApp` enum with `Key` and `Account` only (design decision 4). `BUILD.bazel` with `rust_binary` `account` and `rust_test` `accounts` (from `tests/bazel_accounts.rs`).
  - **Registration.** Add a workspace member and parity script entry, update the script's closing count, and add `:accounts` to `//:all`.
  - **README.** The commands of this cut, the scripts, how to run interactively (`tools/cargow run -p fava2-account`), and the fava2 public surface exercised. It says `/profile`, `/relay-list`, `clear-current`, `remove` and `sign` arrive in part 2, and that `live-identities` is deleted then.
  - **Index.** Add the `account/` row to `examples/e2e/README.md` and update its app count.
  - **Verify:** `tools/cargow build -p fava2-account --locked --offline` and `tools/check-build-parity.sh`.
- [ ] 1.8 Write the first cut of two scripts run with no relay. Each runs in a fresh process.
  - **`examples/e2e/account/scripts/accounts.txt`** covers:
    - the `account-app` scenarios "Two generated keys differ", "Selecting an unknown account fails" and "Selecting the current account changes nothing";
    - the `e2e-repl` scenarios "A script is the lines a person types", "Comments and blank lines do nothing", "A piped script echoes each line as written", "Binding a result and reading a field", "Reading an item of a list", "A generated secret is hidden and usable", "A result is JSON", "An error names the fava2 error", "A matching expectation passes", "An expected failure binds its message" and "A passing script exits cleanly".
  - **`examples/e2e/account/scripts/watch.txt`** covers the `e2e-repl` scenarios "A watch is read by a later line", "Closure is read after shutdown" and "The final state is read after shutdown". No line after `/shutdown` asks for a transition (design decision 10.5).

  Cargo test `tests/accounts.rs` (via `CARGO_BIN_EXE_account`) and Bazel test `tests/bazel_accounts.rs` (via the runfile) each pipe both scripts to the binary and assert, for each:
  - exit status 0;
  - stdout echoes every command line;
  - neither stdout nor stderr contains `nsec1`.

  Each test also pipes one-purpose scripts, written inline, and asserts:
  - exit status 1 with the named line on stderr, for:
    - an unbound variable;
    - `/account add $bob`, where `$bob` holds a record;
    - `/account select` with no argument;
    - `/expect-failure /account list`;
    - an `/expect` mismatch, after which a following line does not run;
    - `/account changed 99`, whose stderr names `99`;
  - `/account add-signer not-a-real-key` fails without printing its input.

  Verify: `tools/cargow nextest run -p fava2-account --test accounts --locked --offline` and `tools/bazelw test //examples/e2e/account:accounts --nocache_test_results --repository_disable_download`.
- [ ] 1.9 Run every check in `docs/testing.md` on one unchanged tree and record the commands, results and tree fingerprint (`git rev-parse HEAD` and `git diff HEAD | shasum -a 256`) under "Part 1" in `openspec/changes/e2e-account-repl/verification.md`. Verify: the section exists and each recorded command exited 0.

## 2. The rest of the account app (part 2)

- [ ] 2.1 Confirm part 1 landed and the part 2 surface exists, then implement the rest of the engine (design decisions 7, 9, 12, 13). Verify the surface:
  - `test -d examples/e2e/account && test -d examples/crates/e2e-repl`;
  - `git grep -n -E "pub fn (remove_account|clear_current_account|can_sign|sign)\(" -- crates/fava-accounts/src` finds all four;
  - `git grep -n -E "pub fn (scoped|apply)\(" -- crates/fava/src` finds `Fava::scoped`;
  - `git grep -n -E "pub fn (sign|publish|subscribe)\(" -- crates/fava/src` finds `FavaHandle`'s three.

  Then:
  - **`Session::fava`,** public, returning the owned `Fava<MemoryPublicationStore>`.
  - **`AccountCommand`, completed:** `/account clear-current|remove|sign`, and `can_sign` on each account of `list`, `watch` and `changed`. Every account transition and read goes through `Fava::accounts()`; `sign` goes through `Fava::scoped(Scope { account, .. })?.sign(builder)`.
  - **`PublishArgs` and `ReadArgs`.**

  Verify:
  - `tools/cargow clippy -p e2e-repl --all-targets --locked --offline -- -D warnings`;
  - the two `git grep` no-passthrough checks of 1.6, now with `clear_current_account` and `remove_account` added to the call names, still print nothing and find the calls respectively.

  Behaviour is verified end to end by 2.2 and 2.3.
- [ ] 2.2 Add `/profile` and `/relay-list` to `examples/e2e/account` (design decision 8), with `rust_test` `e2e` (from `tests/bazel_e2e.rs`) in its `BUILD.bazel` and `:e2e` in `//:all`, and the README's command list completed. Complete the two scripts. Each runs in a fresh process, in an order where each scenario's **WHEN** holds. A script that needs an account current runs `/account add-signer` then `/account select`.
  - **`examples/e2e/account/scripts/accounts.txt`**, now starting with "Adding two signers and selecting", adds:
    - every scenario of `account-app` requirement "Reading commands ask only the named relays";
    - the scenarios of "Account commands are the Accounts transitions" except "Adding a signer does not select it" and those part 1 covers;
    - the scenarios of "Signing uses the current account or the one named" except "A signed event is not published";
    - the `e2e-repl` scenarios "A quoted word keeps its spaces" and "A quoted reference is literal text".
  - **`examples/e2e/account/scripts/watch.txt`** carries `live-identities`' claims (design decision 11). It adds:
    - every scenario of `account-app` requirement "Accounts are watched across lines", in the order written;
    - "Adding a signer does not select it", as a `/account list` right after the burst's first `/account add-signer`.

  The part 1 assertions of `tests/accounts.rs` and `tests/bazel_accounts.rs` stay. Verify: `tools/cargow nextest run -p fava2-account --test accounts --locked --offline` and `tools/bazelw test //examples/e2e/account:accounts --nocache_test_results --repository_disable_download`.

- [ ] 2.3 Write `examples/e2e/account/scripts/profile.txt` against `$env.FAVA_E2E_RELAY_URL`, covering:
  - "A signed event is not published", first, for a `$dave` that publishes nothing else;
  - every scenario of `account-app` requirements "Publishing commands write to the named relays and return every answer" (the refusal as an `/expect-failure` line), "An account's profile is set and read" and "An account's relay list is set and read".

  Cargo test `tests/e2e.rs` and Bazel test `tests/bazel_e2e.rs` run `run-supervised.py -- <account binary>` with `FAVA_E2E_PROFILE=ordinary`, the script on stdin, and the fixture executables as in `examples/e2e/publish-as-account/tests/`. They assert exit status 0, and that neither stdout nor stderr contains `nsec1`.

  Verify, after the fixture preparation in `docs/testing.md`: `tools/cargow nextest run -p fava2-account --test e2e --locked --offline` and `tools/bazelw test //examples/e2e/account:e2e --nocache_test_results --repository_disable_download`.
- [ ] 2.4 Delete `examples/e2e/live-identities`, only after 2.2 and 2.3 pass (design decision 11):
  - `git rm -r examples/e2e/live-identities`;
  - remove its workspace member from the root `Cargo.toml`;
  - remove `"//examples/e2e/live-identities:test"` from `//:all` in `BUILD.bazel`;
  - remove both entries from `tools/check-build-parity.sh`, and set its closing line back to 9 e2e apps;
  - refresh `Cargo.lock` (`fava2-live-identities`) and `MODULE.bazel.lock` with `tools/cargow build --workspace --offline` and `tools/bazelw build //examples/e2e/account:account --repository_disable_download`.

  Verify:
  - `test ! -e examples/e2e/live-identities`;
  - `git grep -n -e live-identities -e live_identities -- ':!openspec/changes/e2e-account-repl' ':!examples/e2e/README.md'` prints nothing and exits 1 (`git grep -n -e e2e-support -- Cargo.toml` finds a line, so the syntax can hit);
  - `tools/cargow build --workspace --locked --offline`;
  - `tools/check-build-parity.sh`.

## 3. Docs

- [ ] 3.1 In `examples/e2e/README.md`:
  - remove the `live-identities` row; the `account/` row from 1.7 takes its place;
  - restore "all nine apps": `account` replaces `live-identities`;
  - replace the "historical request notes" harness paragraph with a pointer to `examples/crates/e2e-repl/README.md`, which now meets it.

  Verify: `git grep -n "account/" -- examples/e2e/README.md` finds the row, `git grep -n "all nine apps" -- examples/e2e/README.md` finds it, and `git grep -n -e live-identities -e "ordinary repl command lines" -- examples/e2e/README.md` prints nothing.

## 4. Gates

- [ ] 4.1 Run every check in `docs/testing.md` on one unchanged tree and record the commands, results and tree fingerprint (`git rev-parse HEAD` and `git diff HEAD | shasum -a 256`) under "Part 2" in `openspec/changes/e2e-account-repl/verification.md`. Verify: the section exists and each recorded command exited 0.

