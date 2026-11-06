# event-builder-drafts

The composer saved what Alice had typed as JSON; reopening it restores the draft. Then the language
on a draft: by-value methods, tags, interpolation, continuation and finalizing. No relay is needed.
The module that gives the REPL the builder, with the Rust an app writes, is
[`fava_event_builder`](../../modules/fava_event_builder/README.md).

## How it works

A draft is plain data: an optional kind, content, tags and creation time, and optionally an id,
author and signature. `EventBuilder::try_from` rebuilds one from its JSON, and the REPL prints a
draft the same way. Each method returns a changed draft (the REPL clones the variable's value, so
the old binding is untouched). `finalize` is what makes it an event: it fails with `MissingKind` if
no kind was set, and fills the author, the time and the id from the completed fields.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-drafts/event-builder-drafts.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=drafts_script_passes`.
