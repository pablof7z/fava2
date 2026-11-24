# Event admission copies relay sets it already owns

**Confirmed from the call path.** The event worker receives an owned `EventWithRelays`. It clones
the record to pass it to verification, which consumes its argument and returns the admitted record.
The only remaining purpose of the original is to give the verification lookup its ID. Later the
worker clones the admitted record again to construct the published change. It retains only the
event pointer from the admitted record for the continuation. Each copy clones the whole relay set.
[Verification call](../../../../crates/fava-events/src/lib.rs#L222-L239) ·
[Verification ownership](../../../../crates/fava-events/src/verify.rs#L15-L33) ·
[Change and continuation](../../../../crates/fava-events/src/lib.rs#L298-L310)

This is separate from retaining a contribution in the cache and handing a change to observers.
Those are separate consumers. Both copies here occur before that fan-out, on the arrival path.
Their measured share of the worker's cost is unknown.

**Keep or cut.** Capture the small event ID before verification and move the owned record through
verification and into the change. Take the continuation's shared event pointer before the final
move. Keep the same cache and observer interface. A before-and-after allocation run can establish
whether this matters for current workloads.
