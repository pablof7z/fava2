---
audit_concern: Unnecessary work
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
