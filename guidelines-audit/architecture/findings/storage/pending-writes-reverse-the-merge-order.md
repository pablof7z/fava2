---
audit_concern: Duplicated policy
audit_crates:
  - fava-event-store
audit_subsystem: Pending Record Merge
audit_violation: duplicated-policy
audit_summary: "Pending merge reverses the backend’s signature preference until the first record commits."
audit_severity: Medium
---

# A pending write reverses the shared merge order

The backends keep the first nonempty signature. Pending writes reverse the operands of
`fava-event-model::merge`: two pending signatures A then B keep B, but the same writes keep A after
the first has reached storage. Ordinary relay input can reject the second signed copy. No app path
exposed the difference.

Use the same old-then-new merge order for pending and stored records. Keep signature policy with
`fava-events`.

[Shared merge rule](../../../../crates/fava-event-model/src/lib.rs#L88-L95) ·
[Pending merge](../../../../crates/fava-event-store/src/lib.rs#L167-L188) ·
[Merge with stored data](../../../../crates/fava-event-store/src/lib.rs#L340-L352) ·
[Memory implementation](../../../../crates/event-store/memory/src/lib.rs#L44-L52) ·
[SQLite implementation](../../../../crates/event-store/sqlite/src/records.rs#L31-L48) ·
[Ordinary relay input](../../../../crates/fava-events/src/verify.rs#L10-L32)
