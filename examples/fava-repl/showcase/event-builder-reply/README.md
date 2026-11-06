# event-builder-reply

A thread: Alice asks Bob and Carol, Bob replies, Carol answers Bob. `EventBuilder::reply` chooses
the kind and the NIP-10 tags; the client writes the words and signs. No relay is needed. The module
that gives the REPL the builder, with the Rust an app writes, is
[`fava_event_builder`](../../modules/fava_event_builder/README.md).

## How it works

`reply` finds the thread's root from the parent's `e` rows: the row marked `root`, else the one
marked `reply`, else the first unmarked one, else the parent is the root. A reply to the root has one
`e` row (`root`); a reply to anything else has the root row and a `reply` row for the parent. The
`p` rows are the parent's author, the root's author and every key the parent already notified, each
once, which is how Carol, tagged in Alice's first note, is still notified of Bob's reply.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-reply/event-builder-reply.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=replying_to_events_yields_nip10_tags`.
