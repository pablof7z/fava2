# feed-following

A signed-in user's "Following" feed: kind 1 notes from the people they follow. Following someone
adds their notes, unfollowing removes them. The story is told in
[`feed`](../../modules/feed/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. Run it through the harness:

```sh
tools/cargow test -p fava-repl --test feed following_script_runs_against_the_ordinary_fixture
```
