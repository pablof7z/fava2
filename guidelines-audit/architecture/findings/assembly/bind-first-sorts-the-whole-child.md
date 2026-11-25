---
audit_concern: Unnecessary work
audit_crates: ["fava"]
audit_subsystem: "Bound Query Selection"
audit_violation: unnecessary-work
audit_summary: "A bound query sorts all child results to select one row."
audit_severity: Medium
---

# A query sorts every child result to use its first value

A bound query copies and sorts the whole child result to select one row. Parent evidence can trigger
another sort of the same child even when the cached projection skips the app closure.

Select the first child using the existing tie order, then join parent evidence. Runtime cost was not
measured.

[Row inputs and sort](../../../../crates/fava/src/live_query/bind.rs#L110-L155) ·
[Shared order and tie rule](../../../../crates/fava-observations/src/mapped.rs#L37-L64) ·
[Public bound-query contract](../../../../crates/fava/src/live_query/bind.rs#L197-L208)
