# feed-lists

A filter field takes a list of parts: a live value (`$fava.current_pubkey()`), a fixed one and a
query mix in one list, and the field is their union. `.without(..)` and `.intersect(..)` take the
same lists. The story is told in [`feed`](../stories/feed.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. It puts its events on the relay with `nak event`, so `nak` must be on
`PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=lists_script_runs_against_the_ordinary_fixture
```
