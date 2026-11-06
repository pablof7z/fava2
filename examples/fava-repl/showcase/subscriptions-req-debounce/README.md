# subscriptions-req-debounce

How long a relay holds a new subscription for others to join before it writes the REQ.
`FavaRelayPools::builder(..)` uses 5 ms; `.req_debounce(seconds)` on it sets another, once, at
setup, in the pool `Fava::new` takes. The story is told in [`subscriptions`](../../modules/subscriptions/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:subscriptions --test_arg=req_debounce_script_runs_against_the_ordinary_fixture
```
