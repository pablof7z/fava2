# Routine publication updates walk unrelated history

An answer, newly routed destination, or stop can change the relays one event intends to reach.
The publication owner recalculates that set by opening the current state of every retained
publication, including other events and completed receipts. A stop can walk the same records
again to decide whether any other publication of that event is still unfinished. Restoring saved
state first collects the distinct event IDs and then walks the whole record list once per ID.
This is repeated work under the common records lock. The existing rule that completed receipts
remain inspectable means the amount of unrelated history can grow even when only one event is
being delivered. No run measured the time cost. [Restore](../../../../crates/fava-publications/src/lib.rs#L531-L549) ·
[Stop and projection](../../../../crates/fava-publications/src/lib.rs#L807-L873) ·
[User-approved event-local rule](../../../../docs/specs/publications.md#L1413-L1425)

**Advice.** Make this lookup local to the event's own publications. Recovery can group loaded
records by event in one pass. For routine changes, compare the cost of a small owner-local lookup
against the growing scan before adding a retained index. The intended relay set stays derived
from the publication records. The event cache keeps only its read-facing projection.
