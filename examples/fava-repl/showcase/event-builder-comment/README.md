# event-builder-comment

Comments under an article: `EventBuilder::reply` on anything but a kind 1 note makes a kind 1111
NIP-22 comment, with the root scope in uppercase tags and the parent in lowercase tags. No relay
is needed. The story is told in [`event-builder`](../stories/event-builder.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-comment/event-builder-comment.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=replying_to_other_kinds_yields_nip22_comments`.
