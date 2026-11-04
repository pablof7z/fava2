# event-builder-objects

Alice and Bob share one client. Alice posts a note that mentions Bob and carries a hashtag; Bob
posts his own. Each event is signed by the account its scope names. No relay is needed. The story
is told in [`event_builder`](../../modules/event_builder/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/event-builder-objects/event-builder-objects.fava
```

Checked by `tools/cargow test -p fava-repl --test event_builder signed_events_verify`.
