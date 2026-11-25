---
audit_concern: Responsibility
audit_crates: ["fava", "fava-observations", "fava-events"]
audit_subsystem: "Queries & Live State"
audit_violation: srp
audit_summary: "The old cache-off plan would make event persistence depend on current readers instead of limiting cache bypass to the read."
audit_severity: Medium
---

# The old cache-off plan sends a read rule into storage

The old cache-off plan makes event storage depend on matching active reads. `skip_cache()`
instead tells the observation to skip its initial stored read while continuing to receive
arrivals. Keep admission independent of which reads have opened and describe that behavior in
the old plan.

[Old cache-off verdict](../../docs/notes/open-questions.md#1-a-cache-off-scope-does-it-still-write-to-the-cache) ·
[Old guide](../../docs/internals/architecture-overview.md#2-a-scope-is-one-operations-context) ·
[Current scope, A28](../../docs/specs/scope.md#assumptions) ·
[Current subscription builder](../../crates/fava/src/lib.rs)
