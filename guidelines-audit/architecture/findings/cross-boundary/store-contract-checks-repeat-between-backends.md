# Both event-store backends maintain a copy of the count rule test

**Confirmed test duplication.** The memory and SQLite backends each run a test named
`count_is_the_stored_events_without_coordinates_or_markers`. Both cases create an empty
backend, write two versions, then write a deletion event that removes one stored event.
Both assert counts of zero, two, and two. The expected behavior is a contract of the
trait. Each backend test also copies the event and deletion fixture construction.
[Memory](../../../../crates/event-store/memory/src/lib.rs#L204-L275) ·
[SQLite](../../../../crates/event-store/sqlite/src/lib.rs#L361-L431) ·
[Backend count contract](../../../../crates/fava-event-store/src/lib.rs#L39-L43)

The rank checks are also similar but protect different cases. Memory checks that writing
an older superseded record and removing the current record preserves the supplied rank.
SQLite uses a deletion event and also checks that the retained deletion marker is qualified
by author. Both assert that the latest rank survives removal and the removed ID no longer
reads back. A shared assertion could retain both cases. [Memory rank
case](../../../../crates/event-store/memory/src/lib.rs#L310-L336) ·
[SQLite rank and marker case](../../../../crates/event-store/sqlite/src/lib.rs#L433-L462)

**Advice.** When restoring the documented store contract checks, move the shared count case into
one test-support suite that takes a backend. Keep backend-specific setup and SQLite transaction
checks local. The separate finding about the absent conformance target explains why existing
documentation should already be corrected. [Missing shared
target](../../../decisions/store-conformance-claim.md) ·
[Documented common suite](../../../../docs/specs/event-store.md#L1433-L1438)
