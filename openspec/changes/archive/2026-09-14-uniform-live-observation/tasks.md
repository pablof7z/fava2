## 1. Shared current-value primitive

- [x] 1.1 Add `crates/fava-live` with `Value<T>`, `Live<T>`, shared `Closed`, Cargo and Bazel declarations. Implement immutable shared snapshot reads without a Clone bound on T. Verify construction/update outside an executor, a non-Clone payload test, and that replaced or rejected payload destructors and update notification callbacks run outside observation locks.
- [x] 1.2 Implement independent attachment/clone cursors, `changed()` and readable closure state over the existing watch mechanism. Verify two-reader independence, attach-before-read races, cancelled waits, cloning with another reader's unread backlog, and a constructible custom `Wake` that reenters `Value::live()` / `close()` during notification.
- [x] 1.3 Separate producer lifetime from readable state and implement explicit/drop closure. Publish readable closure and release retained registrations before `changed()` can return `Closed`; preserve accepted-set-before-close ordering and final-unseen-value delivery when notification reenters closure; verify real producer drop with live readers retained, attach/clone after closure, idempotent close and no update after close.
- [x] 1.4 Provide internal integration for retaining an existing work registration in a live view without retaining a closed producer or its resources. Verify with constructible counted and reentrant registrations that attaching does not open work, producer close releases resources while views still read the final value, and registration destructors run outside observation locks.

## 2. Memory-backed production consumer

- [x] 2.1 Adapt `crates/fava-accounts/src/lib.rs` to publish one shared `AccountsSnapshot` after a committed public change. Keep backend/signing objects out of the observed value. Verify snapshot contents and selected-key/availability behavior against existing account tests.
- [x] 2.2 Replace that owner's old snapshot/change entry points with `snapshot()` / `live()`, without aliases. Ensure background observers do not retain the last producer indefinitely. Verify actual owner lifetime/closure with readers retained and no new owner revision for idempotent input.
- [x] 2.3 Migrate callers of the changed Accounts observation API in Fava, publications, subscriptions and tests/examples. Do not blanket-rename unrelated `current` methods or Events store APIs. Verify symbol searches for the specific removed Accounts entry points and compile affected crates.

## 3. Contract and scope verification

- [x] 3.1 Add bounded executable regressions for read-before-notification, coalescing, retained snapshots not blocking writers, coherent closure observation, reentrant payload/registration destructors, and synchronous custom-waker reentry during update notification. Verify all live-observation scenarios pass without sleep-based polling.
- [x] 3.2 Verify the migration changed no session selection/signing policy, store format, Events snapshot-read contract or unrelated owner's observation API. Run existing account/signing tests and inspect the scoped diff.
- [x] 3.3 Run the focused `fava-live` regression suite and formatting, then the available affected Cargo/Bazel verification without taking over concurrent E2E app/root build integration. Record the bounded pre-fix custom-waker failure, actual post-fix commands/results and any shared-manifest blocker separately.
- [x] 3.4 Update the relevant API/architecture documentation for the implemented primitive and bounded Accounts migration, explicitly leaving whole-owner/store-backed adaptation deferred. Verify examples use shared snapshots and the one closure vocabulary.
