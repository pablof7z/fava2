---
audit_concern: Unnecessary work
audit_crates:
  - fava-event-store-sqlite
audit_subsystem: Events & Storage
audit_violation: unnecessary-work
audit_summary: "SQLite rebuilds the entire event when removal only needs its row number and tag index keys."
audit_severity: Low
---

# A SQLite removal reconstructs the entire event

`fava-event-store-sqlite` reconstructs all event fields and creates a prepared matcher when removal
only needs the row number and tag index keys. Expiry, deletion, and stopping an unpublished event
all take this path.

Read only the row number and indexable tag data. Reuse the tag rule from insertion. An extra SQLite
index would also affect writes.

[Full rebuild](../../../../crates/event-store/sqlite/src/records.rs#L233-L281) ·
[Index key extraction](../../../../crates/fava-primitives/src/filter.rs#L246-L275) ·
[Write and stop callers](../../../../crates/event-store/sqlite/src/lib.rs#L237-L263) ·
[Physical storage design](../../../../docs/specs/event-store.md#L1347-L1363)
