# routing

An app that reads without naming relays lets routers choose them: fava-router-outbox sends an
author's read to the write relays of the author's NIP-65 list, found on an indexer, and
fava-router-fallback covers authors meanwhile. `modules/routing` binds the three routers
(`AppRouter`, `OutboxRouter`, `FallbackRouter`). `Fava::new` takes the routers, in the order
listed, and installs them; `[]` installs none:

```text
$app_router = AppRouter::build(["wss://a", "wss://b"])
$outbox_router = OutboxRouter::build(["wss://i"])
$fallback_router = FallbackRouter::build()
$fava = Fava::new(MemoryPublicationStore::new(), $event_cache, FavaRelayPools::builder(WebSocketTransport::new()), [$app_router, $outbox_router, $fallback_router])
# each router is moved into Fava::new; $fava.router("FallbackRouter").add("wss://f") gives the
# installed one a relay later
```

The fallback covers what the earlier routers leave, so it goes last. The shipped
[`init.fava`](../../init.fava) installs an app router and an outbox router this way
([the init file](../../README.md#the-init-file)).

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile ordinary --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- -c /dev/null --var relay={relay} --var indexer={indexer} \
  --var fallback={fallback} --var cache=/tmp/routing.db \
  < examples/fava-repl/showcase/routing/routing.fava
```

The launcher gives `$relay` (an ordinary relay), `$indexer` (where relay lists are looked up) and
`$fallback` (the fallback router's relay). The script's opening statements build `$fava` over the
SQLite file `$cache` (as `$event_cache`) with all three routers, empty.

## Give the routers relays

```text
$fava.router("OutboxRouter").add($indexer)
$fava.router("FallbackRouter").add($fallback)
$fava.router("OutboxRouter").relays()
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
assert_eq!($first.events.0.id, $ordinary_note.id)
```

An author with no relay list anywhere is covered by the fallback alone. The script puts its notes
and the relay list on the relays with `cmd!("nak event ..")` (`nak` must be on `PATH`), a client that
shares no cache with the session, because fava-router-outbox reads relay lists from the session's
cache.

Until fava-router-outbox has an indexer, an author it knows no list for stays unresolved, so a
routed publication never finishes routing; `publication_progress` gives it one.

`AppRouter::build([...])` returns a `PreparedRouter`, which `Fava::new` moves in; the app router
puts its relays in every read and publication.

## Change the relays at run time

`$fava.router("AppRouter")`, `$fava.router("OutboxRouter")` and `$fava.router("FallbackRouter")`
give the installed routers, as `fava.router::<AppRouter>()` does in Rust (the language has no bare
type name, so the type is text; a router that is not installed, or any other name, is the line's
error). Each has the same four methods, and the changes reach reads already open when they add a
relay; a removal affects only later reads, because a route only grows:

```text
$fava.router("AppRouter").add("wss://a.example")
$fava.router("AppRouter").set(["wss://b.example", "wss://c.example"])
$fava.router("AppRouter").remove("wss://b.example")
$fava.router("AppRouter").relays()
# ["wss://c.example"]
$fava.router("OutboxRouter").set_author_max_write_relays(2)
```

## The Rust behind it

```rust
let fava = Fava::new(
    store,
    cache,
    FavaRelayPools::builder(transport),
    [
        AppRouter::build(app_relays),       // the app router's relays, empty by default
        OutboxRouter::build(indexers),
        FallbackRouter::build(),            // then fava.router::<FallbackRouter>()?.add(relay)
    ],
)?;
```
