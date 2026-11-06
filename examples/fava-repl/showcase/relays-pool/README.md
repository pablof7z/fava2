# relays-pool

The relay pool's state: which relays it holds, and the REQs a relay has on the wire. The story is
described by [`fava_relay`](../../modules/fava_relay/README.md).

## How it works

`FavaRelayPools` is a registry with one `Relay` per URL, created by the first use of that URL and
never removed. Reading `relays()` creates and connects nothing. A relay keeps the REQs it has on the
wire; a subscription whose filters an open REQ covers becomes another holder of it, so the REQ has
two holders and only one is written. A REQ is closed (its `CLOSE` written) when its last holder is
dropped.

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_relay_scripts --test_arg=relays_script_runs_against_the_ordinary_fixture
```
