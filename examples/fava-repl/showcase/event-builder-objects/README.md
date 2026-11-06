# event-builder-objects

Alice and Bob share one client. Alice posts a note that mentions Bob and carries a hashtag; Bob
posts his own. Each event is signed by the account its scope names. No relay is needed. The module
that gives the REPL the builder, with the Rust an app writes, is
[`fava_event_builder`](../../modules/fava_event_builder/README.md).

## How it works

The builder never holds a key. `signer.sign(draft)` finalizes the draft as that signer's public key
and signs the completed id, so the same draft signed by Alice or by Bob gives two different events.
`tag_pubkey` and a `t` tag are rows on the draft; the event's id covers them, so `verify()` passes
only if the rows and the signature still match.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-objects/event-builder-objects.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=signed_events_verify`.
