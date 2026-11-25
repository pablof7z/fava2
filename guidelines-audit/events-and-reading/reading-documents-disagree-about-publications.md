---
audit_concern: Documentation
audit_crates: ["fava-events", "fava-observations", "fava-event-store"]
audit_subsystem: "Pending Publication Visibility"
audit_violation: documentation-drift
audit_summary: "The observation docs describe a separate pending-publication read even though the current path uses the shared cache."
audit_severity: Low
---

# Reading documents describe two sources of pending publications

The observation spec and event-flow pad (revision 19) describe a separate publication read.
The current path puts pending and restored events in the same cache the observation queries.
The observation also delegates per-filter limits to that query. Keep the single read path in
both descriptions.

[Observation design text](../../docs/specs/observations.md#L728) ·
[User's offline publication example and superseded decision](../../docs/specs/events.md#L989) ·
[Events query](../../crates/fava-events/src/lib.rs#L158) ·
[Observation query](../../crates/fava-observations/src/lib.rs#L140)
[Publication restart](../../docs/specs/publications.md#storage-and-restart)
