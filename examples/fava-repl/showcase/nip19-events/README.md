# nip19-events

Bob shares links to his profile, a note and an article: each is the NIP-19 text it should be and
decodes back to the fields it came from. No relay is needed. The story is told in
[`nip19`](../stories/nip19.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/nip19-events/nip19-events.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_nip19_scripts --test_arg=events_encode_to_the_references_they_should`.
