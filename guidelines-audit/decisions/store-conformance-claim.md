# The documented shared store check has no runnable target

The store specification says a new storage backend proves itself with one shared check, and
the verification spec says that suite exists at `crates/fava-event-store/tests/conformance.rs`.
That file and corresponding target are absent from the audited tree. The verification
assumption also calls SQLite the only implementation, but `fava-event-store-memory` has its
own package and implementation. There are local tests and a shared cache behavior scenario.
They do not establish that both backends run the old documented suite.
[Store test design](../../docs/specs/event-store.md#design) ·
[Verification assumption A12](../../docs/specs/verification.md#assumptions) ·
[Current cache test targets](../../crates/fava-event-store/BUILD.bazel) ·
[Memory backend](../../crates/event-store/memory/src/lib.rs)

**Advice.** Remove the claim that the suite runs. Identify the required behavior a replacement
backend must provide, then decide which common checks are worth running against both backends.
Keep a backend's storage choices local to that backend.
