## 1. Lock the value-only Scope contract

- [x] 1.1 Add `fava-scope` regression tests for exclusive-only then clear-only retention, and for prior explicit `on_relays` plus routing true being overwritten by a later exclusive-only normalized patch; verify exact final values with `tools/cargow nextest run -p fava-scope --locked --offline`.
- [x] 1.2 Add `fava-scope` repeated-apply tests for a reset spread across clear-only, empty-`on_relays`-only, and routing-true-only Scopes; the routing-true-then-empty-`on_relays` trap; routing-true-only after clear retaining prior `on_relays`; one-Scope explicit reset; and equal explicit-versus-derived states receiving the same later patch; verify exact final values with `tools/cargow nextest run -p fava-scope --locked --offline`.
- [x] 1.3 Verify by source inspection that the existing production mechanism already normalizes each supplied Scope and directly applies only its resulting values, with no retained Scope, provenance, origin flag, reset mode, or undo history; make no production implementation change, and verify the change's Rust diff contains tests only before running tasks 1.1 and 1.2.

## 2. Prove shared defaults and scoped snapshots agree

- [x] 2.1 Add a `fava` test that performs the exclusive-only then exclusive-clear sequence through `Fava::apply`, snapshots the result through `scoped`, and asserts the same retained `on_relays` and routing values; verify with `tools/cargow nextest run -p fava --locked --offline`.
- [x] 2.2 Add a `fava` test proving a local `scoped` clear uses the same ordinary-patch semantics without mutating shared defaults or an earlier handle, and prove an explicit clear-plus-empty-relays-plus-routing-true Scope produces the caller-requested reset; verify with `tools/cargow nextest run -p fava --locked --offline`.

## 3. Document the caller contract in the named files

- [x] 3.1 Update `crates/fava-scope/README.md`, `docs/architecture/routing.md`, and `crates/fava/README.md` to say normalization writes ordinary values, clearing exclusivity does not undo earlier derived fields, ordering later Scopes can reapply routing false, and callers explicitly supply desired `on_relays` and routing values; verify all three diffs agree and `tools/cargow test --doc -p fava-scope -p fava --locked --offline` passes.

## 4. Verify the narrow change

- [x] 4.1 Run `tools/cargow fmt --all -- --check`, `tools/cargow clippy -p fava-scope -p fava --all-targets --locked --offline -- -D warnings`, and `tools/check-build-parity.sh`; record every result without expanding into relay selection, lifecycle, persistence, or validation work.
- [x] 4.2 Audit the implementation diff to confirm production source is unchanged and no public API, provenance/origin state, reset mode, or history-dependent branch was added; confirm `openspec/changes/reject-exclusive-relays-with-routing` and archived changes are untouched, then run `openspec validate normalize-scope-as-patch --strict`.
