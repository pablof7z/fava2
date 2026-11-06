# event-builder-comment

Comments under an article: `EventBuilder::reply` on anything but a kind 1 note makes a kind 1111
NIP-22 comment, with the root scope in uppercase tags and the parent in lowercase tags. No relay
is needed. The story is told in [`event_builder`](../../modules/event_builder/README.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-comment/event-builder-comment.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:event_builder --test_arg=replying_to_other_kinds_yields_nip22_comments`.
