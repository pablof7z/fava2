# account

An account REPL using current fava operations: keep signers, select the default account, make and sign
events with the shared `/event` commands, publish the exact signed event, and keep a read whose
author follows account selection.

Run `cargo run -p fava2-account` for local `/key`, `/account`, `/event`, and `/status`.
For relay-backed reads, use the shared ordinary fixture:

```sh
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- cargo run -p fava2-account
```

The fixture requires `FAVA_E2E_ORDINARY_RELAY_BIN` pointing to the declared ordinary relay binary.
`scripts/accounts.txt` exercises local signing. `events.txt` and `publish.txt` run against that
fixture, using `$env.FAVA_E2E_RELAY_URL`.

```text
$alice = /key generate
/account add-signer $alice.private_key
$note = /event new
$note.kind = 1
$note.content = "hello"
/event sign $note $alice.public_key
/event validate $note
/publish $note --relay $env.FAVA_E2E_RELAY_URL
/read $note.id --relay $env.FAVA_E2E_RELAY_URL
```

`/key generate` returns hexadecimal `private_key` and `public_key`, plus their Bech32 encodings
as `nsec` and `npub`. `/account add-signer` accepts the private key, its nsec encoding or a
password-protected `ncryptsec1` string; its result contains `npub` and hexadecimal `pubkey`. At a
terminal an `ncryptsec1` key asks for its password, typed as `*`:

```text
/account add-signer ncryptsec1qgg9947rlpvqu7…
Password: *****
```

A script cannot answer the prompt, so an `ncryptsec1` line fails there. `/account new` makes a key
and keeps it the same way, without `/key generate`; neither selects the account. The session holds
the signers (fava keeps no registry); `/account select` makes one the default scope's signer.

`/event new|from|sign|validate` are the shared event commands. `/event sign <event> <account>`
finalizes a draft for the named account and signs it with that account's signer; selecting an
account does not choose the signer. Without an account the command signs through the default
scope, whose signer is the selected account, so with none selected a draft fails with `no account
to finalize the draft: /event sign <event> <account>` and a finished event fails with `NoSigner`. Signing does not enter
event storage. `/publish <event> --relay <url>...` takes a signed event object and retains it through
`Scoped::publish(Arc<Event>)`; a draft fails with `a draft is not an event; /event sign finalizes it`.
`/read` collects incremental changes and waits for the named event in its relay-scoped
subscription. Its output describes that event, without asserting a relay acknowledgment.

`/follow --kind 1 --relay <url>` returns a watch number. `/changed <watch> <event-id>` waits for
that event to be the retained read's only result. The request uses `Fava::defaults()` (a
`Live<ResolvedScope>`) mapped into `FilterInput::live` filters, so changing the selected account
(`/account select`) updates the existing read and relay demand; selection drives `/follow` only. It performs no event validation or
account-specific filtering outside fava.
