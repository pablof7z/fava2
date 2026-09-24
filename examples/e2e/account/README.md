# account

The account vertical's REPL, on the shared engine in
[`examples/crates/e2e-repl`](../../crates/e2e-repl/README.md). Every `/account`
command calls `Accounts` through `Fava::accounts()` under the method's name.

```text
/key generate
/account add-signer <secret_key>
/account add <public_key>
/account select <public_key>
/account clear-current
/account remove <public_key>
/account list
/account watch
/account changed <watch>
/account sign <content> --kind <n> [--as <public_key>]
/profile set [--name <text>] [--about <text>] [--picture <url>] --relay <url>... [--as <public_key>]
/profile show [<public_key>] [--relay <url>...] [--no-cache]
/shutdown
```

`/key`, `/account` and `/shutdown` are the shared commands of the engine.
`/profile` is this vertical's. A publishing command takes one
or more `--relay` and returns once every destination answered; a reading command
asks exactly the relays named, and `--no-cache` neither reads nor writes the
event cache, so `/profile show <key> --relay <url> --no-cache` shows what the
relay itself returns. `/profile set` replaces the whole profile.

## Run

Interactively:

```sh
tools/cargow run -p fava2-account
```

A script runs the same lines. Each script runs in a fresh process, so revisions
start at 0:

```sh
tools/cargow run -p fava2-account < examples/e2e/account/scripts/accounts.txt
```

- `scripts/accounts.txt`: keys, adding, selecting, removing and signing, errors.
- `scripts/watch.txt`: two watches across a burst of transitions, closure and the
  final state read after `/shutdown`.
- `scripts/profile.txt`: publishing and reading a profile
  against the ordinary fixture relay (`$env.FAVA_E2E_RELAY_URL`).

Cargo (`tests/accounts.rs`, `tests/e2e.rs`) and Bazel (`tests/bazel_accounts.rs`,
`tests/bazel_e2e.rs`) pipe the scripts to the binary and check exit status and echo. `e2e` runs `profile.txt` through
`examples/crates/e2e-support/live/run-supervised.py` with
`FAVA_E2E_PROFILE=ordinary`, so it needs the fixture executables of
`docs/testing.md`.

## fava2 surface exercised

`Fava::{new, accounts, scoped, shutdown}`, `Accounts::{add_signer, add_account,
select_account, clear_current_account, remove_account, live}`,
`Account::can_sign`, `Live::{level, changed}`, `Scope` and `Sources`,
`FavaHandle::{sign, publish, subscribe, query}`,
`Publication::{current, changed}`, `PublicationState::{is_terminal,
all_destinations_accepted, destinations, answers}`, `Results::relays`.
