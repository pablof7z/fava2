# publication-progress

Publish an event and follow its signature, routing and per-relay delivery progress through the
scoped `fava` API.

## Publish and follow

Start the app with `tools/cargow run -p fava2-publication-progress`. The accepting and refusing
relay URLs come from the fixture: set `FAVA_E2E_ORDINARY_RELAY_BIN` to the ordinary relay
executable and run the app under the shared launcher, with the checked script on standard input
to replay it. A scope with exclusive relays publishes to exactly those; a scope without them uses
the installed fallback router, which targets both fixture relays.

```sh
FAVA_E2E_PROFILE=publication-progress python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava2-publication-progress < examples/e2e/publication-progress/scripts/progress.txt
```

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder

$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$to_accept = $fava.scoped(Scope::new().with_signer($alice_signer).with_exclusive_relays([$env.FAVA_E2E_ACCEPT_URL]))
$id = $to_accept.publish(EventBuilder::new().kind(1).content("hello").finalize($alice))
$progress = $to_accept.publication($id)
wait!($progress.record.is_terminal() == true)
$progress.record.answers
```

The event's author needs a signer in scope: publishing without one fails at once with `NoSigner`.
`publish` returns the publication id with the event still unsigned; signing and delivery
continue afterward. `publication(id)` is a `Live<PublicationState>`: a variable bound to it shows
the current state each time it is read, and `wait!` waits for it to change.

The state shows the event (its signature is `null` until signed), the targets, each relay's
answer (`Accepted` or `Refused`, with the relay's own message), whether routing finished,
whether the publication was stopped, and any `signing_error`.

## Stop delivery

```text
$fava.default().stop_publication($id)
$progress.record.stopped
```

`stop_publication` keeps the publication's readable progress, which reports `stopped`. A late
relay answer remains visible.
