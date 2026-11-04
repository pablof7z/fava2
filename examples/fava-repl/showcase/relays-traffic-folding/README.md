# relays-traffic-folding

Incremental backfill and REQ consolidation, watched in the live traffic widget. The script stores
notes about two targets, then reads them in steps so the widget shows which REQs the relay was
sent. The story is told in [`relays`](../../modules/relays/README.md).

## Run

The script reads `$relay`, an existing relay URL. Start any relay (for example
`ws://127.0.0.1:7777`) and run it at a terminal, as the init file or as the session's input. The
script stores its notes with `nak event`, so `nak` must be on `PATH`:

```sh
cargo run -p fava-repl -- -c ./examples/fava-repl/showcase/relays-traffic-folding/relays-traffic-folding.fava --var relay=ws://127.0.0.1:7777
```

The terminal test drives it against the ordinary fixture's relay:

```sh
tools/cargow test -p fava-repl --test relays_terminal traffic_is_a_live_widget_with_complete_navigable_history
```
