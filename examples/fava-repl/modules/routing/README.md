# routing

An app that reads without naming relays lets routers choose them: fava-router-outbox sends an
author's read to the write relays of the author's NIP-65 list, found on an indexer, and
fava-router-fallback covers authors meanwhile. `modules/routing` binds the three routers
(`AppRouter`, `OutboxRouter`, `FallbackRouter`). A session installs the ones its settings
name, and defines each as a variable: `$app_router`, `$outbox_router`, `$fallback_router`. With
no setting it installs none.

```text
fava-repl --routers app,outbox                     # $app_router and $outbox_router, both empty
fava-repl --app-router-relay wss://a --app-router-relay wss://b   # $app_router with two relays
fava-repl --routers fallback --outbox-router-relay wss://i
# $outbox_router holds the indexer wss://i and $fallback_router holds none;
# $fallback_router.add("wss://f") gives it a relay later
```

`--routers` takes app, outbox and fallback, comma-separated. `--<router>-router-relay <url>`
(repeatable) installs that router too and gives it the relay (for the outbox router, an indexer).
The config file does the same with a `[routers.<router>]` table and `relays`, and a script with
`setup!({ routers: { outbox: { relays: ["wss://i"] }, fallback: {} } })` ([settings](../../README.md#settings)).
The routers always run in the order app, outbox, fallback, whatever the order they are given in,
because the fallback covers what the earlier ones leave.

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile ordinary --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- --var relay={relay} --var indexer={indexer} \
  --var fallback={fallback} --var cache=/tmp/routing.db \
  < examples/fava-repl/modules/routing/scripts/routing.txt
```

The launcher gives `$relay` (an ordinary relay), `$indexer` (where relay lists are looked up) and
`$fallback` (the fallback router's relay). The script's first statement installs all three
routers, empty, and keeps the event cache in `$cache`.

## Give the routers relays

```text
$outbox_router.add($indexer)
$fallback_router.add($fallback)
$outbox_router.relays()
# ["<indexer>"]
```

Open reads gain what is added.

## Read with no relay named

fava-router-outbox looks the author's list up on the indexer and fava-router-fallback covers the
author meanwhile, so the read opens on the fallback alone and then grows to the author's write
relay; reads only grow. `requests()` is the relay demand:

```text
$first = $fava.subscribe({ authors: $ordinary, kinds: 1 }).start()
$first.requests().count
# 1
wait!($first.requests().count == 2)
wait!($first.event_count == 1)
assert_eq!(occurrences($ordinary_note.id), [$relay])
```

An author with no relay list anywhere is covered by the fallback alone. The script puts its notes
and the relay list on the relays with `fixture::seed`, through a client that shares no cache with
the session, because fava-router-outbox reads relay lists from the session's cache.

Until fava-router-outbox has an indexer, an author it knows no list for stays unresolved, so a
routed publication never finishes routing; `publication_progress` gives it one.

`fava_router_app::AppRouter::new([...])` builds an `AppRouter` value. A `Fava` installs its routers
once, so the session cannot install another; the REPL installs the routers named on its command
line at startup, in the order app, outbox, fallback, and the app router puts its relays in every
read and publication.

## Change the relays at run time

`$app_router`, `$outbox_router` and `$fallback_router` are the installed routers, defined at startup
(only the installed ones). `$fava.router("AppRouter")`, `$fava.router("OutboxRouter")` and
`$fava.router("FallbackRouter")` give the same handles, as `fava.router::<AppRouter>()` does in
Rust (the language has no bare type name, so the type is text; a router that is not installed, or
any other name, is the line's error). Each has the same four methods, and the changes reach reads
already open when they add a relay; a removal affects only later reads, because a route only grows:

```text
$app_router.add("wss://a.example")
$app_router.set(["wss://b.example", "wss://c.example"])
$app_router.remove("wss://b.example")
$app_router.relays()
# ["wss://c.example"]
$outbox_router.set_author_max_write_relays(2)
```

## The Rust behind it

The session installs the routers once, when its `Fava` is built, and keeps no handle;
`$fava.router(..)` asks `Fava::router::<R>()` for the installed one; for all three routers:

```rust
fava.routing().install(
    Routers::new()
        .with(AppRouter::new(app_relays))      // the app router's relays, empty by default
        .with(OutboxRouter::new(&fava))        // then .add(relay) per indexer
        .with(FallbackRouter::new()),          // then .add(relay) per relay
);
```
