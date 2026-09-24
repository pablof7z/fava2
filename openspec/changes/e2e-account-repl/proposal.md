> Reconciled with master on 2026-09-24. Built against `Fava<P>` (`Clone`, explicit
> `shutdown`), `Fava::scoped(Scope) -> FavaHandle<P>` and `Fava::accounts()` as they
> are. No prerequisite change remains.

## Why

No e2e app can be driven through a shared command engine. Eight of the nine apps under `examples/e2e/` run fixed Rust sequences and print status lines. The ninth, `examples/e2e/live-identities`, is the account vertical's REPL written by hand: a stdin thread (`read_stdin`), a word splitter, a command `match` and a name index. `git grep -n "reedline\|clap" -- '*.toml' '*.rs'` finds nothing: the command engine decided on 2026-08-27 was never built. Building an account app beside `live-identities` would give one vertical two apps, so this change absorbs it.

The user's direction, recovered with dates in the DX notes:
- one coherent REPL per vertical, on a shared engine sized for "dozens" of apps;
- the runner "simply receives ordinary repl command lines and executes sequentially without a pty; any omitted promptable input fails, proving the script broken... no separate scenario format, terminal automation, or prose assertions";
- a command's whole result binds to a variable: `/key generate => $bobsKey`, then "wouldn't `=> [variable]` be better... or maybe even `bobPubkey = /command`?";
- shared shell, account, relay, replay, render and secret plumbing, separate from each app's domain commands;
- the first vertical is the account app, because every other vertical needs an account and signing first.

## What Changes

- **Two parts, in build order, neither gated on another change** (design decision 13). Master has everything both parts call.
  - **Part 1:** the engine, `/key generate`, `/shutdown`, and the account app's first cut, `/account add-signer|add|select|list|watch|changed`. Its scripts prove the engine end to end.
  - **Part 2:** `/account clear-current|remove|sign`, the `can_sign` field, `Session::fava`, `/profile`, `/relay-list`, and deleting `live-identities`.
- **New `examples/crates/e2e-repl`**, a private example crate: the command engine and the plumbing every vertical REPL shares.
  - **Grammar.** One line grammar for a person and a script: `/command words`, `$name = /command words`, `$name.field.0` references, `$env.NAME`, `#` comments.
  - **Modes.** Terminal input runs interactively. Any other input runs as a script: each line is echoed, and the run stops at the first failure with a non-zero exit.
  - **Missing arguments.** A missing required argument is prompted for interactively and fails the line in a script. It never defaults.
  - **Results.** Every result is rendered as JSON. Secrets are usable as arguments and never shown.
  - **Assertions.** `/expect` and `/expect-failure` are ordinary commands. There is no other assertion form.
  - **Deadline.** One command deadline for every command.
  - **Account watches.** `/account watch` keeps a live view of the accounts in the session past its line, and its result carries the watch's number for later lines.
  - **`/shutdown`.** A built-in that shuts the app's `Fava` down while the session keeps reading lines, so closure can be observed.
  - **Shared commands.** `/key` and `/account` are mounted by every vertical. `/account` has `add-signer`, `add`, `select`, `clear-current`, `remove`, `list`, `watch`, `changed` and `sign`, named after the `Accounts` methods they call. There is no `log-in`: `add-signer` then `select` is the same job through the same door (design decision 9).
  - **Argument groups.** The flags used for publishing and reading.
- **New `examples/e2e/account`** (binary `account`): the account vertical. It adds `/profile set|show` and `/relay-list set|show` on top of the shared commands, with checked-in scripts run by Cargo and Bazel tests, one of them against the owned fixture relay.
- **`examples/e2e/live-identities` is deleted** once the account app's scripts prove every claim it makes (design decision 11): the crate, its workspace member, its `//:all` entry, its parity entries and its README row.
- **Dependencies:** `clap = "=4.6.6"` (derive), `reedline = "=0.51.0"` (no default features) and `crossterm = "=0.29.0"`, fetched once with network (design decision 2).
- **Nothing in fava2 changes.** No fava2 crate depends on the new crates. The REPL is an app.
- **DX findings** from choosing the command set against fava2's surface are recorded in design decision 10.
- **Owed to the account app, not excluded.** Contacts and NIP-05 are part of the account vertical in the user's own scope. Each returns as a follow-up change to the account app once fava2 has the surface, and neither is worked around here (design decision 10):
  - **contacts** need a way to build a list for an account that has none;
  - **NIP-05** needs fava2-owned HTTP.

## Capabilities

### New Capabilities

- `e2e-repl`: the line grammar, modes, variable binding, prompting and failing for missing arguments, rendering, secrets, assertions, the command deadline, account watches held by number and `/shutdown` that every e2e REPL shares.
- `account-app`: the account vertical's commands: keys, the account lifecycle through `Accounts`, watching accounts across lines, signing, and publishing and reading an account's profile and relay list on named relays.

### Modified Capabilities

None.

## Impact

- **New workspace members:** `examples/crates/e2e-repl`, `examples/e2e/account`. Each gets a `BUILD.bazel`, a README, its tests in `//:all`, and an entry in `tools/check-build-parity.sh`.
- **Removed workspace member:** `examples/e2e/live-identities` (its lines in `Cargo.toml`, `BUILD.bazel`, `tools/check-build-parity.sh` and `examples/e2e/README.md`). The parity script's closing count stays at 9 e2e apps.
- **Dependencies:** `clap`, `reedline`, `crossterm` as root workspace dependencies. `Cargo.lock` and `MODULE.bazel.lock` are updated.
- **Docs:** `examples/e2e/README.md` swaps the `live-identities` row for the account row and keeps "all nine apps". Its "historical request notes" paragraph on the harness convention points to the REPL that now meets it.
- **The other eight apps are unchanged** (design decision 11).
- **fava2 APIs used, all on master.**
  - **Part 1:** `Fava::new(accounts, events, publications)`, `Fava::accounts`, `Fava::shutdown`, `Accounts::{add_signer, add_account, select_account, live}` and `Live::{level, changed}`.
  - **Part 2:** `Accounts::{remove_account, clear_current_account}`, `Account::can_sign`, `Fava::scoped` with `Scope` and `Sources`, `FavaHandle::{sign, publish, subscribe}`.
  - No command uses a `Fava` account passthrough (`Fava::log_in`, `switch_account`, `add_signer`, …): each `/account` command calls `Accounts` through `Fava::accounts()`.
- **Order.** No other change gates either part. Part 2 lands after part 1. A change that later reshapes `Fava::new`, `Accounts` or the signer fact migrates the REPL's one assembly and its `/account` calls like any example caller.
- **Out of scope, not built, not needed.**
  - **Deleting the `Fava` account passthroughs and adding `Accounts::log_in`** would be a separate change. The REPL does not need it: it uses `Accounts` only and has no `log-in` command (design decision 10.3).
  - **A `Closed` refusal after shutdown** for `Accounts` transitions and `Accounts::sign` would be a separate fava2 change. The REPL asks for no transition after `/shutdown` (design decision 10.5).
  - **Signer encryption and NIP-46** are parked. `/account list` shows today's `Account::can_sign`, and a script that signs as an account with no signer sees today's `SignerUnavailable`.

## Obsolete after this change

- `examples/e2e/live-identities`, replaced by the account app's `/account` commands and `scripts/watch.txt` (design decision 11).
