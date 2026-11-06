# event-builder-drafts

The composer saved what Alice had typed as JSON; reopening it restores the draft. Then the language
on a draft: by-value methods, tags, interpolation, continuation and finalizing. No relay is needed.
The story is told in [`event-builder`](../stories/event-builder.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/event-builder-drafts/event-builder-drafts.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_event_builder_scripts --test_arg=drafts_script_passes`.
