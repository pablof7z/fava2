---
audit_concern: Unnecessary work
audit_crates: ["fava-publications"]
audit_subsystem: "Delivery Restore"
audit_violation: unnecessary-work
audit_summary: "Reopening registers delivery tasks for receipts that have no work left."
audit_severity: Low
---

# Reopening schedules work for finished receipts

`start_delivery` registers tasks for stopped and fully answered saved receipts. They enter the
runner map and exit without delivery. The JSON adapter removes finished records, but memory can
retain them. Tests rule out a connection, not an empty task.

Apply the existing terminal-state check before registering resumed work. Keep finished reads and
factual late answers.

[Startup and task registration](../../../../crates/fava-publications/src/lib.rs#L551-L581) ·
[Runner work and exit](../../../../crates/fava-publications/src/lib.rs#L887-L1003) ·
[Memory adapter](../../../../crates/publications-store/memory/src/lib.rs#L23-L41) ·
[Terminal retention rule](../../../../docs/specs/publications.md#L1535-L1542)
