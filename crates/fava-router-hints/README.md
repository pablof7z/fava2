# fava-router-hints

`RelayHints` offers:

- its configured relays;
- the relay hints in a read's NIP-19 event references
  (`Request::event_references`);
- the relay hints in a publication's `e` and `a` tags;
- the relays where the local cache saw the events named by a read's `ids` or a
  publication's `e` tags.

For the last, it keeps one cache watch over the ids referenced by all of its
open routes and refilters that watch as routes open and close. A watch asks no
relay, so it fetches nothing missing. When a referenced event reaches the
cache, the router wakes a new pass and adds the relays that event came from.
Its destinations cover no one.

```rust,ignore
let fava = Fava::new(accounts, events, publications).routers(|fava| {
    fava_routing::Routers::new().with(fava_router_hints::RelayHints::new(fava, [hint]))
});
```
