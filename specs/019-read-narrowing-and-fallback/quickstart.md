# Validate `#p`-Only Read Handoff and Limited-Filter Narrowing

Run from the repository root with Bazel and the repository's Rust toolchain available:

```sh
cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback

tools/bazelw test \
  //crates/fava-routing/... \
  //crates/routers/outbox/... \
  //crates/routers/fallback/...
```

1. **Full `#p` coverage stays off fallback**: With `OutboxRouter` + `FallbackRouter` and `#p:[alice, bob]` on disjoint read relays, verify `OutboxRouter` populates `covers` for both and `FallbackRouter` emits no destination.
2. **Partial `#p` coverage with `AppRouter`**: With `AppRouter` + `OutboxRouter` + `FallbackRouter` and `#p:[alice, bob]` where only Alice has a relay list, verify `FallbackRouter` emits `#p:[bob]` with `covers: {bob}` despite `AppRouter` carrying the whole filter with empty `covers`.
3. **Authorless non-`#p` fallback preserved**: Verify filters without `authors` or valid `#p` pubkeys keep `!earlier.iter().any(|d| d.filters.contains(filter))`.
4. **Limited-filter narrowing**: Verify `.limit(N)` filters with `authors:[alice, bob]` or `#p:[alice, bob]` narrow per relay in both `OutboxRouter` and `FallbackRouter` while preserving `.limit(N)`.
5. **Spec reconciliation**: Verify `docs/specs/routing.md` (A13, A18, built-in routers table) and crate READMEs (`fava-routing`, `fava-router-outbox`, `fava-router-fallback`) match the new behavior.
