# feed-hashtags

The hashtags the people a person follows have subscribed to, and a feed of notes under them, all
live: a person's follows (kind 3), their NIP-51 interests lists (kind 10015, `t` rows), the hashtags
ranked by how many follows list each, and kind 1 notes under those hashtags. How an app builds a
feed is in the [`fava_feed` module README](../../modules/fava_feed/README.md).

## Run

Needs the public internet and a terminal. The script asks whose follows to show, offering pablof7z
(`fa984bd7…8f52`) and fiatjaf (`3bf0c63f…459d`, from `_@fiatjaf.com`); a number, a label or any
hex key answers, and `--var pubkey=<hex>` skips the question. It reads every list from
`wss://relay.primal.net`, `wss://relay.damus.io`, `wss://nos.lol` and, for outbox relay lists,
`wss://purplepag.es`:

```sh
tools/fava-repl examples/fava-repl/showcase/feed-hashtags/feed-hashtags.fava
```

```text
$follows = $fava.follows($pubkey)
$tags = $fava.subscribe({ kinds: 10015, authors: $follows }).flat_map(hashtags)
$tags_widget = TagMapWidget::new($tags)
$feed = Feed::new([$fava.subscribe({ kinds: 1, "#t": $tags, limit: 50 })])
/expand $tags_widget
/expand $feed
```

Nothing waits. The two cards open at once and fill as lists and notes arrive: the hashtag card
ranks each hashtag with a bar and how many follows list it, and the feed card lists the notes
newest first with each relay's paging state. You are left at the prompt with both live.

```text
  WAITING FOR EOSE   Hashtags  by how many follows list each                        170 hashtags
  #life                       ████████████████████  2 follows
  #photography                ████████████████████  2 follows
  #advertising                ██████████            1 follow
  … and 155 more
  FEED   Feed                                                                       267 events
  Events  newest first
  kind 1     8c593cc6…d00e4c83  1m ago   Is #monero proof of work? #pow #asknostr
```

`$follows` and `$tags` are queries, not started: each operation that reads one starts it.
`TagMapWidget::new($tags)` starts `$tags`, sorted by how many events name each hashtag, and with it
`$follows`; the feed starts them again for its `#t` field. The relay shares the REQs: the kind 3
and kind 10015 REQs each go on the wire once per relay, with two holders.

Each query is a field of the next, so a change in the follow list changes whose interests lists are
read, and a change in one of those lists changes the ranking and the feed's hashtags. Real relays
cannot be made to change on cue, so [`feed-hashtags-reactive`](../feed-hashtags-reactive/) runs the
same chain on the fixture relay with every change made by the script.

`/expand` is an instruction to the terminal: piped, the script stops there.
