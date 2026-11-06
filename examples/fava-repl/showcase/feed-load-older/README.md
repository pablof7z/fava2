# feed-load-older

One feed over two relays, merged newest first, then older pages through `load_older`. The story is
described by [`fava_feed`](../../modules/fava_feed/README.md).

## How it works

The feed merges its subscriptions into one list, newest first, each event once. Relays send newest
first, so the last event a relay sent before its EOSE is the oldest it has shown. The boundary
(`$feed.boundary`) is the newest of those: the relay whose oldest event is the newest has the
least to show. `load_older(n)` asks only the relays at the boundary for up to `n` events older than
their oldest, so a relay with a deeper history is not skipped past by a shallower one. The page's
events join the list as they arrive, wherever their times put them, and the relay's position moves
to the oldest of them, which moves the boundary to the next relay.

## Run

The script reads two relays (`$relay`, `$fallback`) and `$cache`, a SQLite file for the event
cache. The test harness starts the relays and passes them with `--var`. The script puts its events
on the relays with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=feed_script_runs_against_the_ordinary_fixture
```
