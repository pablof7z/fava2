# feed-composition

Queries composed by hand: a mapping written as a Rust function named, not a closure. The story is
described by [`fava`](../../modules/fava/README.md#compose-queries).

## How it works

A subscription on kind-3 lists, mapped with `flat_map(public_keys)`, is a set of values: the keys
named by the newest list of each author (a replaceable event, so the newest is the only one kept).
Put in the `authors` field of another filter, the set is read by that filter's subscription, which
starts it with its own relay settings. When the set changes (a new list, another account logged in)
the outer filter changes and its events follow. Nesting repeats: the group script uses the set of
`d` values found from one subscription as the `#d` of the next.

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. It puts its events on the relay with `nak event`, so `nak` must be on
`PATH`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_feed_scripts --test_arg=composition_script_runs_against_the_ordinary_fixture
```
