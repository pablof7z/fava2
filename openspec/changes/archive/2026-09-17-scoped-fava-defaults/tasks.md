## 1. Prove the public API and resolution rules

- [x] 1.1 Add an isolated compile/API test for partial `Scope { account, sources }`, shared Fava defaults, `apply`, `scoped`, cloned handles, temporary scoped calls, and the `sign`/`publish`/`query`/`count`/`watch`/`subscribe` method matrix; verify it compiles without contextual shorthand or lifecycle API on `FavaHandle` using `tools/cargow nextest run -p fava --locked --offline`.
- [x] 1.2 Compile-spike the inherit/set/clear spelling and verify tests cover exclusive-to-on fallback, distinct URL sets, URL-implied routing false, explicit routing precedence, and relay-work disablement before integrating owner behavior.

## 2. Replace the scope value

- [x] 2.1 Replace `CachePolicy`, `NetworkPolicy`, and `VisibilityPolicy` in `fava-scope` with partial and resolved account plus `sources { relays, on_relays, exclusive_relays, cache, routing }`; use plain `RelayUrl` sets and verify initial defaults, merge, clear, fallback, and snapshot tests with `tools/cargow nextest run -p fava-scope --locked --offline`.
- [x] 2.2 Wire `fava-scope` directly into `fava` without a second configuration type, then verify dependency direction and Cargo/Bazel parity with `tools/cargow tree -p fava-scope --locked --offline` and `tools/check-build-parity.sh`.

## 3. Add source-aware history control to Events

- [x] 3.1 Extend Events watches to accept historical participation and an optional relay-source constraint; verify history-enabled opening remains register-before-query, history-disabled opening performs no store query, and both receive matching future accepted Events with `tools/cargow nextest run -p fava-events --locked --offline`.
- [x] 3.2 Apply source constraints consistently to query, count, initial watch state, future additions, removals, replacements, and newly retained provenance; verify multi-source matching, local-only exclusion under an exclusive relay set, filter expansion without history backfill, and query/watch agreement with `tools/cargow nextest run -p fava-events --locked --offline`.

## 4. Add defaults and one handle operation path

- [x] 4.1 Add one shared defaults mutex to Fava plus atomic `apply(scope)` and snapshotting `scoped(scope)`; verify Fava clones share defaults, concurrent updates serialize without losing unrelated fields, normalization is atomic, and later applies do not alter existing handles or admitted work with `tools/cargow nextest run -p fava --locked --offline`.
- [x] 4.2 Add cloneable `FavaHandle` over existing owner handles and one resolved Scope, put all six facade operations on it, and make ordinary Fava methods forward through a freshly snapshotted default handle; verify equivalent resolved contexts reach identical operation behavior with `tools/cargow nextest run -p fava --locked --offline`.

## 5. Apply account and source context to owner work

- [x] 5.1 Apply resolved account context to signing and unsigned publication without changing current-account selection or already-signed Events; verify focused Accounts, Publications, and Fava tests with `tools/cargow nextest run -p fava -p fava-accounts -p fava-publications --locked --offline`.
- [x] 5.2 Carry the optional scoped account through subscription relay demand as required read-authentication context while retaining policy and signer ownership; verify approved Bob-scoped AUTH uses Bob, declined AUTH remains declined, absent scope retains policy-selected behavior, and incompatible account demands do not share incorrectly with `tools/cargow nextest run -p fava -p fava-subscriptions -p fava-relay -p fava-relay-pools --locked --offline`.
- [x] 5.3 Move publication facade behavior onto `FavaHandle`; verify routed publication, explicit `on_relays`, explicit-plus-routed union, exclusive-only fallback, exclusive destination intersection, relay-work false, empty final destinations, and current-account fallback with `tools/cargow nextest run -p fava -p fava-publications --locked --offline`.
- [x] 5.4 Move subscription facade behavior onto `FavaHandle`; verify routed demand, explicit demand, exclusive-only fallback, distinct active/accepted relay sets, cache-history on/off, relay-work false with future events supplied by another subscription, and unchanged public result shape with `tools/cargow nextest run -p fava -p fava-subscriptions --locked --offline`.
- [x] 5.5 Apply cache and exclusive-source context to query, count, and watch while leaving irrelevant relay-demand fields inert; verify stored-history inclusion/exclusion, strict relay provenance, and future watch behavior with `tools/cargow nextest run -p fava -p fava-events --locked --offline`.

## 6. Remove alternate contextual APIs

- [x] 6.1 Migrate repository callers to explicit Scope plus `scoped`, remove `with_account`, `ActingAs`, `to`, `WriteAt`, public `Request::from`/`only_from`, the old policy enums, and any field-specific shorthand aliases; verify compile-fail/API-surface tests and symbol-specific legacy-name searches are clean outside OpenSpec history.
- [x] 6.2 Update Fava and scope documentation for prospective shared defaults, independent scoped snapshots, plain relay URLs, source resolution, history-free observation, and scoped read authentication; verify doctests with `tools/cargow test --workspace --doc --locked --offline`.

## 7. Verify the change

- [x] 7.1 Run formatting, Clippy, workspace nextest, Bazel tests, dependency checks, build parity, and the applicable gates in `docs/testing.md`; run `openspec validate scoped-fava-defaults --strict` and record any baseline failure separately from failures introduced by this change.
