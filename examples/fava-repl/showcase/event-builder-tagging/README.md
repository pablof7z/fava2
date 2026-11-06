# event-builder-tagging

Bob shares Alice's article and her note in one post. `tag_event` and `tag_pubkey` choose the rows
and skip the ones the draft already has; a row written by hand is kept as written. No relay is
needed. The story is told in [`event_builder`](../../modules/event_builder/README.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-tagging/event-builder-tagging.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:event_builder --test_arg=tagging_a_draft_adds_the_builders_rows`.
