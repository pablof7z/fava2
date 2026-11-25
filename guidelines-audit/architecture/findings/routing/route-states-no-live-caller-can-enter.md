---
audit_concern: Unnecessary work
audit_crates:
  - fava-routing
audit_subsystem: Route Registration
audit_violation: too-complex
audit_summary: "Route registration guards against double start and mid-refresh closure that its ownership prevents."
audit_severity: Low
---

# Route transitions guard against states the code cannot enter

The only two `Registration::start` callers are partitioned by the one-time install. `closed` is set
only by drop, which cannot run while start or a refresh holds an `Arc`. Work is installed once and
taken only at drop. The refresh race is real even though the double-start and mid-refresh close
branches are unreachable.

Remove the unreachable branches while preserving work outside the lock, cancellation on drop, and
the refresh counter.

[Starting guard](../../../../crates/fava-routing/src/lib.rs#L251-L266) ·
[Both callers](../../../../crates/fava-routing/src/lib.rs#L481-L543) ·
[Start, refresh and drop](../../../../crates/fava-routing/src/lib.rs#L251-L404) ·
[Existing lifetime test](../../../../crates/fava-routing/src/tests.rs#L424-L451) ·
[Separate outbox ownership finding](../../../connections-and-delivery/outbox-keeps-fava-alive.md)
