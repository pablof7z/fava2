---
audit_concern: Contract
audit_crates: ["fava-event-store"]
audit_subsystem: "Cache Failure Reporting"
audit_violation: contract-mismatch
audit_summary: "Cache failures are discarded without the promised status counters."
audit_severity: Medium
---

# Cache failures leave no record

`fava-event-store` returns empty results on a failed read and drops failed writes, as requested.
Its promised status counters are absent, so an app cannot distinguish an empty cache from a
backend read error. Count failures at the shared cache if that reporting is still wanted. No
failure rate was measured.

[User decision](../../docs/EXPLICIT_REQUIREMENTS.md#L1319) ·
[Cache specification](../../docs/specs/event-store.md#L1289) ·
[Cache README](../../crates/fava-event-store/README.md#L61) ·
[Cache fields and write worker](../../crates/fava-event-store/src/lib.rs#L250) ·
[Stored read](../../crates/fava-event-store/src/lib.rs#L312)
