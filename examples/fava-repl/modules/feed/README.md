# feed

A timeline shows one list of notes that come from several places: here two relays, each read on
its own. `fava_feed::Feed` merges them into one list, newest first, each event once, and loads
older events when the person reaches the end. `modules/feed` binds `fava_feed` (`Source`, `Feed`);
the crate's [README](../../../../crates/fava-feed/README.md) describes the feed. The lines are
[`fava-repl`](../../README.md)'s language.

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/feed/scripts/feed.txt
```

## Merge two relays

Each source is a scope plus filters; `limit` bounds what a source reads at first:

```text
$filter = {"authors": [$author], "kinds": [1], "limit": 2}
$feed = Feed::new([Source::new($fava.scoped($on_a), $filter), Source::new($fava.scoped($on_b), $filter)])
wait!($feed.event_count == 4)         # the two newest of relay A and the two newest of relay B
assert_eq!($feed.events.0.id, $b15.id)
```

## Load older

`load_older(1)` asks each relay for one event older than the oldest the feed shows from that
relay, so relay A continues below its second note and relay B below its own:

```text
$feed.load_older(1)
wait!($feed.event_count == 6)
assert_eq!($feed.events.4.id, $b11.id)
```

A live arrival joins the head of the list. `scripts/feed.txt` runs this against the fixture's two
relays.

## See it

At a terminal a bound `Feed::new` line is a chip on the status bar, `≡ ↓N` for the events held;
`/show $feed` expands it to a card of the events newest first. On the card `l` runs
`$feed.load_older(20)` and `x` hides it. [`fava-repl`](../../README.md) describes the widgets.
