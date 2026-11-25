---
audit_concern: Unnecessary work
audit_crates: ["fava-publications"]
audit_subsystem: "Swift Receipt Projection"
audit_violation: unnecessary-work
audit_summary: "Each Swift read clones an already retained immutable publication receipt."
audit_severity: Medium
---

# Reading a publication record from Swift copies its retained receipt

Every Swift `PublicationState.record()` clones the destination set, answer map, and messages from
an immutable snapshot. Both sample apps call it while drawing progress.

Reuse the existing immutable receipt across the binding when practical.

[Live progress owner](../../../../crates/fava-publications/src/lib.rs#L709-L717) ·
[Record and field types](../../../../crates/fava-publications/src/lib.rs#L135-L159) ·
[Projection](../../../../crates/fava-publications/src/uniffi.rs#L39-L50) ·
[Record copy](../../../../crates/fava-publications/src/uniffi.rs#L96-L107) ·
[Group app reader](../../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L218-L244)
