# subscriptions-staleness

Recent relay checks: `.accepted_staleness(..)` on a subscription decides whether a relay checked
recently is asked again. The story is told in
[`subscriptions`](../../modules/subscriptions/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. Run it through the harness:

```sh
tools/cargow test -p fava-repl --test subscriptions staleness_script_runs_against_the_ordinary_fixture
```
