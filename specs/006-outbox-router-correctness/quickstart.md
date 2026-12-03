# Validate Outbox Router Correctness and Routing Hygiene

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava:tests //crates/fava:doc //crates/fava:scoped-sdk //crates/fava:bdd \
  //crates/fava-relay-pools:tests //crates/fava-relay-pools:doc \
  //crates/fava-subscriptions:tests //crates/fava-subscriptions:doc //crates/fava-subscriptions:bdd \
  //crates/fava-routing:tests //crates/fava-routing:doc \
  //crates/routers/outbox:tests //crates/routers/outbox:doc \
  //crates/routers/fallback:tests //crates/routers/fallback:doc \
  //crates/fava-profile:tests //crates/fava-profile:doc

cargo test -p fava -p fava-relay-pools -p fava-subscriptions -p fava-routing -p fava-router-outbox -p fava-router-fallback -p fava-profile
```

1. **Acyclic DAG teardown & unrouted router subscriptions**: Build `Fava` with `OutboxRouter::builder([indexer]).build()` and `AcceptUserRelays::prepare()`, open and drop a routed read that populates held entries, verify `OutboxRouter::Shared` (and `fava::Inner` in `fava` unit tests) drops synchronously on `drop(fava)`, and verify `Arc::downgrade(&cache)` drops once aborted held tasks finish. Confirm `ctx.subscribe(...)` inside `PreparedRouter::new` never invokes routing even without `.only_on_relays(...)`, and confirm `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>` are gone.
2. **Recipient gating & NIP-22 `"P"`**: Verify `fava_routing::recipients` returns empty for `kind:3`, `kind:10000`–`19999`, and `kind:1` with `5` distinct `p` tags; returns all `4` for `4` distinct `p` tags; returns both `"P"` and `"p"` for `kind:1111` (and returns empty when combined distinct `"P"` + `"p"` reaches `5`); and ignores `"P"` for `kind:1` and `kind:9735`. Confirm `fava-router-outbox` spawns zero recipient lookups and `fava-router-fallback` stays silent when the author is covered.
3. **Cache-before-indexer & LRU pinning**: Preload a kind-10002 into the event store before opening a route and assert `transport.reqs()` stays empty. With `PreparedRouter::new(|ctx| OutboxRouter::with_capacity(ctx, 2, None))`, open a route holding a previously cached key while opening `>= 2` other keys (same route and concurrent route) and assert the cached key stays resolved and `finished` transitions normally.
4. **Live kind-10002 replacement & dedup**: Publish a replacement kind-10002 (`[r1, r2] -> [r3, r4]` and `[r1, r2] -> [r1, r3]`) while a route is open and verify newly declared relays are added. Parse a kind-10002 with `wss://a.example`, `wss://a.example/`, and `wss://b.example` under `author_max_write_relays(Some(2))` and verify both `a` and `b` are picked.
5. **Indexer `CLOSED` vs `EOSE`**: With `transport.refuse(true)`, verify route 1 finishes (`finished == true`), then drop route 1, disable refusal, store the author's kind-10002 on the indexer, open route 2, and verify route 2 retries and resolves the list. Confirm `EOSE` with no list still caches `NoList` and suppresses a repeat query.
6. **`#p` handoff & limited filters**: Verify `#p:[alice, bob]` on disjoint relays stays off `FallbackRouter`; with `AppRouter` + `OutboxRouter` + `FallbackRouter`, verify uncovered `bob` still reaches `FallbackRouter` as `#p:[bob]`; verify `.limit(5)` filters narrow `authors` and `#p` in both `OutboxRouter` and `FallbackRouter`.
7. **Docs**: Verify `crates/fava-profile/src/lib.rs` and `crates/fava-profile/README.md` no longer claim `fava.profile(key)` queries indexers for kind `0`.
