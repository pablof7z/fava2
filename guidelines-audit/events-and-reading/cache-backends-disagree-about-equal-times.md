# Storage choice can change which same-time events appear

**Source-confirmed contract mismatch.** The cache backend interface specifies newest time first
and event ID ascending for ties. fava-event-store-memory uses that order before taking the limit.
fava-event-store-sqlite intentionally aligns tied times with the order rows were inserted so an
existing index can serve the limit cheaply. The shared cache then sorts the records it received
by time and ID. Sorting later cannot recover records already left out by the backend.
[Backend contract](../../crates/fava-event-store/src/lib.rs#L16)
[Memory ordering](../../crates/event-store/memory/src/lib.rs#L127)
[SQLite ordering](../../crates/event-store/sqlite/src/records.rs#L171)
[Final cache ordering](../../crates/fava-event-store/src/lib.rs#L421)
[Documented SQLite performance trade-off](../../docs/specs/event-store.md#L969)

For example, save two notes with the same timestamp, the lower ID first. Ask for one of them. The
memory backend selects the lower ID. The SQLite backend selects the later inserted row. The user
already accepted short results when extra screening excludes some candidates. Equal-time ordering
is a distinct issue because the candidates themselves differ.

**Advice.** Decide which part of the ordering is a requirement. If only the order of the returned
records matters, state where tied records can differ and remove the stronger backend promise. If
the same readable answer is required across stores, verify a two-note, one-result case and measure
a single ordering policy before changing the index arrangement. This serves principles I, II and IV.
