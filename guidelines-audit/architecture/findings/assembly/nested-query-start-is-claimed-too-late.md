---
audit_concern: Lifetime and state
audit_crates: ["fava"]
audit_subsystem: "Nested Query Startup"
audit_violation: split-state
audit_summary: "Concurrent readers can start the same nested query before either registers it."
audit_severity: Medium
---

# Two readers can start the same nested query before either retains it

A nested query releases the registry lock between checking its key and starting observations and
relay demand. Two callers can both start; dropping the duplicate after insertion cannot undo
initial callbacks or demand.

Claim the start before opening work. Allow other keys to start recursively and keep user callbacks
outside the registry lock.

[First check, start and second check](../../../../crates/fava/src/live_query.rs#L521-L585) ·
[Actual subscription startup](../../../../crates/fava/src/live_query.rs#L188-L238) ·
[Derived view computation can overlap](../../../../crates/fava-live/src/derived.rs#L163-L183) ·
[One start per operation](../../../../docs/specs/fava.md#L1247-L1251)
