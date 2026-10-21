# fava-event-store-sqlite

SQLite storage for event bodies, event–relay associations and fava-events-resolved metadata.
Construct `SqliteStoreBackend::open(path)` and wrap it in `fava_event_store::EventStore`.

The adapter stores additive body records, compact coordinate state and exact author-qualified
ID-deletion markers. `latest` reads one coordinate; `is_deleted` checks the in-memory marker
index loaded at opening, without a database read or decoding deletion events.

Body records still use JSON. Parsed typed event storage and a separate event–relay association
table remain a later storage change. The record's relay observation time is separate from the
event's immutable `created_at`.

Body updates preserve signed bodies over unsigned copies, permit same-ID signing upgrades and
merge relay associations. An intention never replaces an observed relay time.

Maintain targeted access to the coordinate rank, author-scoped deletion targets and coordinate
deletion cutoffs supplied by fava-events. The adapter stores the chosen rank and resolved deletion
instructions; it does not choose a Nostr winner or interpret an incoming deletion event. Indexed
metadata and adapter-local acceleration avoid full deletion scans. An accelerator miss can fall
back on storage without blocking fava-relay or fava-publications on the fava-events decision.

fava-event-store-sqlite owns its transactions, prepared writes and grouping of queued physical work. These choices
do not impose chunks, timers or batch configuration on fava-events. Logical pending visibility belongs
to the surrounding cache and does not wait for a SQLite commit.

Eviction/removal of a body does not by itself erase retained coordinate/deletion metadata.
Neither replacement nor a view retaining an explicit ID creates an archival promise. The
logical cache excludes ephemeral records before this backend sees them, so this adapter has no
ephemeral-specific map or branch. Backend errors remain cache diagnostics through EventStore.
