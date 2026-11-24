# Storage interprets a deletion again

**Boundary tension.** fava-events decides which held events a deletion removes. The shared event
model parses the deletion's targets. The write carries the deletion event and the known IDs to
remove, so fava-event-store, fava-event-store-memory and fava-event-store-sqlite each call the same
parser again to work out which records to keep for future arrivals. They also each apply the rule
for what to clear when the publication of a deletion is stopped.
[Shared change and parser](../../crates/fava-event-model/src/lib.rs#L63)
[Event worker's decision](../../crates/fava-events/src/lib.rs#L271)
[Pending writes](../../crates/fava-event-store/src/lib.rs#L157)
[Memory writes](../../crates/event-store/memory/src/lib.rs#L44)
[SQLite writes](../../crates/event-store/sqlite/src/lib.rs#L181)

The parser is already shared. The extra knowledge is in the storage interface, which requires a
backend to know that a raw Nostr deletion carries target markers and how undo should affect them.
The main store design calls those markers already interpreted. A more specific entry documents
why the current write carries the event instead, and the user asked to fold two change types into
one. Clearing a marker when another deletion covers it is an acknowledged accuracy trade-off.
[Current store design](../../docs/specs/event-store.md#L1291)
[Current storage write shape](../../docs/specs/event-store.md#L999)
[User decision to fold the types](../../docs/specs/events.md#L1012)
[Known undo trade-off](../../docs/specs/events.md#L1185)

**Advice.** Keep one change whenever it serves both callers. See if the owning event operation can
supply the concrete marker edits inside that change, leaving backends to apply edits with their own
storage tools. The aim is to remove knowledge and repeated work, with no additional delivery path
or heavier deletion accuracy requirement. This serves principles II and IV.
