# publication-progress

Publish an event and follow its signature, routing and per-relay delivery progress through the
scoped `fava` API.

## Publish and follow

Start the app with `tools/cargow run -p fava2-publication-progress`. The accepting and refusing
relay URLs come from the fixture: set `FAVA_E2E_ORDINARY_RELAY_BIN` to the ordinary relay
executable and run the app under the shared launcher, with the checked script on standard input
to replay it. `--relay` selects exclusive destinations; omitting it uses the installed fallback
router targeting both fixture relays.

```sh
FAVA_E2E_PROFILE=publication-progress python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava2-publication-progress < examples/e2e/publication-progress/scripts/progress.txt
```

```text
$alice = /key generate
/account add-signer $alice.private_key
/account select $alice.public_key
$sent = /publication publish "hello" --kind 1 --relay $env.FAVA_E2E_ACCEPT_URL
/publication show $sent.publication
/publication wait $sent.publication
```

The event's author needs a signer in scope: publishing without one fails at once with `NoSigner`.
`publish` returns a publication number and its initial state. `show` reads its current state;
`wait` awaits its next change and returns the updated state. A state with a durable terminal
record or a signing error is returned immediately. Repeat `wait` to follow subsequent changes.

The output includes the event ID, signature presence, pending destinations, accepted/refused
answers and their messages, routing completion, cancellation and any signing error. An absent
signature with no error means awaiting a signature while the publication is unstopped, including
while signing is running.

## Stop delivery

```text
/publication stop $sent.publication
/publication show $sent.publication
```

`stop` forwards `Scoped::stop_publication`; the retained state reports `stopped`. A late relay
answer remains visible.

## Use the live publication state

The demo keeps the `Live<PublicationState>` returned by `Scoped::publication(id)`. `show` reads
`snapshot()`; `wait` uses `changed().await` before reading again. Signing errors come from that
same state, while relay refusals keep the relay's own message.

```rust,ignore
let mut progress = scoped.publication(id).expect("retained publication");
let state = progress.snapshot();
println!("answers: {:?}", state.record.answers);
if !state.record.is_terminal() && state.signing_error.is_none() {
    progress.changed().await?;
}
let state = progress.snapshot();
println!("answers: {:?}; signing error: {:?}", state.record.answers, state.signing_error);
```
