# feed-load-older

One feed over two relays, merged newest first, then older pages through `load_older`. The story is
told in [`feed`](../../modules/feed/README.md).

## Run

The script reads two relays (`$relay`, `$fallback`) and `$cache`, a SQLite file for the event
cache. The test harness starts the relays and passes them with `--var`. The script puts its events
on the relays with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:feed --test_arg=feed_script_runs_against_the_ordinary_fixture
```
