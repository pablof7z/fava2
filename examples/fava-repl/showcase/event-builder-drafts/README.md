# event-builder-drafts

The composer saved what Alice had typed as JSON; reopening it restores the draft. Then the language
on a draft: by-value methods, tags, interpolation, continuation and finalizing. No relay is needed.
The story is told in [`event_builder`](../../modules/event_builder/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/event-builder-drafts/event-builder-drafts.fava
```

Checked by `tools/cargow test -p fava-repl --test event_builder drafts_script_passes`.
