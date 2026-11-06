# feed-hashtags

The hashtags the people a person follows have subscribed to, and a feed of notes under them, all
live: a person's follows (kind 3), their NIP-51 interests lists (kind 10015, `t` rows), the hashtags
ranked by how many follows list each, and kind 1 notes under those hashtags. How an app builds a
feed is in the [`fava_feed` module README](../../modules/fava_feed/README.md).

## Run

Needs the public internet. The script asks whose follows to show, offering pablof7z
(`fa984bd7…8f52`) and fiatjaf (`3bf0c63f…459d`, from `_@fiatjaf.com`); a number, a label or any
hex key answers, and `--var pubkey=<hex>` skips the question. It reads every list from
`wss://relay.primal.net`, `wss://relay.damus.io`, `wss://nos.lol` and, for outbox relay lists,
`wss://purplepag.es`:

```sh
tools/fava-repl examples/fava-repl/showcase/feed-hashtags/feed-hashtags.fava
```

At a terminal the statements run as if typed and leave you at the prompt, where `$follows.live`,
`$tags.live` and `$feed.events` keep changing as lists arrive. Each step waits only until its first
values arrive (`wait!(... != 0)`); the counts it prints are what had arrived by then. The chain:

```text
$follows = $fava.follows($pubkey).start()
$interests = $fava.subscribe({ kinds: 10015, authors: $fava.follows($pubkey) })
$tags = $interests.flat_map(hashtags).sorted(By::Count).start()
$feed = Feed::new([$fava.subscribe({ kinds: 1, "#t": $tags.set, limit: 50 })])
```

Each query is a field of the next, so a change in the follow list changes whose interests lists are
read, and a change in one of those lists changes the feed's hashtags. Real relays cannot be made to
change on cue, so [`feed-hashtags-reactive`](../feed-hashtags-reactive/) runs the same chain on the
fixture relay with every change made by the script.
