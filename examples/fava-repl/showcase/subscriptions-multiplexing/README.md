# subscriptions-multiplexing

Four subscriptions with different and overlapping filters open on one `$fava`. Each holds exactly
the events its filter matches, backfilled and live, and the relay holds three REQs for them, not
four. The story is told in [`subscriptions`](../../modules/subscriptions/README.md); the REQ frames
themselves are in [`relays-traffic-folding`](../relays-traffic-folding/).

## Run

The script reads `$relay`, the ordinary fixture's relay. The test harness starts the relay and
passes it with `--var`. The script puts its events on the relay with `nak event`, so `nak` must be
on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:subscriptions --test_arg=multiplexing_script_runs_against_the_ordinary_fixture
```
