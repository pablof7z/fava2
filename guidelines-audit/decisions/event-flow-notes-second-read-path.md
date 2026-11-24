# The event-flow pad gives publication records a second read path

The local loose-ends pad links to the event-flow pad as current. That pad still says a
query reads unfinished publications separately and that `fava-observations` applies
per-filter backfill limits after asking `fava-events` for an unrestricted answer. Current
code sends restored unfinished events into the shared cache before routers and delivery start.
`fava-observations` passes its filters and relay restrictions to the shared query, and the
cache returns the limited results. Following the old explanation would put two sources and
two decision points back in a path that was deliberately reduced to one.
[Current startup](../../crates/fava/src/lib.rs) · [Current observation query](../../crates/fava-observations/src/lib.rs) ·
[Current cache query](../../crates/fava-event-store/src/lib.rs) ·
[Publication restart rules](../../docs/specs/publications.md#storage-and-restart)

**Local evidence.** `pads/loose-ends`, revision 120, calls `pads/event-flow` “Current event
flow.” Revision 19 of the latter says `fava-events` queries “its installed cache and all
unfinished publications” while `fava-observations` applies “per-filter limits.”

**Advice.** Point the backlog at the owning documents for current behavior. Keep the pad's
historical performance runs with their original workload while dating the old explanation.
Live and stored read behavior can then be checked against the same account of ownership.
