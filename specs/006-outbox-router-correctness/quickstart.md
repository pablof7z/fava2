# Validate Outbox Router Cache & Relay-List State Machine Correctness

Run from the repository root with Bazel and the repository's Rust toolchain available:

```sh
cargo test -p fava-router-outbox

tools/bazelw test //crates/routers/outbox/...
```

1. **Cache-before-indexer backfill**: Preload a kind-10002 event into the event store before opening a route and assert `transport.reqs()` stays empty (and `entries` mutex is never held across `.start()`).
2. **Active-route LRU pinning**: With `PreparedRouter::new(|ctx| OutboxRouter::with_capacity(ctx, 2, None))`, open a route holding a previously cached key while opening `>= 2` other keys (both same-route and concurrent-route) and assert the cached key stays resolved and `finished` transitions normally; once routes drop, assert unpinned excess entries evict on the next open.
3. **Live kind-10002 replacement**: Publish a replacement kind-10002 (`[r1, r2] -> [r3, r4]` and `[r1, r2] -> [r1, r3]`) while a route is open and verify newly declared relays are added while earlier relays remain.
4. **`RelayList::parse` deduplication**: Parse a kind-10002 with `wss://a.example`, `wss://a.example/`, and `wss://b.example` under `author_max_write_relays(Some(2))` and verify both `a` and `b` are picked.
5. **Indexer `CLOSED` vs `EOSE`**: With `transport.refuse(true)`, verify route 1 finishes (`finished == true`), then drop route 1 (and also test while route 1 stays open), disable refusal, store the author's kind-10002 on the indexer, open route 2, and verify route 2 retries and resolves the list. Confirm `EOSE` with no list still caches `State::NoList` and suppresses a repeat query, and verify partial `CLOSED` + `EOSE` across two indexers.
