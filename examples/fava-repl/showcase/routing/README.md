# routing

A read with no relay named goes to the relays the routers choose: `fava-router-outbox`, whose relay
lists come from the indexer, then `fava-router-fallback`. The modules are
[`fava_router_outbox`](../../modules/fava_router_outbox/README.md), which also covers the app and
fallback routers.

## How it works

With no relay named, the read asks the routers. The outbox router looks the author's NIP-65 relay
list up on the indexer, in the session's cache; until it knows the list, the fallback router's
relays cover the author. The read opens on the fallback alone and grows to the author's write
relays when the list arrives; a route only grows. An author with no list anywhere stays on the
fallback.

## Run

The script reads the ordinary relay, an indexer holding relay lists and a fallback relay
(`$relay`, `$indexer`, `$fallback`), plus `$cache`, a SQLite file. The test harness starts the
relays and passes them with `--var`. The script puts its events on the relays with `nak event`, so
`nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_router_outbox_scripts --test_arg=routing_script_runs_against_the_ordinary_fixture
```
