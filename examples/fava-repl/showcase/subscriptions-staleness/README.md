# subscriptions-staleness

Recent relay checks: `.accepted_staleness(..)` on a subscription decides whether a relay checked
recently is asked again. The story is told in
[`subscriptions`](../../modules/subscriptions/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. The script puts its event on
the relay with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:subscriptions --test_arg=staleness_script_runs_against_the_ordinary_fixture
```
