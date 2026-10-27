# account

An account REPL using current fava operations: attach signers, select an account, sign without
publishing, publish the exact signed event, and keep a read whose author follows account selection.

Run `cargo run -p fava2-account` for local `/key`, `/account`, `/status`, and `/sign`.
For relay-backed reads, use the shared ordinary fixture:

```sh
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- cargo run -p fava2-account
```

The fixture requires `FAVA_E2E_ORDINARY_RELAY_BIN` pointing to the declared ordinary relay binary.
`scripts/accounts.txt` and `selection.txt` exercise local signing. `events.txt` and `publish.txt`
run against that fixture, using `$env.FAVA_E2E_RELAY_URL`.

```text
$alice = /key generate
/account add-signer $alice.private_key
/account select $alice.public_key
$signed = /sign "hello" --kind 1
/publish $signed.id --relay $env.FAVA_E2E_RELAY_URL
/read $signed.id --relay $env.FAVA_E2E_RELAY_URL
```

`/key generate` returns hexadecimal `private_key` and `public_key`, plus their Bech32 encodings
as `nsec` and `npub`. `/account add-signer` accepts either the private key or its nsec encoding;
its result contains `npub` and hexadecimal `pubkey`. `/account new` makes a key and attaches it
the same way, without `/key generate`; neither selects the account.

`/sign --as <pubkey>` overrides the account for that operation without selecting it. Signing
does not enter event storage. `/publish` retains the same signed event through
`Scoped::publish(Arc<Event>)`; `/read` collects incremental changes and waits for the named event in its relay-scoped
subscription. Its output describes that event, without asserting a relay acknowledgment.

`/follow --kind 1 --relay <url>` returns a watch number. `/changed <watch> <event-id>` waits for
that event to be the retained read's only result. The request uses `FavaAccounts::live()` mapped into
`FilterInput::live` filters, so changing the selected account updates the existing read and relay demand.
It performs no event validation or account-specific filtering outside fava.
