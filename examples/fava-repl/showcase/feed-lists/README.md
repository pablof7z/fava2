# feed-lists

A filter field takes a list of parts: a live value (`$fava.current_pubkey()`), a fixed one and a
query mix in one list, and the field is their union. `.without(..)` and `.intersect(..)` take the
same lists. The module is [`fava`](../../modules/fava/README.md#compose-queries).

## How it works

A filter field is a set built from parts. A fixed value, a `Live` and a query each contribute a set,
and the field is their union; `a.without(b)` removes `b`'s set from `a`'s and `a.intersect(b)` keeps
the common values. Where several inputs that can change meet, the read waits until every query
under it has read the same state: after an account switch, `follows.without(mutes)` stays on the
old account's set until both of the new account's lists are read, then moves once. It never
combines one account's follows with the other's mutes.

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. It puts its events on the relay with `nak event`, so `nak` must be on
`PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=lists_script_runs_against_the_ordinary_fixture
```
