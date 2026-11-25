---
audit_concern: Unnecessary work
audit_crates: ["fava-publications"]
audit_subsystem: "Delivery Dispatch"
audit_violation: unnecessary-work
audit_summary: "Delivery rescans every outstanding destination after each answer even when there is no new send."
audit_severity: Medium
---

# Delivery reconsiders every target after each answer

`start_sends` runs after each answer or route wake, scanning unanswered targets against a second set
of started relays. A fixed list of N targets can be scanned for each of N replies even when no new
send is needed.

Dispatch once after signing and on new destinations. Preserve first answers and independent progress
for slow relays. Measure before adding more per-run state.

[Delivery loop](../../../../crates/fava-publications/src/lib.rs#L985-L1077) ·
[Dispatch walk](../../../../crates/fava-publications/src/lib.rs#L1167-L1198) ·
[Per-result progress direction](../../../../docs/specs/publications.md#L1742-L1747)
