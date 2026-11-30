# Validate Reactivity, Facade State Unification, and Local Crypto/FS Store Hygiene

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava:tests \
  //crates/fava:scoped-sdk \
  //crates/fava:close-on-eose \
  //crates/fava:doc \
  //crates/fava-observations:tests \
  //crates/fava-observations:doc \
  //crates/fava-subscriptions:tests \
  //crates/fava-subscriptions:doc \
  //crates/encryption-store/fs:tests \
  //crates/fava-signer-local:tests \
  //crates/fava-signer-local:doc
tools/bazelw build //...
```

1. **Nested query teardown with held clones**: Bind a `LiveQuery` into a `Filter`, keep a clone alive in the test, start an outer `Subscription`, rebind the `Filter` field, and verify the detached nested subscription stops and closes its relay REQ immediately. Verify multi-field sharing keeps it alive until the last slot rebinds.
   [`crates/fava/src/filter.rs`](../../crates/fava/src/filter.rs#L388-L395) · [`crates/fava/src/live_query.rs`](../../crates/fava/src/live_query.rs#L604-L636)
2. **Empty filter short-circuit**: Verify `Anchor::of` returns `Anchor::Empty` for empty `ids`, `authors`, `kinds`, and generic tags, and `Index::candidates` returns empty on incoming events.
   [`crates/fava-observations/src/routing.rs`](../../crates/fava-observations/src/routing.rs#L25-L52)
3. **Transitive `Subscription::requests()`**: Start 1-hop and 2-hop nested queries, verify `subscription.requests()` surfaces outer and nested `RelayRequest`s, keeps `ptr_eq`, removes requests on rebind, keeps `start_closed()` captured ancestors excluded, and drops `SubscriptionOwner` cleanly.
   [`crates/fava/src/lib.rs`](../../crates/fava/src/lib.rs#L1044-L1050) · [`crates/fava/src/live_query.rs`](../../crates/fava/src/live_query.rs#L781-L817)
4. **Unified `Fava` state**: Clone `Fava` before calling `with_encryption_store` and `with_recent_check_capacity`; confirm the earlier clone uses both the installed encryption store and the resized `Checks` cache.
   [`crates/fava/src/lib.rs`](../../crates/fava/src/lib.rs#L152-L157) · [`crates/fava-subscriptions/src/lib.rs`](../../crates/fava-subscriptions/src/lib.rs#L527-L530)
5. **Race-free `fava-encryption-store-fs`**: Run concurrent multi-thread `record()` and `plaintext()` calls on the same `(reader, peer, ciphertext)` key and assert zero corrupted plaintexts and zero leftover `.partial` files.
   [`crates/encryption-store/fs/src/lib.rs`](../../crates/encryption-store/fs/src/lib.rs#L55-L60)
6. **`fava-signer-local` checks**: Verify `draft.encrypt(&local_signer)` compiles, malformed NIP-04/NIP-44 inputs paired with an invalid peer key fail on framing/length before ECDH, and `Debug` output includes `public_key` + `..` without leaking private-key hex or `nsec`.
   [`crates/fava-signer-local/src/lib.rs`](../../crates/fava-signer-local/src/lib.rs#L30-L37)
7. **Re-exports, `#[must_use]`, and docs**: Verify `fava::{EventBuilder, PublicationId, PublicationState, PublishError, StoreFailure}` compile, rustdoc builds cleanly with zero broken intra-doc links, and `docs/specs/fava.md` A43 accurately documents unguarded cycle overflow.
