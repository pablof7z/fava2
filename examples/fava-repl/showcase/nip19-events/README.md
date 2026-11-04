# nip19-events

Bob shares links to his profile, a note and an article: each is the NIP-19 text it should be and
decodes back to the fields it came from. No relay is needed. The story is told in
[`nip19`](../../modules/nip19/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/nip19-events/nip19-events.fava
```

Checked by `tools/cargow test -p fava-repl --test nip19 events_encode_to_the_references_they_should`.
