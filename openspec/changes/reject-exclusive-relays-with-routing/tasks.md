## 1. Enforce the resolved-scope invariant

- [x] 1.1 In `crates/fava-scope/src/lib.rs`, add public
  `ScopeError::ExclusiveRelaysWithRouting` with stable `Display` and
  `std::error::Error` implementations; make `Scope::resolve` and
  `ResolvedScope::apply` return `Result`, resolve updates into a cloned
  candidate, reject exactly `exclusive_relays.is_some() && routing`, and assign
  the candidate only after validation. Keep `Scope::merge`, normalization,
  field precedence, and all valid resolved values unchanged. Verify with
  `tools/cargow nextest run -p fava-scope --locked --offline`.
- [x] 1.2 Extend `fava-scope` tests to prove nonempty and empty exclusive sets
  conflict with routing, `relays = false` does not waive the conflict, a
  rejected `ResolvedScope::apply` preserves every previous field, incoming
  exclusivity with omitted routing overrides inherited routing to false,
  clearing exclusivity with explicit routing succeeds, and
  `on_relays + routing` succeeds. Convert
  `fava-scope::merge_normalizes_each_scope_before_composition` so its
  outer-exclusive/inner-routing composition expects
  `ExclusiveRelaysWithRouting` from `resolve` instead of asserting the old
  resolved routing/cache values. Update `crates/fava-scope/README.md` only for
  the new fallible resolution contract and verify with
  `tools/cargow nextest run -p fava-scope --locked --offline`.
- [x] 1.3 Convert
  `fava-live::live_scope_composition_replaces_only_inner_set_axes` so the live
  outer-exclusive/inner-routing snapshot expects
  `ExclusiveRelaysWithRouting`; remove its old successful invalid-resolution
  assertions while retaining its later valid composition coverage after the
  inner Scope no longer enables routing. Verify with
  `tools/cargow nextest run -p fava-live --locked --offline`.

## 2. Reject invalid Fava contexts at admission

- [x] 2.1 Re-export `ScopeError` from `crates/fava/src/lib.rs`; change
  `Fava::apply` to `Result<(), ScopeError>` while holding the defaults mutex
  across the complete candidate update, and change `Fava::scoped` to
  `Result<FavaHandle<P>, ScopeError>` while constructing the handle only after
  successful validation. Do not change ordinary operation result types or
  `FavaHandle` operations. Verify with
  `tools/cargow nextest run -p fava --lib --test scoped_api --locked --offline`.
- [x] 2.2 Add focused Fava tests proving `scoped` returns
  `ExclusiveRelaysWithRouting` and no handle for direct and inherited-exclusive
  conflicts; prove a rejected `apply` that also proposes unrelated account,
  cache, relay-work, or explicit-relay changes leaves the complete shared
  defaults unchanged across clones; and retain tests proving valid concurrent
  applies serialize, implicit routing false for exclusivity still works,
  clearing exclusivity plus routing works, and explicit `on_relays` plus
  routing works. In
  `fava::scoped_publication_resolves_explicit_routed_exclusive_and_disabled_destinations`,
  convert exactly the constrained `exclusive_relays + routing` case to assert
  that `Fava::scoped` returns the validation error before `publish`; remove its
  old intersected-destination expectation while retaining the test's valid
  explicit-only, augmented, exclusive-only, and disabled publication cases.
  In the same test conversion, replace the final
  `assert!(calls.load(Ordering::SeqCst) >= 2)` with
  `assert_eq!(calls.load(Ordering::SeqCst), 1)`, because `augmented` is now the
  only remaining case that opens the router. Verify with
  `tools/cargow nextest run -p fava --all-targets --locked --offline`.

## 3. Migrate callers and documentation

- [x] 3.1 Update every repository caller of `Scope::resolve`,
  `ResolvedScope::apply`, `Fava::apply`, and `Fava::scoped` under `crates/` and
  `examples/` to propagate or explicitly handle the new result. Preserve each
  caller's valid Scope values and operation behavior; do not silence results
  with `let _ =`, compatibility wrappers, or fallback mutation. Verify with
  `rg -n "\.resolve\(\)|\.apply\(Scope|\.scoped\(" crates examples --glob '*.rs'`
  as an audited call-site inventory and
  `tools/cargow check --workspace --all-targets --locked --offline`.
- [x] 3.2 Update the scoped examples and error timing in
  `SPEC.md`, `crates/fava/README.md`, `docs/architecture/API.md`,
  `docs/architecture/accounts.md`, `docs/architecture/subscriptions.md`, and
  `docs/architecture/routing.md`, plus
  `examples/e2e/reactive-feed/README.md`: show valid callers handling `scoped`
  and `apply` results, state that exclusive relays plus routing fails at
  admission, and state that `on_relays` plus routing remains valid. Do not
  rewrite the stale main-spec publication-intersection sentence in this change;
  its correction is owned only by the separate tracked `WriteRelays` change.
  Verify with
  `tools/cargow test --workspace --doc --locked --offline`.

## 4. Verify the narrow contract

- [x] 4.1 Audit the implementation diff to confirm production code does not
  change `WriteRelays`, `FavaHandle::publish`, publication destination
  persistence, router calculation, subscription routing, or exclusive-source
  filtering. Permit and require the named constrained-publication test case to
  become pre-publish rejection coverage and include its consequent router-call
  assertion update from `>= 2` to exact `== 1` as part of that same sole
  publication-test conversion. Confirm the focused test matrix distinguishes
  `exclusive_relays` from `on_relays`, converts both named Scope composition
  tests, and checks immediate error timing plus whole-value no-mutation;
  verify `tools/bazelw test //crates/fava-scope:tests //crates/fava:tests //crates/fava:scoped_api --nocache_test_results --repository_disable_download`
  passes.
- [x] 4.2 Run the repository gates from `docs/testing.md`:
  `tools/cargow nextest run --workspace --all-targets --locked --offline`,
  `tools/cargow test --workspace --doc --locked --offline`,
  `tools/cargow fmt --all -- --check`,
  `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings`,
  `tools/check-build-parity.sh`, and
  `tools/bazelw test //:all --nocache_test_results --repository_disable_download`.
  Then run
  `openspec validate reject-exclusive-relays-with-routing --strict` and report
  any pre-existing failure separately from a regression introduced by this
  change.
