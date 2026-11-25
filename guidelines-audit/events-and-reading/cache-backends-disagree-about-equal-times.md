---
audit_concern: Contract
audit_crates: ["fava-event-store", "fava-event-store-memory", "fava-event-store-sqlite"]
audit_subsystem: "Backend Result Ordering"
audit_violation: contract-mismatch
audit_summary: "Memory and SQLite can return different events for a limited query over equal timestamps."
audit_severity: Medium
---

# Storage choice can change which same-time events appear

Memory breaks equal timestamps by ascending event ID, as the backend contract says. SQLite breaks
them by newest insertion to use its index. With two equal-time events and limit one, a later cache
sort cannot recover the event the backend excluded. Decide whether identical results are required
across backends and check the two-event case before changing the index.

[Backend contract](../../crates/fava-event-store/src/lib.rs#L16) ·
[Memory ordering](../../crates/event-store/memory/src/lib.rs#L127) ·
[SQLite ordering](../../crates/event-store/sqlite/src/records.rs#L171) ·
[Final cache ordering](../../crates/fava-event-store/src/lib.rs#L421) ·
[Documented SQLite performance trade-off](../../docs/specs/event-store.md#L969)
