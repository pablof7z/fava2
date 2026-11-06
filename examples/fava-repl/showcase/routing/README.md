# routing

A read with no relay named goes to the relays the routers choose: `fava-router-outbox`, whose relay
lists come from the indexer, then `fava-router-fallback`. The story is told in
[`routing`](../stories/routing.md).

## Run

The script reads the ordinary relay, an indexer holding relay lists and a fallback relay
(`$relay`, `$indexer`, `$fallback`), plus `$cache`, a SQLite file. The test harness starts the
relays and passes them with `--var`. The script puts its events on the relays with `nak event`, so
`nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_router_outbox_scripts --test_arg=routing_script_runs_against_the_ordinary_fixture
```
