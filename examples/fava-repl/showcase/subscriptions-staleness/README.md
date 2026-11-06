# subscriptions-staleness

Recent relay checks: `.accepted_staleness(..)` on a subscription decides whether a relay checked
recently is asked again. The module is
[`fava`](../../modules/fava/README.md#skip-relays-checked-recently).

## How it works

When a REQ receives EOSE and is then released, fava records that the relay was checked at that time
for each replaceable `relay:kind:author`. A later subscription that accepts a check that old asks
the relay only for the authors not checked there; a relay with nothing left to ask is listed in
`heard.skipped` and the events come from the cache. Without `.accepted_staleness(..)` the relay is
always asked. A filter that names anything but replaceable or addressable kinds and authors is sent
whole.

## Run

The script reads `$relay`, the ordinary fixture's relay, and `$cache`, a SQLite file for the event
cache. The test harness starts the relay and passes both with `--var`. The script puts its event on
the relay with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_scripts --test_arg=staleness_script_runs_against_the_ordinary_fixture
```
