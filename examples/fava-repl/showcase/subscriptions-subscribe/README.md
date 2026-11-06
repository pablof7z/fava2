# subscriptions-subscribe

Subscriptions with their relays chained on: backfill of an event another client published earlier,
live arrival, EOSE, relay admission, deletion, `close`, `stop` and `limit`. The story is told in
[`subscriptions`](../../modules/subscriptions/README.md).

## Run

The script reads two relays (`$relay`, `$fallback`) and `$cache`, a SQLite file for the event
cache. The test harness starts the relays and passes them with `--var`. The script puts its events
on the relays with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:subscriptions --test_arg=subscribe_script_runs_against_the_ordinary_fixture
```
