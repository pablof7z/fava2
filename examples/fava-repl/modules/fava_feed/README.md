# fava_feed

REPL binding of [`fava-feed`](../../../../crates/fava-feed/README.md): `Feed`, one list of notes
merged from several subscriptions, newest first, each event once, with older pages on demand and
each relay's paging state. The REPL adds a card for a bound `Feed` and one method the Rust feed does
not have, `$feed.reveal()`, which shows the events the card held back. Scripts that use it:
[`feed-load-older`](../../showcase/feed-load-older/),
[`feed-relay-cases`](../../showcase/feed-relay-cases/) and
[`feed-following`](../../showcase/feed-following/).

## Merge two relays

A feed takes unstarted subscription builders, the value `subscribe` returns before `.start()`. Each
builder carries its own filters and relays; `limit` bounds what it reads first. The feed starts the
builders itself.

```text
$filter = {"authors": [$author], "kinds": [1], "limit": 2}
$feed = Feed::new([$fava.subscribe($filter).only_on_relays([$relay]), $fava.subscribe($filter).only_on_relays([$fallback])])
wait!($feed.event_count == 4)         # the two newest of relay A and the two newest of relay B
```

```rust,ignore
use fava::{Fava, Filter};
use fava_feed::Feed;

let notes = Filter::new().kinds(KIND_TEXT_NOTE).authors(author).limit(20);
let feed = Feed::new([
    fava.subscribe(&notes).only_on_relays([relay_a]),
    fava.subscribe(&notes).only_on_relays([relay_b]),
]);
let events = feed.events();            // Live<Vec<Arc<Event>>>: render this
let relays = feed.relays();            // Live<Vec<RelayPaging>>: where each relay stands
```

## Load older

`load_older(count)` asks each relay for up to `count` events older than the oldest that relay sent
before its EOSE. Each relay has its own position, so a relay with a deeper history is not skipped
past by a shallower one. A live arrival joins the head of the list.

```text
$feed.load_older(1)
wait!($feed.event_count == 6)
```

```rust,ignore
feed.load_older(20);                   // "load more": up to 20 older events per relay
```

## Where each relay stands

`$feed.relays` has a row per subscription and relay, in the order given: `subscription`, `relay`,
`head_answered`, `pages`, `cursor` and `status` (`not_connected`, `loading`, `ready`, `ended`,
`unpaged`, or `closed` with the relay's `message`). It wakes `wait!` as the rows change.
[`feed-relay-cases`](../../showcase/feed-relay-cases/) runs it against relays that misbehave: one
offline, one answering `CLOSED`, one sending events oldest first, one capping `limit`, and one
reaching the end of its history.

```text
wait!($feed.relays.2.status == "not_connected")   # the third relay is offline; the others fill the feed
assert_eq!($feed.relays.0.cursor, 1700000012)     # the next page starts at the oldest event relay A sent
$feed.load_older(1)
wait!($feed.relays.0.pages == 1)
```

```rust,ignore
for row in feed.relays().snapshot().iter() {
    println!("{} {:?} cursor {:?}", row.relay, row.status, row.cursor);   // RelayPaging
}
```

## Notes from the people you follow

A signed-in user's "Following" feed is a feed whose `authors` is a query
([`fava_follows`](../fava_follows/)). The subscription that reads the filter starts the query with
its own relay settings, so following someone adds their notes and unfollowing removes them.

```text
$notes = { kinds: 1, authors: $fava.follows($fava.current_pubkey()) }
$feed = Feed::new([$fava.subscribe($notes).only_on_relays([$relay])])
wait!($feed.events == [$bob_note])
$fava.log_out()
wait!($feed.event_count == 0)
```

```rust,ignore
let following = Feed::new([fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(fava.follows(fava.current_pubkey())))
    .only_on_relays([relay])]);
```

`.skip_cache()` on a `subscribe(..)` reads nothing stored: the subscription hears its relays and
what arrives afterwards.

## The card

At a terminal a bound `Feed::new` line is a chip on the status bar, `≡ ↓N` for the events held;
`/expand $feed` expands it to a card. The card lists the events newest first and a row per relay under
the list: its subscription, status, whether its first request answered, the pages loaded and where
the next page starts.

A note that arrives live does not move the card: the chip reads `≡ ↓N ↑M new`, the card counts
`↑M new` above the list, and `n` (`$feed.reveal()`) shows them. `$feed.events` is always current;
only the card holds arrivals back. The card's other keys: `l` runs `$feed.load_older(20)` and `x`
hides it. [`feed_card.rs`](feed_card.rs) draws it; [`held.rs`](held.rs) remembers which events the card holds back as new.
[`fava-repl`'s README](../../README.md#live-widgets) describes the widgets.
