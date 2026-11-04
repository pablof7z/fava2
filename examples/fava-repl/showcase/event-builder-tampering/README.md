# event-builder-tampering

A client verifies every event it receives. The events a forger would send are built through the
builder: `id`, `pubkey` and `sig` set the fields `finalize` would otherwise fill, and `finalize`
keeps them as they are. Each fails `verify()` with its own reason. No relay is needed. The story is
told in [`event_builder`](../../modules/event_builder/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/event-builder-tampering/event-builder-tampering.fava
```

Checked by `tools/cargow test -p fava-repl --test event_builder built_events_fail_verification_by_name`.
