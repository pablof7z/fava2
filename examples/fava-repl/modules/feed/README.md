# feed

A timeline shows one list of notes that come from several places: here relays, each read on its
own. `fava_feed::Feed` merges the subscriptions it is given into one list, newest first, each
event once, loads older events when the person reaches the end, and says where each relay stands.
`modules/feed` binds `fava_feed` (`Feed`); the crate's
[README](../../../../crates/fava-feed/README.md) describes the feed. The lines are
[`fava-repl`](../../README.md)'s language.

The scripts open the SQLite file `$cache` as their event cache and build their own `$fava` over it
(hence `-c /dev/null`: no init file), and get their relays from the launcher:

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
LAUNCH="python3 examples/crates/e2e-support/live/run-supervised.py --relay-bin $RELAY"
$LAUNCH --profile ordinary -- tools/cargow run -p fava-repl -- -c /dev/null \
  --var relay={relay} --var fallback={fallback} --var cache=/tmp/feed.db \
  < examples/fava-repl/showcase/feed-load-older/feed-load-older.fava
$LAUNCH --profile ordinary -- tools/cargow run -p fava-repl -- -c /dev/null \
  --var relay={relay} --var cache=/tmp/following.db \
  < examples/fava-repl/showcase/feed-following/feed-following.fava
$LAUNCH --profile ordinary -- tools/cargow run -p fava-repl -- -c /dev/null \
  --var relay={relay} \
  < examples/fava-repl/showcase/feed-composition/feed-composition.fava
$LAUNCH --profile feed -- tools/cargow run -p fava-repl -- -c /dev/null \
  --var relay={relay} --var fallback={fallback} --var offline={offline} --var closing={closing} \
  --var reversed={reversed} --var capped={capped} --var cache=/tmp/relays.db \
  < examples/fava-repl/showcase/feed-relay-cases/feed-relay-cases.fava
```

## Merge two relays

A feed takes subscription builders, the value `subscribe` returns before `.start()`. Each builder
is filters plus the relays chained on it; `limit` bounds what it reads at first:

```text
$on_a = [$relay]
$on_b = [$fallback]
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

A live arrival joins the head of the list. [`feed-load-older`](../../showcase/feed-load-older/) runs this against the fixture's two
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

[`feed-relay-cases`](../../showcase/feed-relay-cases/) runs the `feed` fixture profile, which adds an unreachable relay and three
scripted relays that misbehave. It shows the feed filling while one relay is offline, a relay that
sends `CLOSED` (row `closed`, message `rate-limited: slow down`), a relay that sends events oldest
first (pages repeat, nothing is skipped), a relay that caps `limit` below the page, and a relay
reaching the end of its history (row `ended`, no cursor).

## Notes from the people you follow

A signed-in user's "Following" feed: kind 1 notes from the people the user follows, which follows
changes as the user follows and unfollows. [`feed-following`](../../showcase/feed-following/) runs these lines against the
ordinary fixture's relay; for your own relays, install an `AppRouter` for them in your init file (the shipped
one does) so the contact list and the notes are asked there. Bob and Carol each have a note on `$relay`, and
Alice signs in with her nsec:

```text
$alice_signer = LocalSigner::try_from("nsec1…")
$alice = $alice_signer.public_key()
$fava.log_in($alice_signer)
```

`follows` is a query: the keys the logged-in key's newest contact list names. A `Filter` field takes
a query, and the subscription that reads the filter starts it with its own relay settings, so the
feed's authors are that set. `.start()` reads the set itself (`.live`). Alice's first list follows
Bob; `$fava.current_pubkey()` is live, so logging in as someone else changes whose list it reads:

```text
$first_list = FollowList::new().follow($bob).created_at(1700000001).finalize($alice_signer)
$first_published = $fava.publish($first_list).only_on_relays([$relay]).start()
$following = follows($fava, $fava.current_pubkey()).start()
wait!($following.live == [$bob])
$notes = { kinds: 1, authors: follows($fava, $fava.current_pubkey()) }
$feed = Feed::new([$fava.subscribe($notes).only_on_relays([$relay])])
wait!($feed.events == [$bob_note])
```

Following Carol is a new contact list that keeps the rows of the one it replaces, so an edit starts
from the list the cache holds. Her note joins the feed:

```text
$current = $fava.query({ kinds: 3, authors: $alice }).get()
$with_carol = FollowList::from($current.0).follow($carol).created_at(1700000002).finalize($alice_signer)
$with_carol_published = $fava.publish($with_carol).only_on_relays([$relay]).start()
wait!($feed.event_count == 2)
assert_eq!($feed.events.0.id, $carol_note.id)
```

Unfollowing Bob removes his note; logging out follows nobody and empties the feed:

```text
$without_bob = FollowList::from($current.0).unfollow($bob).created_at(1700000003).finalize($alice_signer)
$without_bob_published = $fava.publish($without_bob).only_on_relays([$relay]).start()
wait!($feed.events == [$carol_note])
$fava.log_out()
wait!($feed.event_count == 0)
```

`.skip_cache()` on a `subscribe(..)` line reads nothing stored: the subscription hears its relays
and what arrives afterwards (`$fava.subscribe($notes).skip_cache().only_on_relays([$relay]).start()`).

## Compose the queries yourself

`follows` is a subscription of kind-3 lists with a mapping on it. Write the mapping by naming a Rust
function, not a closure: `flat_map(public_keys)` turns each list's `p` rows into the set, and
the set goes into any filter field of its type. [`feed-composition`](../../showcase/feed-composition/) runs these lines:

```text
$lists = $fava.subscribe({ kinds: 3, authors: $fava.current_pubkey() })
$following = $lists.flat_map(public_keys)
$notes = $fava.subscribe({ kinds: 1, authors: $following }).only_on_relays([$relay]).start()
```

`public_keys` gives keys (`authors`, `#p`), `event_ids` event ids (`ids`, `#e`), `identifier` the
`d` value (`#d`), `ids` the events' own ids, `authors` their authors, and `followed_keys` is
`fava_follows`' reading of a contact list. `.sorted(By::Count)` (or `By::Newest`, `By::Oldest`)
before `.start()` reads the values as a list in that order, each entry
`{ value, events, newest, oldest }`: `$fava.subscribe({ kinds: 6 }).flat_map(event_ids).sorted(By::Count).start()`
lists the most reposted notes first. A started query's `.set` is its values alone, which a filter
field takes where the ordered list does not: `{ kinds: 1, ids: $reposted.set }` reads those notes.
A query nests in another: the groups whose administrators (kind 39001 `p` rows) the user
follows, read through their `d` rows as kind 39000 metadata:

```text
$admins = $fava.subscribe({ kinds: 39001, "#p": follows($fava, $fava.current_pubkey()) }).only_on_relays([$relay])
$group_ids = $admins.flat_map(identifier)
$groups = $fava.subscribe({ kinds: 39000, "#d": $group_ids }).only_on_relays([$relay]).start()
```

Following another administrator adds that group to `$groups`. `.start()` on `$following` or
`$group_ids` reads the set itself (`.live`).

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
