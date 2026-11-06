# event-builder-objects

Alice and Bob share one client. Alice posts a note that mentions Bob and carries a hashtag; Bob
posts his own. Each event is signed by the account its scope names. No relay is needed. The story
is told in [`event-builder`](../stories/event-builder.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-objects/event-builder-objects.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=signed_events_verify`.
