# Validate explicit deletion instructions

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava-event-model:tests \
  //crates/fava-events:tests //crates/fava-events:bdd \
  //crates/fava-event-store:tests //crates/fava-event-store:bdd \
  //crates/event-store/memory:tests //crates/event-store/sqlite:tests \
  //crates/fava-observations:tests //crates/fava:scoped-sdk
tools/bazelw build //benchmarks/fava-delivery-bench:fava-delivery-bench
```

1. Drive arrivals through `fava-events` before and after a deletion. Alice's event is removed
   or suppressed, and Bob's event remains. A coordinate arrival at the cutoff is suppressed
   and a newer one remains eligible. Stop a deletion that a relay confirmed and verify it
   and its markers stay. [Existing worker scenarios](../../crates/fava-events/tests/features/deletion_authorship.feature)
2. Gate the physical writer and apply a marker-only write, a stop, then a newer mark. Verify
   immediate reads across all three operations and release the writer. A pending unmark masks a
   persisted marker, and completing earlier jobs preserves the newer pending mark.
   [Pending cache suite](../../crates/fava-event-store/tests/read_visible.rs)
3. In both backends, write a deletion event with an empty marker list and verify its tags create
   no markers. Check a stop clears the supplied ID marker and an equal coordinate cutoff, keeps
   a different cutoff, and clears a shared marker under the accepted overlap rule.
   Reopen SQLite and verify the resulting marker state.
   [`fava-event-store-memory`](../../crates/event-store/memory/src/lib.rs#L339) ·
   [`fava-event-store-sqlite`](../../crates/event-store/sqlite/src/lib.rs#L724)
