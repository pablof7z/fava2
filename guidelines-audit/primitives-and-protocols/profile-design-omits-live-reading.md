---
audit_concern: Documentation
audit_crates: ["fava-profile"]
audit_subsystem: "Live Profile Reads"
audit_violation: documentation-drift
audit_summary: "The profile design omits the dependencies already used by the public live read."
audit_severity: Low
---

# The profile design still describes a module without live reading

The main profile design says the crate has no live querying dependency. Its manifest and public
API use `fava` and `fava-live`. Describe what the profile crate selects and decodes, and leave
delivery and version selection with the ordinary read.

[Design text](../../docs/specs/profile.md#L130) ·
[Live reading decision](../../docs/specs/profile.md#L92) ·
[Actual dependencies](../../crates/fava-profile/Cargo.toml#L9) ·
[Public operation](../../crates/fava-profile/src/lib.rs#L18)
