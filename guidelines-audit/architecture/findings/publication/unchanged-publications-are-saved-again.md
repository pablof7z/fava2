---
audit_concern: Unnecessary work
audit_crates: ["fava-publications"]
audit_subsystem: "Receipt Persistence"
audit_violation: unnecessary-work
audit_summary: "Repeated refusals and stops save unchanged publication receipts under lock."
audit_severity: Medium
---

# Unchanged publications are saved again

Repeated refusals and stops leave the record unchanged but still call the store under the records
lock. A counting store recorded five saves for admission, two identical refusals, and two identical
stops. Progress already suppresses unchanged state.

Save only actual durable changes. Preserve the rule that a persistence failure need not stop
delivery.

[First answer and stop](../../../../crates/fava-publications/src/lib.rs#L719-L772) ·
[Save and comparison](../../../../crates/fava-publications/src/lib.rs#L774-L806) ·
[JSON store](../../../../crates/publications-store/json/src/lib.rs#L51-L65) ·
[Persistence rule](../../../../docs/specs/publications.md#L1647-L1679)
