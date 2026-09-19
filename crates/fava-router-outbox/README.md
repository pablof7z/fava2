# fava-router-outbox

`Outbox` routes from NIP-65 relay lists: reads to authors' write relays,
publications to the author's write relays and each `p`-tagged recipient's read
relays.

```rust,ignore
let fava = Fava::new(accounts, events, publications).routers(|fava| {
    fava_routing::Routers::new()
        .with(fava_router_outbox::Outbox::new(fava, [indexer]))
        .with(fava_router_fallback::Fallback::new([fallback]))
});
```

- `Outbox::new` watches every current kind 10002 in the one event level with
  `fava.watch(..)`. That level includes accepted Events and retained
  Publications, so a queued local relay list participates immediately. The
  watch asks no relay; a list retained by either owner reaches it.
- It keeps up to 1000 parsed lists. A newer list replaces the held one; a
  deleted or expired list is dropped.
- For each request it opens one REQ on each indexer, only for pubkeys with no
  current list. The lists they send enter the same level, reach the watch, and
  trigger another pass.
  The REQs live as long as the request's work.
- For a read it considers all authors together. It keeps taking the relay that
  serves the most authors still short of two relays, and sends each relay the
  filter narrowed to the authors it serves. A filter with a `limit` stays
  whole. Earlier picks for a request stay.

Indexers are asked about relay lists; they are not destinations.
