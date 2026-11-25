---
audit_concern: Duplicated policy
audit_crates:
  - fava-routing
audit_subsystem: Route Revision
audit_violation: duplicated-policy
audit_summary: "Route state tracks the same change count already owned by its live value."
audit_severity: Low
---

# Routes maintain a second number for each visible change

`RouteState::revision()` counts the same replacements as its `fava-live` value. No production code
uses it since the progress app was removed. Tests and README still use the API.

Use `fava-live`'s atomically captured count where needed. Keep the private counter that rejects
overtaken refreshes.

[Route writes](../../../../crates/fava-routing/src/lib.rs#L350-L378) ·
[Initial state](../../../../crates/fava-routing/src/lib.rs#L519-L525) ·
[Live initial state and revision](../../../../crates/fava-live/src/lib.rs#L274-L310) ·
[Live replacement](../../../../crates/fava-live/src/lib.rs#L454-L485) ·
[Old keep rationale](../../../../docs/notes/resolution-reviews/routing.md#L232-L236) ·
[Current revision test](../../../../crates/fava-routing/src/tests.rs#L348-L379) ·
[Product rule for unused operations](../../../../docs/specs/product.md#L1313-L1315) ·
[Atomic capture](../../../../crates/fava-live/src/lib.rs#L312-L345) ·
[Private refresh ordering](../../../../crates/fava-routing/src/lib.rs#L323-L348)
