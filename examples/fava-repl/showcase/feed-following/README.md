# feed-following

A signed-in user's "Following" feed: kind 1 notes from the people they follow. Following someone
adds their notes, unfollowing removes them. The story is told in
[`feed`](../stories/feed.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. The script puts its events
on the relay with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=following_script_runs_against_the_ordinary_fixture
```
