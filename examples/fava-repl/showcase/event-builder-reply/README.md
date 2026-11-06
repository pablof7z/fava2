# event-builder-reply

A thread: Alice asks Bob and Carol, Bob replies, Carol answers Bob. `EventBuilder::reply` chooses
the kind and the NIP-10 tags; the client writes the words and signs. No relay is needed. The story
is told in [`event-builder`](../stories/event-builder.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-reply/event-builder-reply.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=replying_to_events_yields_nip10_tags`.
