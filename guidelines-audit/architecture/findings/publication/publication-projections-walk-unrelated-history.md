---
audit_concern: Unnecessary work
audit_crates: ["fava-publications"]
audit_subsystem: "Intended Relay Projection"
audit_violation: unnecessary-work
audit_summary: "Routine receipt updates scan unrelated publication history to derive one event's intended relays."
audit_severity: Medium
---

# Routine publication updates walk unrelated history

An answer, route change, or stop recomputes one event's intended relays from all retained receipts
under the records lock. Stop can scan again for unfinished siblings, and restore walks the full list
per event ID. Completed history increases each scan.

Group restored records once and scope routine lookups to the event. Keep intended relays derived
from publications and the cache's copy a read projection.

[Restore](../../../../crates/fava-publications/src/lib.rs#L531-L549) ·
[Stop and projection](../../../../crates/fava-publications/src/lib.rs#L807-L873) ·
[User-approved event-local rule](../../../../docs/specs/publications.md#L1413-L1425)
