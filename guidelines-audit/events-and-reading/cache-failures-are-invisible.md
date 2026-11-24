# Cache failures leave no record

**Source-confirmed gap.** A failed event read looks like an empty cache. The user explicitly chose
that behavior and assigned any reporting to the cache's own status. Both the cache specification
and its README say failures are counted. The implementation drops a storage read error while
building the answer, and drops a storage write error before clearing the pending write. The shared
cache has no counter or status for those errors.
[User decision](../../docs/EXPLICIT_REQUIREMENTS.md#L1319)
[Cache specification](../../docs/specs/event-store.md#L1289)
[Cache README](../../crates/fava-event-store/README.md#L61)
[Cache fields and write worker](../../crates/fava-event-store/src/lib.rs#L250)
[Stored read](../../crates/fava-event-store/src/lib.rs#L312)

An empty timeline can therefore mean the cache has no events or that its backend failed. A failed
write can also make an event briefly readable and later absent. Losing cached data on a persistence
error is an explicit choice. The gap is the promised way to distinguish failure from a normal
empty result. This is a code finding and has no measured failure rate.

**Advice.** Keep empty query results and discard failed writes as agreed. Check whether the user
still wants cache status. If so, count errors once where the shared cache receives them, and verify
the behavior using a backend that deliberately returns an error. Avoid giving each caller its own
reporting or recovery path. This serves principles I and II.
