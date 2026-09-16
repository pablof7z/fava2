> Reconciled with `separate-relay-event-ownership`: the app owns a non-generic
> `Events` handle and non-store-generic `Fava`; publication output is expressed as
> destination URLs plus actual relay answers, with unanswered URLs derived.

## Why

No e2e app can be driven through a shared command engine. Eight of the nine apps under `examples/e2e/` run fixed Rust sequences and print status lines. The ninth, `examples/e2e/live-identities`, is the account vertical's REPL written by hand: a stdin thread (`src/main.rs:242-257`), a word splitter (`:138-142`), a command `match` (`:145-227`) and a name index (`:14`, `:99-106`). `git grep -n "reedline\|clap" -- '*.toml' '*.rs'` finds nothing: the command engine decided on 2026-08-27 was never built. Building an account app beside `live-identities` would give one vertical two apps, so this change absorbs it.

The user's direction, recovered with dates in the DX notes:
- one coherent REPL per vertical, on a shared engine sized for "dozens" of apps;
- the runner "simply receives ordinary repl command lines and executes sequentially without a pty; any omitted promptable input fails, proving the script broken... no separate scenario format, terminal automation, or prose assertions";
- a command's whole result binds to a variable: `/key generate => $bobsKey`, then "wouldn't `=> [variable]` be better... or maybe even `bobPubkey = /command`?";
- shared shell, login, relay, replay, render and secret plumbing, separate from each app's domain commands;
- the first vertical is the account app, because every other vertical needs login and signing first.

## What Changes

- **Two parts, each with its own gate** (design decision 13). No REPL exists, and every change the account app waits for is unlanded, so the engine does not wait with it.
  - **Part 1, gated on nothing unlanded:** the engine, `/key generate`, `/shutdown`, and the account app's first cut, `/account add-signer|add|select|list|watch|changed`, built on today's `Fava::new`, `Fava::accounts` and `Accounts`. Its scripts prove the engine end to end.
  - **Part 2, gated on the order below:** `/account log-in|clear-current|remove|sign`, the signer field, the closed-owner refusal, `Session::view`, `/profile`, `/relay-list`, and deleting `live-identities`.
- **New `examples/crates/e2e-repl`**, a private example crate: the command engine and the plumbing every vertical REPL shares.
  - **Grammar.** One line grammar for a person and a script: `/command words`, `$name = /command words`, `$name.field.0` references, `$env.NAME`, `#` comments.
  - **Modes.** Terminal input runs interactively. Any other input runs as a script: each line is echoed, and the run stops at the first failure with a non-zero exit.
  - **Missing arguments.** A missing required argument is prompted for interactively and fails the line in a script. It never defaults.
  - **Results.** Every result is rendered as JSON. Secrets are usable as arguments and never shown.
  - **Assertions.** `/expect` and `/expect-failure` are ordinary commands. There is no other assertion form.
  - **Deadline.** One command deadline for every command.
  - **Account watches.** `/account watch` keeps a live view of the accounts in the session past its line, and its result carries the watch's number for later lines.
  - **`/shutdown`.** A built-in that shuts the app's `Fava` down while the session keeps reading lines, so closure can be observed.
  - **Shared commands.** `/key` and `/account` are mounted by every vertical. `/account` has `log-in`, `add-signer`, `add`, `select`, `clear-current`, `remove`, `list`, `watch`, `changed` and `sign`, named after the `Accounts` methods they call.
  - **Argument groups.** The flags used for publishing and reading.
- **New `examples/e2e/account`** (binary `account`): the account vertical. It adds `/profile set|show` and `/relay-list set|show` on top of the shared commands, with checked-in scripts run by Cargo and Bazel tests, one of them against the owned fixture relay.
- **`examples/e2e/live-identities` is deleted** once the account app's scripts prove every claim it makes (design decision 11): the crate, its workspace member, its `//:all` entry, its parity entries and its README row.
- **Dependencies:** `clap = "=4.6.6"` (derive), `reedline = "=0.51.0"` (no default features) and `crossterm = "=0.29.0"`. reedline 0.51.0 and its `itertools` 0.15 are fetched once with network (design decision 2).
- **Nothing in fava2 changes.** No fava2 crate depends on the new crates. The REPL is an app.
- **DX findings** from choosing the command set against fava2's surface are recorded in design decision 10.
- **Owed to the account app, not excluded.** Contacts and NIP-05 are part of the account vertical in the user's own scope ("signer/account lifecycle, profile metadata, contacts, relay lists, NIP-05, and account-owned lists/state where actually supported"). Each returns as a follow-up change to the account app, and neither is worked around here:
  - **contacts** land after `nip51-lists`, which replaces `follow-without-list`;
  - **NIP-05** lands after `http-requests`, which gives fava2 `View::http_get`.

## Capabilities

### New Capabilities

- `e2e-repl`: the line grammar, modes, variable binding, prompting and failing for missing arguments, rendering, secrets, assertions, the command deadline, account watches held by number and `/shutdown` that every e2e REPL shares.
- `account-app`: the account vertical's commands: keys, the account lifecycle through `Accounts`, watching accounts across lines, signing, and publishing and reading an account's profile and relay list on named relays.

### Modified Capabilities

None.

## Impact

- **New workspace members:** `examples/crates/e2e-repl`, `examples/e2e/account`. Each gets a `BUILD.bazel`, a README, its tests in `//:all`, and an entry in `tools/check-build-parity.sh`.
- **Removed workspace member:** `examples/e2e/live-identities` (`Cargo.toml:27`, `BUILD.bazel:70`, `tools/check-build-parity.sh:28`, `:62`, `examples/e2e/README.md:12`). The parity script's closing count stays at 9 e2e apps (`tools/check-build-parity.sh:76`).
- **Dependencies:** `clap`, `reedline`, `crossterm` as root workspace dependencies. `Cargo.lock` and `MODULE.bazel.lock` are updated.
- **Docs:** `examples/e2e/README.md` swaps the `live-identities` row for the account row and keeps "all nine apps". Its "historical request notes" paragraph on the harness convention points to the REPL that now meets it.
- **The other eight apps are unchanged** (design decision 11).
- **fava2 APIs used.**
  - **Part 1:** today's `Fava::new(accounts, events, publications)`, `Fava::accounts`, `Fava::shutdown`, `Accounts::{add_signer, add_account, select_account, live}` and `Live::{level, changed}`.
  - **Part 2:** those after the changes below: `View::scoped` with `Scope`, `View::sign`, and `Accounts` reached through `View::accounts()`, from the app's `Fava` through its deref.
  - No command in either part uses a `Fava` account forwarder.
- **Order and dependencies.**
  - **Part 1** depends on no unlanded change. A change that later reshapes `Fava::new` or `Accounts` migrates its one assembly and its `/account` calls like any example caller.
  - **Part 2** lands after `event-cache-stores` → `save-before-delivery` → `relay-subscription-sharing` → `event-ingest-matching` → `scoped-operations` → `signer-encryption` → `one-door-per-account-transition`. `plain-event-store`, named here before, has no change directory; `save-before-delivery` is its successor (`ls openspec/changes`). Neither `signer-encryption` nor `one-door-per-account-transition` is written yet (`ls openspec/changes` lists neither). Part 2 lands before `publication-settled`, which later drops `/profile set`'s required `--relay` (design decision 7).
  - **`one-door-per-account-transition`, widened.** `Accounts`, reached through `View::accounts()`, becomes the only door to account transitions. It deletes the twelve `Fava` account forwarders (`crates/fava/src/lib.rs:113-150`), adds `Accounts::log_in` as one commit (today `Fava::log_in` is two, `:113-117`), and deletes `Accounts::replace_signer` and `Accounts::current_account`. Every `/account` transition and read is specified against `Accounts`. It must also make every transition and `Accounts::sign` refuse with `Closed` after shutdown, so `log_in`, `add_signer` and `add_account` return `Result` (design decision 10.5).
  - **`signer-encryption`.** It settles the signer fact that `/account list` shows, and the refusal for an account with no signer. Which fact is Pablo's open call (design decision 12).

## Obsolete after this change

- `examples/e2e/live-identities`, replaced by the account app's `/account` commands and `scripts/watch.txt` (design decision 11).
