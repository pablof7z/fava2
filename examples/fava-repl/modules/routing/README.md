# routing

An app that reads without naming relays lets routers choose them: fava-router-outbox sends an
author's read to the write relays of the author's NIP-65 list, found on an indexer, and
fava-router-fallback covers authors meanwhile. `modules/routing` binds both routers and
`AppRouter`, which every session installs, the last two empty, when it starts: `$fava.router("OutboxRouter")` and
`$fava.router("FallbackRouter")` give their handles.

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/routing/scripts/routing.txt
```

The launcher gives `$env.FAVA_E2E_RELAY_URL` (an ordinary relay), `_INDEXER_URL` (where relay
lists are looked up) and `_FALLBACK_URL` (the fallback router's relay).

## Give the routers relays

```text
$fava.router("OutboxRouter").add($env.FAVA_E2E_INDEXER_URL)
$fava.router("FallbackRouter").add($env.FAVA_E2E_FALLBACK_URL)
$fava.router("OutboxRouter").relays()
# ["<indexer>"]
```

Open reads gain what is added.

## Read with no relay named

fava-router-outbox looks the author's list up on the indexer and fava-router-fallback covers the
author meanwhile, so the read opens on the fallback alone and then grows to the author's write
relay; reads only grow. `requests()` is the relay demand:

```text
$first = $fava.subscribe({"authors": [$ordinary], "kinds": [1]}).start()
$first.requests().count
# 1
wait!($first.requests().count == 2)
wait!($first.event_count == 1)
assert_eq!(occurrences($ordinary_note.id), [$env.FAVA_E2E_RELAY_URL])
```

An author with no relay list anywhere is covered by the fallback alone. The script puts its notes
and the relay list on the relays with `fixture::seed`, through a client that shares no cache with
the session, because fava-router-outbox reads relay lists from the session's cache.

Until fava-router-outbox has an indexer, an author it knows no list for stays unresolved, so a
routed publication never finishes routing; `publication_progress` gives it one.

`fava_router_app::AppRouter::new([...])` builds an `AppRouter` value. A `Fava` installs its routers
once, so the session cannot install another; the REPL installs one at startup over its `--relay
<url>` list (none by default), ahead of the outbox and the fallback, and puts that router's relays
in every read and publication.

## Change the relays at run time

`$fava.router("AppRouter")`, `$fava.router("OutboxRouter")` and `$fava.router("FallbackRouter")` give the
installed routers (Rust: `fava.router::<AppRouter>()`; the language has no bare type name, so the
type is text, and any other name is the line's error). Each has the same four methods, and the
changes reach reads already open when they add a relay; a removal affects only later reads, because
a route only grows:

```text
$app = $fava.router("AppRouter")
$app.add("wss://a.example")
$app.set(["wss://b.example", "wss://c.example"])
$app.remove("wss://b.example")
$app.relays()
# ["wss://c.example"]
$fava.router("OutboxRouter").set_author_max_write_relays(2)
```

## The Rust behind it

The session installs the routers once, when its `Fava` is built, and keeps no handle;
`$fava.router(..)` asks `Fava::router::<R>()` for the installed one:

```rust
fava.routing().install(
    Routers::new()
        .with(AppRouter::new(relays))          // the --relay list, empty by default
        .with(OutboxRouter::new(&fava))
        .with(FallbackRouter::new()),
);
```
