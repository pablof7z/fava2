# event-builder-comment

Comments under an article: `EventBuilder::reply` on anything but a kind 1 note makes a kind 1111
NIP-22 comment, with the root scope in uppercase tags and the parent in lowercase tags. No relay
is needed. The story is told in [`event_builder`](../../modules/event_builder/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/event-builder-comment/event-builder-comment.fava
```

Checked by `tools/cargow test -p fava-repl --test event_builder replying_to_other_kinds_yields_nip22_comments`.
