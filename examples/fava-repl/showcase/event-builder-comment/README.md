# event-builder-comment

Comments under an article: `EventBuilder::reply` on anything but a kind 1 note makes a kind 1111
NIP-22 comment, with the root scope in uppercase tags and the parent in lowercase tags. No relay
is needed. The module that gives the REPL the builder, with the Rust an app writes, is
[`fava_event_builder`](../../modules/fava_event_builder/README.md).

## How it works

`EventBuilder::reply(&parent)` reads the parent's kind. For a kind 1 note it writes NIP-10 rows;
for anything else NIP-10 forbids it, so it writes NIP-22: the thread's root in uppercase rows
(`A`/`E`, `K`, `P`) and the direct parent in lowercase rows (`a`/`e`, `k`, `p`). An article's root is
its address (`kind:pubkey:d`); a reply to a comment keeps the article as root and names the comment
as the parent.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-comment/event-builder-comment.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=replying_to_other_kinds_yields_nip22_comments`.
