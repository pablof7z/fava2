# publication-progress

Publish an event and follow its signature, routing and per-relay delivery progress through the
scoped `fava` API. At a terminal a live publication is drawn as a card that follows it.

## Watch a publication

Start the app with `tools/cargow run -p fava2-publication-progress`; it needs no environment.

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder
$k = LocalSigner::generate()
$s = $fava.scoped(Scope::new().with_signer($k).with_exclusive_relays(["wss://relay.example", "ws://127.0.0.1:9"]))
$p = $s.publication($s.publish(EventBuilder::new().kind(1).content("hello").finalize($k.public_key())))
```

The last line draws a card under the output: a status badge, the event, a row per relay with its
answer and a progress bar. It redraws as relays answer while you type other lines. When the
publication is over the card leaves, and a summary such as
`$p: stopped after 1 of 2 relays answered` stays in the output. Esc selects a row:
`s` stops delivery, and `r` on a relay that refused publishes the signed event again to that relay
only, as a new publication with its own card. `/hide $p` takes a card away and `/show $p` brings it
back.

The event's author needs a signer in scope: publishing without one fails at once with `NoSigner`.
`publish` returns the publication id with the event still unsigned; signing and delivery
continue afterward. `publication(id)` is a `Live<PublicationState>`: a variable bound to it shows
the current state each time it is read, and `wait!` waits for it to change.

The state shows the event (its signature is `null` until signed), the targets, each relay's
answer (`Accepted` or `Refused`, with the relay's own message), whether routing finished,
whether the publication was stopped, and any `signing_error`.

## Routing

A scope without exclusive relays uses the app's fallback router, which starts with no relay:

```text
use publication_progress::fallback
fallback().add("wss://relay.example")
$routed = $fava.scoped(Scope::new().with_signer($k))
$id = $routed.publish(EventBuilder::new().kind(1).content("routed").finalize($k.public_key()))
```

## Stop delivery

```text
$fava.default().stop_publication($p.record.id)
$p.record.stopped
```

`stop_publication` keeps the publication's readable progress, which reports `stopped`. A relay
that never answered reads `not sent · stopped` on the card; a late relay answer remains visible.

## The checked script

The script runs against the fixture's accepting and refusing relays. Set
`FAVA_E2E_ORDINARY_RELAY_BIN` to the ordinary relay executable and run the app under the shared
launcher:

```sh
FAVA_E2E_PROFILE=publication-progress python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava2-publication-progress < examples/e2e/publication-progress/scripts/progress.txt
```

The terminal tests (`tests/pty.rs`) drive the card through a pseudo-terminal with no fixture.
