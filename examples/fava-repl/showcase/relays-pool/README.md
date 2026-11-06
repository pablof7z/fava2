# relays-pool

The relay pool's state: which relays it holds, and the REQs a relay has on the wire. The story is
told in [`relays`](../stories/relays.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_relay_scripts --test_arg=relays_script_runs_against_the_ordinary_fixture
```
