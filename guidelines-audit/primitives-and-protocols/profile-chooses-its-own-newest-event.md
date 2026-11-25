---
audit_concern: Duplicated policy
audit_crates: ["fava-profile", "fava-events"]
audit_subsystem: "Profile Version Selection"
audit_violation: duplicated-policy
audit_summary: "The profile reader picks a second current event with an equal-time tie-breaker that differs from the shared read."
audit_severity: Medium
---

# Profile reading repeats the rule for choosing the newest event

`fava-profile` chooses a winner after the shared read has selected one. It uses the larger event
ID for same-time events, while the shared rule picks the smaller. The ordinary read usually
emits a single selected version, so a wrong visible profile was not reproduced. Keep selection
in the shared read and decoding in the protocol crate.

[Profile selection](../../crates/fava-profile/src/lib.rs#L46) ·
[Shared event rule](../../docs/specs/events.md#L1444) ·
[Profile subscription design](../../docs/specs/profile.md#L92) ·
[Group metadata read](../../crates/fava-simple-groups/src/reads.rs#L30)
