# Validate Publications Terminality, Enumeration, Drop Teardown, and Crash-Safe JSON Durability

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava-publications:tests \
  //crates/fava-publications:doc \
  //crates/publications-store/json:tests \
  //crates/publications-store/json:doc \
  //crates/publications-store/memory:doc \
  //crates/fava:tests \
  //crates/fava:scoped-sdk \
  //crates/fava:doc
tools/bazelw build //...
```

1. **Give-up terminality & late factual answers**: Publish to one accepting relay and one silent/unreachable relay; run 20 failed connection attempts. Verify `record.gave_up` contains the unreachable relay, `record.answers` does not, `RelayDelivery::status()` returns `"gave up"`, `record.is_terminal()` is `true`, `emit_intended` drops the unreachable relay, and `JsonPublicationStore` removes `<id>.json`. Then deliver a late `OK` on the open connection and verify `answers` records it and clears `gave_up`.
   [`crates/fava-publications/src/lib.rs`](../../crates/fava-publications/src/lib.rs#L2685)
2. **Single-door enumeration**: Persist unfinished publications in `JsonPublicationStore`, reopen `FavaPublications` / `Fava`, call `publications()`, and verify every restored and new publication appears as a live handle without calling `publication(id)` first.
3. **Infallible post-admission calls**: Verify `publications.stop(id)`, `publications.answer(...)`, `fava.stop_publication(id)`, and Swift `fava.stopPublication(id)` return unit/`Void`, while `open`/`new`/`publish`/`start` still surface `StoreFailure` / `PublishError`.
4. **Panic-safe delivery**: Trigger a panic inside a delivery task and confirm the `Drop` guard removes `id` from `running` and `signers` without calling `resume(id)` while unwinding, and that a later `bind_signer` / `resume` proceeds normally.
5. **Atomic JSON save, resilient load, and `SIGKILL` durability**: Verify `JsonPublicationStore::load()` ignores stray `*.tmp` files and skips a corrupt `.json` file without losing valid siblings, and run the cross-process `SIGKILL` durability test confirming pre-kill committed records survive a hard kill and reopen cleanly.
   [`crates/publications-store/json/src/lib.rs`](../../crates/publications-store/json/src/lib.rs#L30-L66)
6. **Memory store contract preserved**: Confirm `//crates/publications-store/memory:doc` passes unmodified (terminal records stay retained in `MemoryPublicationStore`).
7. **Drop-triggered delivery teardown & restart durability**: Drop `Fava` and the last `FavaPublications` handle while publications are parked (a) retrying an unreachable relay, (b) waiting on a `PendingSigner`, (c) waiting on an unfinished `Route`, and (d) waiting on a late `SendReply` after give-up. Verify all detached delivery tasks exit and drop `SignerFuture`, `Route`, `SendHandle`, `SendReply`, `FavaRouting`, `FavaRelayPools`, `FavaEvents`, and `EventStore` handles; verify unfinished `<id>.json` files remain intact with `stopped == false` and zero `on_stop` callbacks fire; verify reopening against the same `JsonPublicationStore` resumes and completes delivery; confirm explicit `stop(A)` does not cancel `B`; and confirm dropping `FavaPublications::open(store)` outside a Tokio runtime does not panic.
