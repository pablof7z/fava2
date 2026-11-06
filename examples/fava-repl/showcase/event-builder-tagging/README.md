# event-builder-tagging

Bob shares Alice's article and her note in one post. `tag_event` and `tag_pubkey` choose the rows
and skip the ones the draft already has; a row written by hand is kept as written. No relay is
needed. The module that gives the REPL the builder, with the Rust an app writes, is
[`fava_event_builder`](../../modules/fava_event_builder/README.md).

## How it works

`tag_event(&event)` appends up to three rows: `a` with the address (`kind:pubkey:d`) when the event
is replaceable or addressable, `e` with the id and author, and `p` with the author. A row is
skipped when the draft already has a row with the same name and first value, so tagging the same
event twice, or two events by one author, adds only what is missing. `tag`, `add_tags` and
`try_from` append rows as written, repeats included; that is why a `p` row written by hand, with
its relay hint, is kept.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-tagging/event-builder-tagging.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=tagging_a_draft_adds_the_builders_rows`.
