# feed

A timeline shows one list of notes that come from several places: here relays, each read on its
own. `fava_feed::Feed` merges the subscriptions it is given into one list, newest first, each
event once, loads older events when the person reaches the end, and says where each relay stands.
`modules/feed` binds `fava_feed` (`Feed`); the crate's
[README](../../../../crates/fava-feed/README.md) describes the feed. The lines are
[`fava-repl`](../../README.md)'s language.

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/feed/scripts/feed.txt
FAVA_E2E_PROFILE=feed python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/feed/scripts/relays.txt
```

## Merge two relays

A feed takes subscription builders, the value `subscribe` returns before `.start()`. Each builder
is filters plus the relays chained on it; `limit` bounds what it reads at first:

```text
$on_a = [$env.FAVA_E2E_RELAY_URL]
$on_b = [$env.FAVA_E2E_FALLBACK_URL]
$filter = {"authors": [$author], "kinds": [1], "limit": 2}
$feed = Feed::new([$fava.subscribe($filter).only_on_relays($on_a), $fava.subscribe($filter).only_on_relays($on_b)])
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

## Where each relay stands

`$feed.relays` has a row per subscription and relay, in the order given: `subscription`, `relay`,
`head_answered`, `pages`, `cursor` and `status` (`not_connected`, `loading`, `ready`, `ended`,
`unpaged`, or `closed` with the relay's `message`). It wakes `wait!` as the rows change:

```text
wait!($feed.relays.2.status == "not_connected")   # the third relay is offline; the others fill the feed
assert_eq!($feed.relays.0.cursor, 1700000012)     # the next page starts at the oldest event relay A sent
$feed.load_older(1)
wait!($feed.relays.0.pages == 1)
```

`scripts/relays.txt` runs the `feed` fixture profile, which adds an unreachable relay and three
scripted relays that misbehave. It shows the feed filling while one relay is offline, a relay that
sends `CLOSED` (row `closed`, message `rate-limited: slow down`), a relay that sends events oldest
first (pages repeat, nothing is skipped), a relay that caps `limit` below the page, and a relay
reaching the end of its history (row `ended`, no cursor).

## See it

At a terminal a bound `Feed::new` line is a chip on the status bar, `≡ ↓N` for the events held;
`/show $feed` expands it to a card. The card lists the events newest first, each with the relays
it was seen on, and a row per relay under the list: its subscription, status, whether its first
request answered, the pages loaded and where the next page starts.

A note that arrives live does not move the card: the chip reads `≡ ↓N ↑M new`, the card counts
`↑M new` above the list, and `n` (`$feed.reveal()`) shows them. The list `$feed.events` is always
current; only the card holds arrivals back. The card's other keys: `l` runs `$feed.load_older(20)`
and `x` hides it. `$feed.seen_on($id)` reads the relays an event was seen on; the REPL collects
them with an `on_event_seen` it adds to each builder, which the feed runs on its heads and pages
alike. `seen_on` and `reveal` are the REPL's own and are not `fava-feed` calls.
[`fava-repl`](../../README.md) describes the widgets.
