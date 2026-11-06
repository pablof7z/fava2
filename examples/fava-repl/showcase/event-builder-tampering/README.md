# event-builder-tampering

A client verifies every event it receives. The events a forger would send are built through the
builder: `id`, `pubkey` and `sig` set the fields `finalize` would otherwise fill, and `finalize`
keeps them as they are. Each fails `verify()` with its own reason. No relay is needed. The module
that gives the REPL the builder, with the Rust an app writes, is
[`fava_event_builder`](../../modules/fava_event_builder/README.md).

## How it works

An event's id is the hash of its author, time, kind, tags and content, and its signature covers the
id. `verify()` recomputes the id and checks it against the one carried (`Id` on a mismatch, as when
the text is changed under a kept id), then checks the signature against the author and id
(`Signature` for another key's signature), and reports a missing signature as `Unsigned`. The
builder's `id`, `pubkey` and `sig` setters make these events on purpose; `finalize` keeps what is
set and fills only what is not.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-tampering/event-builder-tampering.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=built_events_fail_verification_by_name`.
