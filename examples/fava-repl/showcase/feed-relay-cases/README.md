# feed-relay-cases

What each relay is doing for a feed, and how the feed copes when a relay misbehaves: one offline,
one that answers `CLOSED`, one that sends events oldest first, one that caps `limit`, and one that
reaches the end of its history. The module is [`fava_feed`](../../modules/fava_feed/README.md).

## How it works

The feed keeps a row per subscription and relay with a status, and every misbehaviour lands in one.
`load_older` asks only the relays at the boundary (`$feed.boundary`), the newest of the relays'
oldest events, so one call pages one relay here. An unreachable relay is `not_connected`, never at
the boundary, and the others fill the feed. A relay that answers `CLOSED`
is `closed` with its message, and the next `load_older` asks it again. A relay that sends events
oldest first is paged from the `created_at` of the last event before EOSE, so a page can repeat; a
page that repeats is asked once more one second lower, and when that returns nothing the relay is
`ended`. A relay that caps `limit` below the page is the same case. A request that asks several
filters at once is `unpaged`, because its last frame says nothing about the others.

## Run

The script needs the `feed` fixture profile: two ordinary relays, an offline address and three
scripted relays, passed with `--var relay`, `fallback`, `offline`, `closing`, `reversed` and
`capped`, plus `$cache`, a SQLite file. The test harness starts them. The script puts its events on
the relays with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=relays_script_runs_against_the_feed_fixture
```
