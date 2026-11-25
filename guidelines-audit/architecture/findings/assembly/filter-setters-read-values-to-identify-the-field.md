---
audit_concern: Unnecessary work
audit_crates: ["fava"]
audit_subsystem: "Queries & Live State"
audit_violation: unnecessary-work
audit_summary: "A filter setter evaluates a live value to recover the field it already knows."
audit_severity: Low
---

# A filter reads values just to identify the field being set

A filter setter snapshots its newly built live value to recover the field identity it already knows.
Setting live authors can evaluate and union the inputs before any query starts.

Pass the field identity to the helper. Preserve shared identities for equivalent typed and custom
tags.

[Field identity](../../../../crates/fava/src/filter.rs#L123-L150) ·
[Setter preparation](../../../../crates/fava/src/filter.rs#L195-L235) ·
[Typed setters and custom tags](../../../../crates/fava/src/filter.rs#L288-L358) ·
[Live value conversion](../../../../crates/fava/src/values.rs#L37-L47)
