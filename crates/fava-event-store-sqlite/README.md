# fava-event-store-sqlite

SQLite storage for event bodies, event–relay associations and fava-events-resolved metadata.
Construct `SqliteStoreBackend::open(path)` and wrap it in `fava_event_store::EventStore`.

This README describes the target. The current Rust adapter serializes complete records and
relationship facts as JSON, decodes them for reads/merges, and implements the broad `read_facts`
contract. That storage path is to be replaced; no schema change is implemented by this document.

Store already-parsed event fields in typed storage rather than a JSON record that must be
decoded each time it is read. IDs and public keys use their binary values. Keep event–relay
associations in a separate table; the time an event was observed on a relay belongs there,
never in the event's immutable `created_at`. Table names, column layouts and tag encoding are
implementation decisions, not a new public schema.

Body insertion and association addition are idempotent. Adding a relay need not load and decode
the old event or rewrite its full relay collection. Preserve signed bodies over unsigned copies,
allow same-ID signing upgrades, and never replace an observed relay time with an intention.

Maintain targeted access to the coordinate rank, author-scoped deletion targets and coordinate
deletion cutoffs supplied by fava-events. The adapter stores the chosen rank and resolved deletion
instructions; it does not choose a Nostr winner or interpret an incoming deletion event. Indexed
metadata and adapter-local acceleration avoid full deletion scans. An accelerator miss can fall
back on storage without blocking fava-relay or fava-publications on the fava-events decision.

fava-event-store-sqlite owns its transactions, prepared writes and grouping of queued physical work. These choices
do not impose chunks, timers or batch configuration on fava-events. Logical pending visibility belongs
to the surrounding cache and does not wait for a SQLite commit.

Eviction/removal of a body does not by itself erase retained coordinate/deletion metadata.
Neither supersession nor a view retaining an explicit ID creates an archival promise. The
logical cache excludes ephemeral records before this backend sees them, so this adapter has no
ephemeral-specific map or branch. Backend errors remain cache diagnostics through EventStore.
