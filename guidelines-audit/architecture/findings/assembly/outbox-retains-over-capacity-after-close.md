# The outbox map stays above its limit after routes close

**Confirmed from source and the existing test.** The map can exceed 1,000 keys while routes
hold those keys, as intended. The only trim runs after `open_for` discovers a previously
absent key. Ending the last lookup removes pending entries and leaves settled ones alone.
Opening a route whose keys are all present also skips trimming. After a large route closes,
its now-unpinned entries and per-key observation tasks can stay until a later route introduces
an unseen key. The capacity test causes precisely that later lookup before checking the count.
[When trimming runs](../../../../crates/routers/outbox/src/lib.rs#L162-L224) ·
[Lookup drop](../../../../crates/routers/outbox/src/lib.rs#L399-L422) ·
[Capacity test](../../../../crates/routers/outbox/src/lib.rs#L1063-L1100) ·
[Capacity design](../../../../docs/specs/routing.md#L871-L877)

**Keep or cut.** Decide when the bounded idle cache needs to reclaim released entries. If it
is meant to be bounded after demand ends, make the final lookup release also trim unpinned
entries. Reuse `evict_unused` and abort the collected observation tasks outside the map lock.
The existing exception for keys still named by an open route is needed.
