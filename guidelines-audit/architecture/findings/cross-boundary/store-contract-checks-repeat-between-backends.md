---
audit_concern: Duplicated policy
audit_crates: ["fava-event-store-memory", "fava-event-store-sqlite"]
audit_subsystem: "Backend Count Conformance"
audit_violation: duplicated-policy
audit_summary: "The memory and SQLite stores separately maintain the same count contract test."
audit_severity: Low
---

# Both event-store backends maintain a copy of the count rule test

`fava-event-store-memory` and `fava-event-store-sqlite` both assert counts of 0, 2, and 2 after the
same writes and deletion. Their rank cases overlap, but memory exercises an older superseded write
and SQLite checks the deletion marker's author.

Put the count case in one backend contract suite. Keep the distinct rank and transaction cases.

[Memory](../../../../crates/event-store/memory/src/lib.rs#L204-L275) ·
[SQLite](../../../../crates/event-store/sqlite/src/lib.rs#L361-L431) ·
[Backend count contract](../../../../crates/fava-event-store/src/lib.rs#L39-L43) ·
[Memory rank case](../../../../crates/event-store/memory/src/lib.rs#L310-L336) ·
[SQLite rank and marker case](../../../../crates/event-store/sqlite/src/lib.rs#L433-L462) ·
[Missing shared target](../../../decisions/store-conformance-claim.md) ·
[Documented common suite](../../../../docs/specs/event-store.md#L1433-L1438)
