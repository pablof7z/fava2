# feed-relay-cases

What each relay is doing for a feed, and how the feed copes when a relay misbehaves: one offline,
one that answers `CLOSED`, one that sends events oldest first, one that caps `limit`, and one that
reaches the end of its history. The story is told in [`feed`](../stories/feed.md).

## Run

The script needs the `feed` fixture profile: two ordinary relays, an offline address and three
scripted relays, passed with `--var relay`, `fallback`, `offline`, `closing`, `reversed` and
`capped`, plus `$cache`, a SQLite file. The test harness starts them. The script puts its events on
the relays with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=relays_script_runs_against_the_feed_fixture
```
