# account

An account REPL that calls fava's own API: keep signers, select the default account, build and sign
events, publish the exact signed event, and keep a read whose author follows account selection.
Its one function of its own is `account::follow`.

Run `cargo run -p fava2-account` for local signing. For relay-backed reads, use the shared
ordinary fixture:

```sh
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- cargo run -p fava2-account
```

The fixture requires `FAVA_E2E_ORDINARY_RELAY_BIN` pointing to the declared ordinary relay binary.
`scripts/accounts.txt` exercises local signing. `events.txt` and `publish.txt` run against that
fixture, using `$env.FAVA_E2E_RELAY_URL`.

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder

$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$relay = $env.FAVA_E2E_RELAY_URL
$signed = $fava.scoped(Scope::new().with_signer($alice_signer)).sign(EventBuilder::new().kind(1).content("hello").finalize($alice))
$signed.verify()
$on_relay = $fava.scoped(Scope::new().with_exclusive_relays([$relay]))
$id = $on_relay.publish($signed)
$read = $on_relay.subscribe({"ids": [$signed.id]})
wait!($read.event_count == 1)
assert_eq!($read.events.0.id, $signed.id)
```

`LocalSigner::generate()` makes a key; `$alice_signer.private_key_bytes()`, `.nsec` and `.npub` show
it, and `.public_key()` is the account. `LocalSigner::from_private_key_bytes` takes hex, an nsec or
a password-protected `ncryptsec1` string. At a terminal an `ncryptsec1` key asks for its password,
typed as `*`:

```text
fava_signer_local::LocalSigner::from_private_key_bytes("ncryptsec1qgg9947rlpvqu7…")
Password: *****
```

A script cannot answer the prompt, so an `ncryptsec1` line fails there. fava keeps no registry of
accounts; the script holds its signers in variables. `$fava.apply(Scope::new().with_signer($alice_signer))`
makes one the default scope's signer, and `$fava.default().account()` reads it.

Signing is two steps: `$draft.finalize($alice)` returns the unsigned event and `$scoped.sign(..)`
signs it with the scope's signer. `$fava.scoped(Scope::new().with_signer($bob_signer))` signs as a
named account and leaves the default alone; `$fava.default().sign($draft.finalize($fava.default().account()))`
signs as the selected account. With no default signer the signing fails with `NoSigner`, and a signer
rejects an event of another author. Signing does not enter event storage. `publish` takes the signed
event and retains it through `Scoped::publish(Arc<Event>)`.

`account::follow(kind, relay)` returns a `Subscription` to that kind on that relay whose author is
the default scope's current account. The request uses `Fava::defaults()` (a `Live<ResolvedScope>`)
mapped into `FilterInput::live` filters, so changing the selected account with `$fava.apply(..)`
updates the existing read and relay demand. It is a function of this app because the mapping needs
a `Live::map` closure that no REPL line can write.

```text
use account::follow
$f = follow(1, $relay)
wait!($f.events == [$a])
$fava.apply(Scope::new().with_signer($bob_signer))
wait!($f.events == [$b])
```
