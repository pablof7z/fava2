# Validate Publication Recipient Inbox Routing

Run from the repository root with Bazel and the repository's Rust toolchain available:

```sh
cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback

tools/bazelw test \
  //crates/fava-routing/... \
  //crates/routers/outbox/... \
  //crates/routers/fallback/...
```

1. **List kind exclusions (`A36`)**: Verify `fava_routing::recipients` returns empty for `kind:3` (`KIND_CONTACT_LIST`), `kind:10000`, `kind:10002`, and `kind:19999` even with 1 valid `p` tag, while boundary kinds `9999` and `20000` still extract recipients.
2. **Distinct `< 5` threshold (`A37`)**: Verify `kind:1` with 4 distinct valid `p` tags returns all 4, `kind:1` with 5 distinct valid `p` tags returns empty, and 5 duplicate `p` tags for 1 pubkey plus malformed `p` tags returns `{alice}`.
3. **NIP-22 uppercase `"P"` (`A38`)**: Verify `kind:1111` (`KIND_COMMENT`) includes both `"P"` and `"p"` pubkeys up to 4 combined distinct recipients, returns empty at 5 combined distinct recipients, and ignores `"P"` on `kind:1` and `kind:9735`.
4. **Router integration**: Verify `fava-router-outbox` spawns zero recipient indexer lookups for `kind:3`, `kind:10000`, and 5-`p`-tag `kind:1` publications and routes `kind:1111` `"P"` recipients to their read relays; verify `fava-router-fallback` stays silent once the author is covered for excluded/over-limit events and covers uncovered `kind:1111` `"P"` recipients.
5. **Spec reconciliation**: Verify `docs/specs/routing.md` marks A36–A38 `built` and no longer lists recipient gating under `Requested, not met by master`.
