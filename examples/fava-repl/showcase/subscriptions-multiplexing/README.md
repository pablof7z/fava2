# subscriptions-multiplexing

Four subscriptions with different and overlapping filters open on one `$fava`. Each holds exactly
the events its filter matches, backfilled and live, and the relay holds three REQs for them, not
four. The module is [`fava`](../../modules/fava/README.md#many-subscriptions-few-reqs); the REQ
frames themselves are in [`relays-traffic-folding`](../relays-traffic-folding/).

## How it works

A relay waits a few milliseconds after the first new subscription for others to join before it
writes a REQ. Subscriptions whose filters an open or pending REQ already covers become holders of it
instead of getting their own, and each subscription still keeps only the events its own filter
matches. Four subscriptions with overlapping filters therefore need three REQs. A late arrival
reaches every subscription its filter matches.

## Run

The script reads `$relay`, the ordinary fixture's relay. The test harness starts the relay and
passes it with `--var`. The script puts its events on the relay with `nak event`, so `nak` must be
on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_scripts --test_arg=multiplexing_script_runs_against_the_ordinary_fixture
```
