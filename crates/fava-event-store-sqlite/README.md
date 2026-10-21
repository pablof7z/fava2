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

`write` applies each supplied update in one transaction, including explicit body removals.
The adapter stores chosen ranks and interpreted deletion instructions. Removing a body leaves
retained coordinate/deletion metadata intact. Named-ID reads use point queries; other filter
reads evaluate retained records without applying result limits.
