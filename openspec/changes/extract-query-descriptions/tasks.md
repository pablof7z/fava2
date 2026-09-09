## 1. Query and result contracts

- [x] 1.1 After `uniform-live-observation` and `autonomous-relay-io` have been integrated, add `crates/fava-queries` with one `Query<T>` language and the shared `Live<T>` input boundary. Verify real construction outside an executor and a dependency graph with no subscriptions/publications/accounts/relays/routing dependency; do not assert that transitive Tokio is absent.
- [x] 1.2 Implement fixed/reactive constraint composition, captured per-query sources and typed transformations with source associations. Verify direct versus followed authors, deduplication, absent/empty branches, independent nested sources, zero/many outputs and non-Clone/non-comparable output types.
- [x] 1.3 Define `QueryResult<T>` and source outcome records in `fava-queries`, including initial-response history distinct from later interruption and failure distinct from successful emptiness. Verify value/source correlation fixtures covering accepted events, fixed/live inputs, document input, refusal, local acceptance failure and processed EOSE followed by disconnect.
- [x] 1.4 Implement clone-stable description/callback identity and native filter preservation. Verify cloned versus independently created callbacks, unchanged description identity after live input updates, and preservation of search/extensions without claiming new execution support.

## 2. Ordinary retained evaluation

- [x] 2.1 Migrate `fava-subscriptions` to interpret the new descriptions through its existing execution owner. Keep lowering private and preserve existing store/relay source semantics. Verify actual accepted-event, reactive-input and replacement/deletion evaluation tests; do not substitute a mock runtime.
- [x] 2.2 Back the accepted portion of the existing subscription snapshot with the new immutable result view while preserving its existing public pending slice observation and private bookkeeping. Verify an external subscriber observes unsigned pending values, transforms receive no drafts, and router inputs contain no pending publications; do not invent a new pending container or final mixed-result API.
- [x] 2.3 Adapt retained query handles to the common `snapshot()` / `live()` contract with separate cursors and one retained registration. Verify original-handle drop with live views held, final closure without retained executor/store resources, and stale evaluation rejection.
- [x] 2.4 Preserve explicit unsupported-execution outcomes for unsupported native constraints rather than stripping them. Verify search does not silently become an unrestricted local result and empty dynamic constraints open no unrestricted read.

## 3. Consumer migration

- [x] 3.1 Migrate simple-groups and other existing protocol constructors to return the same `Query<T>`, including existing relay-document author qualification through the public document operation implemented by relay I/O task 1.2 and integrated by task 3.1, without schema/template/projection registration. Verify package tests and type-check their composition with fixed/live author inputs.
- [x] 3.2 Migrate current router declarations and input adaptation to `Query<T>` / `QueryResult<T>` supplied by ordinary subscription execution. Keep retained routing where it is until the routing packet moves it. Verify all four existing router tests and Fava route recomputation; assert no new crate cycle or second reader.
- [x] 3.3 Migrate Fava and remaining consumers, then remove old public raw/reactive/typed construction, template/value-schema APIs and compatibility re-exports. Verify workspace symbol searches and compilation using only the single public language. Do not introduce new public Scope names/defaults or a final pending-result container.

## 4. Integration verification

- [x] 4.1 Update Cargo/Bazel declarations and run focused query/subscription/protocol/router tests, `tools/cargow test --workspace --all-targets`, formatting, `tools/bazelw test //:all` and build parity. Report unrelated failures separately; do not preserve tests that assert superseded construction names as requirements.
- [x] 4.2 Verify shared result adapters reuse immutable accepted values and source records without rereading stores or copying event bodies solely for routing. Add a deterministic access-count regression rather than a new performance suite.
- [x] 4.3 Document the public language, accepted-result contract and private pending-preservation seam; verify the pure-routing packet consumes the exact implemented query/result types and that the deferred public Scope/pending decisions remain unselected.
