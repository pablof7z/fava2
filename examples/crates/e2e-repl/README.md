# e2e-repl

The command engine every fava2 end-to-end REPL shares. A person types command
lines and a script feeds the same lines. Nothing in fava2 depends on this crate.

```text
# a comment
$bob = /key generate
$me = /account add-signer $bob.secret_key
/expect $me.public_key $bob.public_key
/expect-failure /account select $nobody.public_key
```

## Behaviour

- **Lines.** `/command words`, `$name = /command words`, `#` comments, blank lines.
  A word in double quotes keeps its spaces (`\"` and `\\` escape). Only a whole
  unquoted word `$name(.field|.N)*` or `$env.NAME` is replaced, by a scalar.
- **Modes.** A terminal runs interactively (line editing, session history, a
  missing required argument is asked for). Any
  other input is a script: each command line is echoed as `> line`, the run stops
  at the first failure with `line N: message` on stderr and exit status 1.
- **Results** in a script are one JSON value on one line on stdout: public keys as
  `npub`, event ids as hex. Keys are test data and print in full. Errors name the
  fava2 error's `Debug` form. At a terminal only, results are indented and
  coloured, errors are red, Tab completes command names and flags, and the prompt
  shows the current account.
- **Built-ins.** `/expect <actual> <expected>`, `/expect-failure <line>`,
  `/shutdown` (shuts the app's `Fava` down; lines keep running so closure can be
  read), `/help`.
- **Authentication.** The session's `Fava` answers a relay's NIP-42 challenge as the account
  the relay requires, else as the current account, and declines with neither, unless the app
  supplies its own policy with `Commands::auth_policy`.
- **Deadline.** Every command ends within 30 s or fails naming the deadline.
- **Watches.** `/account watch` and `/event follow` keep a live view past their
  line and return its number; `/account changed <n>` and `/event changed <n>` wait
  for its next change. Both share one numbering.

## Modules

| Module | Holds |
| --- | --- |
| `line` | words, binding, references |
| `output` | `Output`, `CommandError`, JSON rendering |
| `input` | the input thread: `Terminal` (reedline, crossterm), `Script`, one request at a time |
| `run` | modes, prompting, the deadline, `Session`, the built-ins |
| `account` | `KeyCommand`, `AccountCommand` |
| `event` | `EventCommand`: `/event publish`, `publish-signed`, `accept-signed`, `count`, `read`, `follow`, `changed`; the kind is always given, except to count |
| `signed` | `SignedCommand`: `/signed create`, signing with a key that is not in Accounts; keeps the events `/account sign` and `/signed create` return by id, and `signed_event` reads one back |
| `scope` | `ScopeCommand`: `/scope apply --relay`, the relays every operation asks by default |
| `args` | `PublishArgs`, `ReadArgs`: the flags publishing and reading commands share; `--as`, `--tags <name> <value>... ; ...` and `--created-at` shape the published event; `publish_in`, the one publishing door, for a command whose destinations are its protocol's |
| `sent` | `sent_by`: the events one relay sent, read by a subscription that asks only that relay |
| `wait` | `wait_until`: waits on a `Live` until a predicate holds; the one wait every app uses |

## Public surface

`run`, `Commands`, `CurrentAccount`, `States`, `Session` (`fava()`, `state::<T>()`), `Output`, `CommandError`,
`KeyCommand`, `AccountCommand`, `EventCommand`, `SignedCommand`, `ScopeCommand`, `PublishArgs`, `ReadArgs`,
`publish_in`, `sent_by`, `wait_until`, and `event_output` and `tags_output`, which render an event as
`{ id, author, kind, created_at, content, tags }` and tags as rows of text, as the shared
commands do. An app defines one clap `Subcommand` enum that mounts the shared commands it
needs beside its own, implements `Commands::run` and calls `e2e_repl::run::<App>()`. An app
that routes also overrides `Commands::configure(fava)`, which completes the session's `Fava`
while it is built (`fava.routers(..)`); the default leaves it as it is. An app that decides
NIP-42 challenges itself overrides `Commands::auth_policy(current, states)`, which returns the
policy the `Fava` is built with (the default answers as the required or current account);
`current` reads the session's current account and `states` is the same `States` that
`Session::state` reads, so the policy and the app's commands share one value. Its
own state that outlives a line (a live composition, say) is `Session::state::<T>()`: one
`Default` value per type, dropped before `Fava` shuts down. `/account list --account <key>`
lists only that account. See
`examples/e2e/account/src/main.rs`, `examples/e2e/reactive-feed/src/main.rs`,
`examples/e2e/simple-groups/src/main.rs` and `examples/e2e/relay-auth/src/main.rs`.
