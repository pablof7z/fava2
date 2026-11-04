# subscriptions-req-debounce

How long a relay holds a new subscription for others to join before it writes the REQ.
`Fava::new` uses 5 ms; `Fava::builder(..).req_debounce(seconds).build()` sets another, once, at
setup. The story is told in [`subscriptions`](../../modules/subscriptions/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/cargow test -p fava-repl --test subscriptions req_debounce_script_runs_against_the_ordinary_fixture
```
