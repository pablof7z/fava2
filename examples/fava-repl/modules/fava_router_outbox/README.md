# fava_router_outbox

REPL binding of [`fava-router-outbox`](../../../../crates/routers/outbox/README.md): `OutboxRouter`.
This README covers the three routers the REPL binds, because an app installs them together:
`OutboxRouter` (here), `AppRouter` ([`../fava_router_app.rs`](../fava_router_app.rs),
[`fava-router-app`](../../../../crates/routers/app/README.md)) and `FallbackRouter`
([`../fava_router_fallback.rs`](../fava_router_fallback.rs),
[`fava-router-fallback`](../../../../crates/routers/fallback/README.md)). Script that uses them:
[`routing`](../../showcase/routing/).

An app that reads without naming relays lets routers choose them. The outbox router sends an
author's read to the write relays of the author's NIP-65 list, found on an indexer; the fallback
router covers authors meanwhile; the app router puts its relays in every read and publication.

## Install the routers

`FavaBuilder::routers` takes the routers, in the order listed, and moves each into the `Fava`; `[]` installs
none. The fallback covers what the earlier routers leave, so it goes last. The shipped
[`init.fava`](../../init.fava) installs an app router and an outbox router this way
([the init file](../../README.md#the-init-file)). `AppRouter::build(..)`, `OutboxRouter::builder(..).build()`,
and `FallbackRouter::build(..)` return a `PreparedRouter`, which is what `FavaBuilder::routers` takes.

```text
$app_router = AppRouter::build(["wss://a", "wss://b"])
$outbox_router = OutboxRouter::builder(["wss://i"]).build()
$fallback_router = FallbackRouter::build([])
$fava = Fava::builder(MemoryPublicationStore::new(), $event_cache, FavaRelayPools::builder(WebSocketTransport::new())).routers([$app_router, $outbox_router, $fallback_router]).build()
```

```rust,ignore
let fava = Fava::builder(store, cache, FavaRelayPools::builder(transport))
    .routers([
        AppRouter::build(app_relays),       // the app router's relays, empty by default
        OutboxRouter::builder(indexers).build(),
        FallbackRouter::build([]),          // or initial relays; then fava.router::<FallbackRouter>()?.add(relay)
    ])
    .build()?;
```

## Read with no relay named

The outbox router looks the author's list up on the indexer and the fallback router covers the
author meanwhile, so a read opens on the fallback alone, then grows to the author's write relays;
reads only grow. `requests()` is the relay demand. An author with no relay list anywhere is covered
by the fallback alone. Until the outbox router has an indexer, an author it knows no list for stays
unresolved, so a routed publication never finishes routing
([`fava_publications`](../fava_publications/README.md)).

```text
$fava.router("OutboxRouter").add($indexer)
$fava.router("FallbackRouter").add($fallback)
$first = $fava.subscribe({ authors: $ordinary, kinds: 1 }).start()
$first.requests().count
# 1
wait!($first.requests().count == 2)
wait!($first.event_count == 1)
```

```rust,ignore
let notes = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(author)).start();
let demand = notes.requests();         // Live: the fallback's relay first, the author's write relays later
```

The script puts its notes and the relay list on the relays with `cmd!("nak event ..")` (`nak` must be
on `PATH`), a client that shares no cache with the session, because the outbox router reads relay
lists from the session's cache.

## Change the relays at run time

`fava.router::<R>()` returns the installed router. The language has no bare type name, so the
REPL's type is text: `$fava.router("AppRouter")`, `"OutboxRouter"` or `"FallbackRouter"`; a router
that is not installed, or any other name, is the line's error. The outbox router's relays are its
indexers. Adding a relay reaches reads already open; a removal affects only later reads, because a
route only grows.

```text
$fava.router("AppRouter").add("wss://a.example")
$fava.router("AppRouter").set(["wss://b.example", "wss://c.example"])
$fava.router("AppRouter").remove("wss://b.example")
$fava.router("AppRouter").relays()
# ["wss://c.example"]
$fava.router("OutboxRouter").set_author_max_write_relays(2)
```

```rust,ignore
fava.router::<AppRouter>().unwrap().add(url);
fava.router::<FallbackRouter>().unwrap().set([a, b]);
fava.router::<OutboxRouter>().unwrap().set_author_max_write_relays(Some(3));
```
