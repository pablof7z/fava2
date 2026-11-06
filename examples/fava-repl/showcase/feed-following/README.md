# feed-following

A signed-in user's "Following" feed: kind 1 notes from the people they follow. Following someone
adds their notes, unfollowing removes them. The modules are
[`fava_feed`](../../modules/fava_feed/README.md) for the feed and
[`fava_follows`](../../modules/fava_follows/README.md) for the list.

## How it works

`$fava.follows($fava.current_pubkey())` is a query: the kind-3 contact lists of the logged-in key,
mapped to the keys they name. The feed's `authors` field holds it, so the feed's subscription
follows it. Following someone publishes a new list that keeps the old rows (`FollowList::from` the
list the cache holds). The new list replaces the old one in the cache, the set changes, the filter
changes, and the feed gains the person's notes. Unfollowing removes them; a removal does not pull in
an older event. Logging out leaves no key, so the set is empty and the feed empties.

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. The script puts its events
on the relay with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=following_script_runs_against_the_ordinary_fixture
```
