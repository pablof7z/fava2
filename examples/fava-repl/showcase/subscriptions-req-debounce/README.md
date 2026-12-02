# subscriptions-req-debounce

How long a relay holds a new subscription for others to join before it writes the REQ.
`FavaRelayPools::builder(..)` uses 5 ms; `.req_debounce(seconds)` on it sets another, once, at
setup, in the pool `Fava::builder` takes. The module is
[`fava`](../../modules/fava/README.md#many-subscriptions-few-reqs).

## How it works

A relay does not write a REQ the moment a subscription asks. It waits the debounce for others to
arrive, groups the compatible ones, then writes. The wait starts at the first new subscription. A
long wait (the script uses 5 seconds) keeps `heard.eose` empty until it ends, which makes the wait
visible; `0` writes at once.

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_scripts --test_arg=req_debounce_script_runs_against_the_ordinary_fixture
```
