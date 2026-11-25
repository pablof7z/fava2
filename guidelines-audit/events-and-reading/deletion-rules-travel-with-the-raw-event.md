---
audit_concern: Responsibility
audit_crates: ["fava-events", "fava-event-model", "fava-event-store", "fava-event-store-memory", "fava-event-store-sqlite"]
audit_subsystem: "Deletion Marker Ownership"
audit_violation: srp
audit_summary: "Storage interprets raw deletion events to decide marker edits that belong to the event operation."
audit_severity: High
---

# Storage interprets a deletion again

`fava-events` chooses which held events a deletion removes. The write sends a raw deletion
event, so the shared cache and both storage backends decode its targets and decide marker
changes again. Pass concrete marker edits through the existing write. Preserve the accepted undo
trade-off when multiple deletions cover one marker.

[Shared change and parser](../../crates/fava-event-model/src/lib.rs#L63) ·
[Event worker's decision](../../crates/fava-events/src/lib.rs#L271) ·
[Pending writes](../../crates/fava-event-store/src/lib.rs#L157) ·
[Memory writes](../../crates/event-store/memory/src/lib.rs#L44) ·
[SQLite writes](../../crates/event-store/sqlite/src/lib.rs#L181) ·
[Current store design](../../docs/specs/event-store.md#L1291) ·
[Current storage write shape](../../docs/specs/event-store.md#L999) ·
[User decision to fold the types](../../docs/specs/events.md#L1012) ·
[Known undo trade-off](../../docs/specs/events.md#L1185)
