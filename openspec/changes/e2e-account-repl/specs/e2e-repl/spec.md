## Purpose

Give every fava2 end-to-end app one command line that a person types and a script feeds unchanged, with each result bound to a variable and checked by ordinary commands.

## ADDED Requirements

### Requirement: One line grammar for people and scripts
The REPL SHALL read one command per line: `/` followed by the command's words.
- **Words** SHALL be separated by spaces. A word in double quotes SHALL keep its spaces, with `\"` and `\\` as its only escapes.
- **Blank lines** and lines whose first character is `#` SHALL do nothing.
- **One format.** A person typing and a script fed line by line SHALL use the same lines with the same meaning. There SHALL be no other script or scenario format.

#### Scenario: A script is the lines a person types
- **WHEN** the lines `$bob = /key generate` and `/account add-signer $bob.secret_key` are piped to the REPL
- **THEN** the second line attaches a signer for the key the first line generated, exactly as when the two lines are typed

#### Scenario: A quoted word keeps its spaces
- **WHEN** a script runs `$e = /account sign "hello world"` after logging in
- **THEN** `/expect $e.content "hello world"` succeeds

#### Scenario: Comments and blank lines do nothing
- **WHEN** a script holds a `#` line and a blank line between two commands
- **THEN** only the two commands run, and neither extra line is echoed as a command

### Requirement: The input decides the mode
- **Interactive.** When standard input is a terminal, the REPL SHALL run interactively. It SHALL edit lines, keep history for the session only, show each error and read the next line.
- **Scripted.** Otherwise the REPL SHALL run its input as a script. It SHALL print each command line, prefixed with `> ` and exactly as written, before that line's result.
- **No files.** The REPL SHALL write no line to any file.

#### Scenario: A piped script echoes each line as written
- **WHEN** `$bob = /key generate` is piped to the REPL
- **THEN** standard output shows `> $bob = /key generate` followed by the result

### Requirement: A script stops at its first failure
In a script, the first line that fails SHALL end the run.
- **On failure.** Standard error SHALL name the line number and the error. No later line SHALL run, and the exit status SHALL be 1.
- **On success.** When every line succeeds, the exit status SHALL be 0.

#### Scenario: A failing line ends the script
- **WHEN** line 2 of a three-line script fails
- **THEN** standard error names line 2, line 3 does not run, and the exit status is 1

#### Scenario: A passing script exits cleanly
- **WHEN** every line of a script succeeds
- **THEN** the exit status is 0

### Requirement: A command's whole result binds to a variable
- **Binding.** A line `$name = /command words` SHALL run the command and bind its whole result to `$name`, replacing any earlier value. A name SHALL be ASCII letters, digits and `_`, starting with a letter. `env` SHALL NOT be bindable.
- **Substitution.** Before the command runs, an unquoted word that is exactly a reference SHALL be replaced by the value it names. A reference is `$name` followed by any number of `.field` record fields and `.N` list positions counted from 0. The value SHALL stay one argument whatever it contains. A quoted word SHALL never be replaced.
- **What can be passed.** Only text, numbers, booleans, null and secrets SHALL be passed as arguments. Passing a record or a list SHALL fail the line.
- **Errors.** A reference to an unbound variable, a missing field or a position past the end SHALL fail the line. When the command fails, the variable SHALL keep its earlier value, or stay unbound.

#### Scenario: Binding a result and reading a field
- **WHEN** a script runs `$bob = /key generate` and then `/account add $bob.public_key`
- **THEN** the added account is the generated public key

#### Scenario: Reading an item of a list
- **WHEN** a script adds a signer for `$bob` as its only account and runs `$l = /account list`
- **THEN** `/expect $l.accounts.0.public_key $bob.public_key` succeeds, and a reference to `$l.accounts.1` fails the line

#### Scenario: A quoted reference is literal text
- **WHEN** a script runs `$e = /account sign "$bob"` after logging in
- **THEN** the signed event's content is the text `$bob`

#### Scenario: An unbound variable fails the line
- **WHEN** a script runs `/account select $carol.public_key` and `$carol` was never bound
- **THEN** the line fails naming `$carol`, and no command runs

#### Scenario: A record is not an argument
- **WHEN** a script runs `/account add $bob` where `$bob` holds a record
- **THEN** the line fails saying `$bob` is a record, and no command runs

### Requirement: Environment values are read by name
An unquoted word `$env.NAME` SHALL be replaced by the value of the environment variable `NAME`. When `NAME` is unset, the line SHALL fail naming it.

#### Scenario: The fixture relay from the environment
- **WHEN** `FAVA_E2E_RELAY_URL` is set and a script passes `--relay $env.FAVA_E2E_RELAY_URL`
- **THEN** the command receives that URL

#### Scenario: An unset variable fails the line
- **WHEN** a script references `$env.NOT_SET` and that variable is unset
- **THEN** the line fails naming `NOT_SET`

### Requirement: A missing required argument is asked for or fails, never defaulted
When a line omits a required argument:
- **Interactive.** The REPL SHALL ask for each missing argument by name, then run the command with the answers.
- **Scripted.** The line SHALL fail, naming each missing argument.
- **Never defaulted.** No required argument SHALL take a value the line and the answers did not give.

#### Scenario: A script omits a required argument
- **WHEN** a script runs `/account select` with no public key
- **THEN** the line fails naming `public_key`, the current account is unchanged, and the exit status is 1

#### Scenario: A person omits a required argument
- **WHEN** a person types `/account select` at the terminal and answers the prompt for `public_key` with a known account
- **THEN** that account becomes current

### Requirement: Results are JSON on standard output, errors on standard error
- **Results.** Each result SHALL be printed to standard output as one JSON value. Public keys SHALL render as `npub`, and event ids as hex.
- **Errors.** Each error SHALL be printed to standard error, naming the fava2 error it came from.
- **Keys given as input.** Every command SHALL accept a public key as `npub` or hex.

#### Scenario: A result is JSON
- **WHEN** a script runs `/account list`
- **THEN** standard output holds a JSON object with `revision`, `current` and `accounts`

#### Scenario: An error names the fava2 error
- **WHEN** a script runs `/account select` with a public key no account has
- **THEN** standard error names `UnknownAccount`

### Requirement: Secrets are usable and never shown
- **Never shown.** A secret SHALL render as `"<secret>"` wherever the REPL prints: results, errors, failed expectations and prompts.
- **Usable.** A secret passed as an argument SHALL give the command its real value.
- **Rejected input.** An argument rejected as a secret SHALL be reported without the text given.
- **Prompting.** An interactive prompt for a secret argument SHALL NOT echo what is typed.

#### Scenario: A generated secret is hidden and usable
- **WHEN** a script runs `$bob = /key generate` and `$me = /account add-signer $bob.secret_key`
- **THEN** the first result shows `"secret_key": "<secret>"`, and `/expect $me.public_key $bob.public_key` succeeds

#### Scenario: A rejected secret is not printed
- **WHEN** a script runs `/account add-signer not-a-real-key`
- **THEN** the line fails and neither output stream contains `not-a-real-key`

### Requirement: Assertions are ordinary commands
- **`/expect <actual> <expected>`** SHALL compare its two arguments after substitution.
  - **Equal** when their text is identical. A secret compares by its real value.
  - **Returns** the value when equal.
  - **Fails** showing both otherwise, with secrets hidden.
- **`/expect-failure <command line>`** SHALL run the inner line, references included. It SHALL succeed with `{ "message": … }` when that line fails, and SHALL fail when it succeeds.
- **No other form.** There SHALL be no other assertion form.

#### Scenario: A matching expectation passes
- **WHEN** a script runs `$me = /account add-signer $bob.secret_key` and `/expect $me.public_key $bob.public_key`
- **THEN** the line succeeds

#### Scenario: A mismatch ends the script
- **WHEN** a script runs `/expect $me.public_key $carol.public_key` for two different keys
- **THEN** the line fails showing both public keys, and the exit status is 1

#### Scenario: An expected failure binds its message
- **WHEN** a script runs `$e = /expect-failure /account select $carol.public_key` for an unknown account
- **THEN** the line succeeds, and `$e.message` names `UnknownAccount`

#### Scenario: An expected failure that succeeds fails
- **WHEN** a script runs `/expect-failure /account list`
- **THEN** the line fails, and the exit status is 1

### Requirement: Every command ends within the command deadline
A command that has not finished 30 seconds after it started SHALL fail with an error naming the command and the deadline. An interactive session SHALL then read the next line; a script SHALL stop.

#### Scenario: A command that never finishes
- **WHEN** a script runs a command that has not finished 30 seconds after it started
- **THEN** the line fails naming the command and the deadline, and the exit status is 1

### Requirement: An account watch is kept across lines by number
- **Keeping.** `/account watch` SHALL keep its watch in the session past its line. Its result SHALL carry the number the session gives that watch, in a field, so a later line passes it as a scalar reference. Numbers SHALL start at 1 and count up, and no number SHALL be given to a second watch.
- **Reading.** A later command naming that number SHALL reach the same watch.
- **Errors.** Naming a number with no watch SHALL fail the line naming the number.
- **Removal.** A watch the session stops keeping SHALL NOT be reachable again.
- **End of input.** When input ends, the session SHALL drop every watch.

#### Scenario: A watch is read by a later line
- **WHEN** a script runs `$w = /account watch`, then an account transition, then `$c = /account changed $w.watch`
- **THEN** `/expect $c.watch $w.watch` succeeds, and `/expect-failure /expect $c.revision $w.revision` succeeds

#### Scenario: A number with no watch
- **WHEN** a script runs `/account changed 99` and no watch has number 99
- **THEN** the line fails naming `99`, and the exit status is 1

#### Scenario: A removed number is not reused
- **WHEN** the session keeps a watch, removes it, and then keeps another
- **THEN** the second number is greater than the first, and naming the first fails the line

### Requirement: `/shutdown` stops the app and the session keeps reading
- **`/shutdown`** SHALL be a built-in command of every e2e REPL. It SHALL await the app's `Fava::shutdown` and return `null`.
- **After it,** later lines SHALL still run, and account watches SHALL stay kept, so a command can read that an owner closed.
- **Closed owners refuse.** After it, a line that asks a closed owner to change state or do work SHALL fail naming `Closed`, and an interactive session SHALL read the next line. A line that reads an owner's final state SHALL still succeed.
- **End of input** SHALL drop every account watch and then await `Fava::shutdown`, unless `/shutdown` already did.
- **No app** SHALL define its own command to stop.

#### Scenario: Closure is read after shutdown
- **WHEN** a script runs `$w = /account watch`, `/shutdown` and `$c = /account changed $w.watch`
- **THEN** `/expect $c.closed true` succeeds, and the exit status is 0

#### Scenario: A closed owner refuses and the script goes on
- **WHEN** after `/shutdown` a script runs `$e = /expect-failure /account select $bob.public_key` for a known account that is not current, then `$l = /account list`
- **THEN** `$e.message` names `Closed`, `/account list` returns the final accounts, and the exit status is 0
