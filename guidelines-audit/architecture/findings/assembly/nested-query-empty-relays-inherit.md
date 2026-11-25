---
audit_concern: Contract
audit_crates: ["fava"]
audit_subsystem: "Nested Query Relay Scope"
audit_violation: contract-mismatch
audit_summary: "An explicit empty relay list inherits the parent's extra relays because the API cannot distinguish it from omission."
audit_severity: Low
---

# A nested query cannot explicitly inherit everything except extra relays

Additive relay settings represent omission and `on_relays([])` as the same empty set. Both inherit
the parent's extra relays. An exclusive set also suppresses routers.

The merge comment and setter description leave explicit-empty behavior unsettled. If empty should
clear the extras, track whether it was supplied. No caller using this override was found.

[Settings shape](../../../../crates/fava/src/lib.rs#L72-L79) ·
[Inheritance and empty check](../../../../crates/fava/src/live_query.rs#L34-L69) ·
[Nested setter contract](../../../../crates/fava/src/live_query.rs#L273-L285) ·
[Router participation](../../../../crates/fava-scope/src/lib.rs#L190-L204)
