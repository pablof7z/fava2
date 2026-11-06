# subscriptions-subscribe

Subscriptions with their relays chained on: backfill of an event another client published earlier,
live arrival, EOSE, relay admission, deletion, `close`, `stop` and `limit`. The module is
[`fava`](../../modules/fava/README.md#keep-a-subscription).

## How it works

A subscription reads the event cache and the relays chained on it. Backfill is what the cache
and each relay already hold, followed by that relay's EOSE (`heard.eose`); a live arrival comes
through the same path and joins the held events. `only_on_relays` also decides admission: an event
only counts if one of those relays accepted or returned it, so a subscription on relay B ignores an
event seen only on relay A. A NIP-09 deletion removes a held event. `close()` releases the relay
REQs, `stop()` ends delivery, and `limit` bounds the backfill only.

## Run

The script reads two relays (`$relay`, `$fallback`) and `$cache`, a SQLite file for the event
cache. The test harness starts the relays and passes them with `--var`. The script puts its events
on the relays with `nak event`, so `nak` must be on `PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_scripts --test_arg=subscribe_script_runs_against_the_ordinary_fixture
```
