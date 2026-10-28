# account

An app keeps its user's keys as signers, selects the default account, signs events as the
account it names, publishes the exact signed event, and keeps a read whose author follows the
selected account. `modules/account` binds `fava_signer_local` (`LocalSigner`).

Run `tools/cargow run -p fava-repl` for local signing; `scripts/accounts.txt` needs no relay. For
relay-backed reads, use the shared ordinary fixture:

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/account/scripts/events.txt
```

`events.txt` and `publish.txt` run against that fixture, using `$env.FAVA_E2E_RELAY_URL`.

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder

$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$relay = $env.FAVA_E2E_RELAY_URL
$signed = $fava.scoped(Scope::new().with_signer($alice_signer)).sign(EventBuilder::new().kind(1).content("hello"))
$signed.verify()
$on_relay = $fava.scoped(Scope::new().with_exclusive_relays([$relay]))
$id = $on_relay.publish($signed)
$read = $on_relay.subscribe({"ids": [$signed.id]})
wait!($read.event_count == 1)
assert_eq!($read.events.0.id, $signed.id)
```

`LocalSigner::generate()` makes a key; `$alice_signer.private_key_bytes()`, `.nsec` and `.npub` show
it, and `.public_key()` is the account. `LocalSigner::try_from` takes hex, an nsec or
a password-protected `ncryptsec1` string. At a terminal an `ncryptsec1` key asks for its password,
typed as `*`:

```text
fava_signer_local::LocalSigner::try_from("ncryptsec1qgg9947rlpvqu7…")
Password: *****
```

A script cannot answer the prompt, so an `ncryptsec1` line fails there. fava keeps no registry of
accounts; the script holds its signers in variables. `$fava.apply(Scope::new().with_signer($alice_signer))`
makes one the default scope's signer, and `$fava.default().account()` reads it.

`$scoped.sign($draft)` finalizes the draft as the scope's signer and signs it, keeping the fields the
draft sets. `$fava.scoped(Scope::new().with_signer($bob_signer))` signs as a named account and
leaves the default alone; `$fava.default().sign($draft)` signs as the selected account. With no
default signer the signing fails with `NoSigner`, and an event of another author becomes a fresh
event for the signing account. Signing does not enter event storage. `publish` takes the signed
event and retains it through `Scoped::publish(Arc<Event>)`.

`fixture::follow(kind, relay)` returns a `Subscription` to that kind on that relay whose author is
the default scope's current account. The request uses `Fava::defaults()` (a `Live<ResolvedScope>`)
mapped into `FilterInput::live` filters, so changing the selected account with `$fava.apply(..)`
updates the existing read and relay demand. It is a `fixture` function, not fava's, because the
mapping needs a `Live::map` closure that no REPL line can write; it goes when fava has a reactive
follows filter.

```text
use fixture::follow
$f = follow(1, $relay)
wait!($f.events == [$a])
$fava.apply(Scope::new().with_signer($bob_signer))
wait!($f.events == [$b])
```
