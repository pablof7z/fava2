# fava-router-fallback

`Fallback` is an ordinary router meant to be listed last. In each pass it covers, on its fixed relays, every pubkey that no earlier destination covers: read authors (the filter narrowed to them, unless it has a limit) or a publication's author and `p`-tagged recipients. It also takes an authorless read filter that no earlier destination carries.

```rust,ignore
let fava = Fava::builder(Stores { event_cache, unpublished_queue })
    .build()?
    .routers(|fava| {
        fava_routing::Routers::new()
            .with(fava_router_outbox::Outbox::new(fava, [indexer]))
            .with(fava_router_fallback::Fallback::new([fallback]))
    });
```

It covers uncovered pubkeys immediately, for reads and publications alike; it does not wait for discovery. A fallback relay stays in the route after a pubkey's own relays turn up, because a route only grows while held.
