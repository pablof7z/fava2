---
audit_concern: Unnecessary work
audit_crates:
  - fava-events
audit_subsystem: Events & Storage
audit_violation: unnecessary-work
audit_summary: "Event admission clones the relay set twice before cache and observer delivery."
audit_severity: Low
---

# Event admission copies relay sets it already owns

`fava-events` clones an owned `EventWithRelays` for verification while keeping its original ID,
then clones the admitted record for a change while retaining only the event pointer. Both copies
duplicate the relay set before cache and observer fan-out.

Capture the ID and shared event pointer, then move the record through verification and into the
change.

[Verification call](../../../../crates/fava-events/src/lib.rs#L222-L239) ·
[Verification ownership](../../../../crates/fava-events/src/verify.rs#L15-L33) ·
[Change and continuation](../../../../crates/fava-events/src/lib.rs#L298-L310)
