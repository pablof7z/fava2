# feed-hashtags-reactive

The chain of [`feed-hashtags`](../feed-hashtags/) on the ordinary fixture's relay, so each change
is one the script makes: Alice follows Bob, whose interests list names bitcoin and art; she follows
Carol, whose list names art and nostr (art now ranks first with two follows and the nostr note joins
the feed); Bob republishes his list without bitcoin (bitcoin leaves the ranking and its note leaves
the feed); she unfollows Bob (art is listed once). How an app builds a feed is in the
[`fava_feed` module README](../../modules/fava_feed/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. It puts its events on the relay with `nak event`, so `nak` must be on
`PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=hashtags_script_runs_against_the_ordinary_fixture
tools/bazelw run //examples/fava-repl:with-relay -- ordinary -c /dev/null --var 'relay={relay}' \
  < examples/fava-repl/showcase/feed-hashtags-reactive/feed-hashtags-reactive.fava
```
