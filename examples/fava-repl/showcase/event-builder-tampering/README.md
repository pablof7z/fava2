# event-builder-tampering

A client verifies every event it receives. The events a forger would send are built through the
builder: `id`, `pubkey` and `sig` set the fields `finalize` would otherwise fill, and `finalize`
keeps them as they are. Each fails `verify()` with its own reason. No relay is needed. The story is
told in [`event-builder`](../stories/event-builder.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-tampering/event-builder-tampering.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=built_events_fail_verification_by_name`.
