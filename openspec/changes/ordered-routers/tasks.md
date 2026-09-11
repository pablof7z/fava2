## 1. Contract and engine in fava-routing

- [x] 1.1 Replace `Router::request`/`RouterOutput`/`InitialCheck` with `Router::open(&RouteRequest) -> Box<dyn RouterWork>`, `RouterWork::{routes, changes}` and `Destination { relay, filters, covers }`; verify `cargo check -p fava-routing` passes and `git grep -nE 'RouterOutput|InitialCheck' -- crates/fava-routing` is empty.
- [x] 1.2 Remove `RoutePortion`, `PublicationRole`, `RouteRequest::portions`, `MAX_SELECTED_RELAYS_PER_READ_PORTION` and `Routers::fallback`; make `RouteRequest::Publication` carry author, kind, tags and content without a recipients set; verify a grep for each removed name over `crates/fava-routing` is empty.
- [x] 1.3 Rewrite the engine as the ordered, add-only pass (first pass inside `Routing::route`, reruns on any `RouterWork::changes`, outside the engine lock) and make `Routing::shutdown` drop its routers; verify with rewritten `crates/fava-routing/src/tests.rs` covering: order and `earlier`, add-only growth, empty `covers` included, coalesced signals, route drop releasing only its work, and shutdown dropping routers.

## 2. Publications and subscriptions

- [x] 2.1 Build the publication route request from the event (author, kind, tags, content) in `fava-publications`; verify `cargo nextest run -p fava-publications -p fava-publications-redb` passes after updating their test routers to the new contract.
- [x] 2.2 Delete `Subscriptions::support`, `SupportingSubscription`, `SupportingState`, `SupportError` and `Subscriptions::execution_clone`; verify `git grep -nE 'SupportingState|SupportingSubscription|SupportError|execution_clone|\.support\(' -- crates examples` is empty and `cargo nextest run -p fava-subscriptions` passes.

## 3. Fava construction

- [x] 3.1 Replace `Fava::with_routing` and `Fava::install_routers` with `Fava::routers(self, impl FnOnce(&Self) -> Routers) -> Self`; verify a test builds `Fava` with routers without passing any owner to a router.
- [x] 3.2 Move the `crates/fava/src/lib.rs` unit tests that use router crates into `crates/fava/tests/`; verify `cargo nextest run -p fava` passes.
- [x] 3.3 Add a no-leak test: drop `Fava` with an `Outbox` installed and an indexer lookup open; verify every owner and relay connection is released.

## 4. Routers

- [x] 4.1 Rewrite `AppRelays` (its relays for the whole request, empty `covers`) and `Fallback` (covers pubkeys no earlier destination covers, plus authorless read filters nothing carries); verify unit tests for reads and publications, including app relays before fallback.
- [x] 4.2 Rewrite `RelayHints` to take `&Fava` and look up referenced events with `fava.subscribe` naming no relays, returning empty `covers`; delete `crates/fava-router-hints/src/support.rs`; verify a test that the router opens no relay connection.
- [x] 4.3 Rewrite `Outbox` to take `&Fava`: cache-only kind-10002 subscription, 1000-entry LRU refreshed on each signal, combined indexer subscription for pubkeys with no cached list, multi-author selection with stable picks; delete `crates/fava-router-outbox/src/support.rs`; verify tests for the ten-author example, Alice replies to Bob, offline then online, a newer list from an unrelated subscription, warm start, no indexer request for cached pubkeys, and the cache subscription opening no connection.
- [x] 4.4 Add `fava` to the Cargo and Bazel dependencies of `fava-router-outbox` and `fava-router-hints`, and migrate `crates/fava-router-hints/tests/routed_reads.rs`; verify `cargo nextest run` for the four router crates and `bazel build //crates/...` pass.

## 5. Examples and docs

- [x] 5.1 Migrate `publication-progress`, `reactive-feed`, `relay-query-routing-explorer` and `replaceable-update` to `Fava::routers` and the new contract; verify each example builds and its Bazel E2E target passes.
- [x] 5.2 Rewrite `docs/architecture/routing.md`, the fallback passages of `docs/architecture/resource-demand.md` (lines 195-202, 425-426), and the `fava` and router crate READMEs to match; note in `openspec/changes/direct-resource-composition` which `retained-routing-resources` requirements this change supersedes; verify `git grep -nE 'InitialCheck|Routers::fallback|install_routers|with_routing|execution_clone' -- docs crates examples openspec/changes/direct-resource-composition` returns only the supersession note.

## 6. Verification

- [x] 6.1 Run workspace `cargo nextest run`, doctests, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, and the Bazel test targets on one source revision; record the revision and results in the change.
