---
audit_concern: Documentation
audit_crates: ["fava-live"]
audit_subsystem: "Change Cursor Cloning"
audit_violation: documentation-drift
audit_summary: "The spec gives conflicting accounts of whether cloned cursors retain a pending wake."
audit_severity: Low
---

# The live-value spec tells readers opposite things about copied waits

The spec says both that a cloned change cursor starts caught up and that it retains a pending
wake. The implementation retains the wake independently for each clone. A newly created cursor
starts at the current value, as does a copied value view. Document those operations separately.

[Conflicting assumption](../../docs/specs/live-values.md#L474) ·
[Main change-signal description](../../docs/specs/live-values.md#L501) ·
[Public example](../../crates/fava-live/src/lib.rs#L615) ·
[View copy](../../crates/fava-live/src/lib.rs#L841)
