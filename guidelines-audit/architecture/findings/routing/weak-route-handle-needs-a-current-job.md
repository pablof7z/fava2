---
audit_concern: Unnecessary work
audit_crates:
  - fava-routing
audit_subsystem: Public Route Handles
audit_violation: too-complex
audit_summary: "Every route retains an extra weak reference for a public API used only by its own test."
audit_severity: Low
---

# The weak route handle has no current consumer

`Route::downgrade()` adds a weak registration reference to every route. Only its drop test uses it
in tracked code. `fava-repl` downgrades its own query handle, and the setup queue uses a separate
weak reference.

Keep the API if a current app needs to recover a route without retaining its work. Otherwise remove
it and keep the ordinary drop check.

[Public handle](../../../../crates/fava-routing/src/lib.rs#L196-L225) ·
[Documented purpose](../../../../crates/fava-routing/README.md#L214-L222) ·
[Test consumer](../../../../crates/fava-routing/src/tests.rs#L424-L451) ·
[REPL query index](../../../../examples/fava-repl/src/query.rs#L281-L305) ·
[Owner queue](../../../../crates/fava-routing/src/lib.rs#L514-L543) ·
[Product rule for unused operations](../../../../docs/specs/product.md#L1313-L1315)
