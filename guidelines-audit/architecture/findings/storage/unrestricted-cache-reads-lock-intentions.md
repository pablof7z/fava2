# Cache reads use the intentions lock even without a relay restriction

**Confirmed from source.** `EventStore::query` takes the lock holding current intended relays
before it loops over the filters and their candidate records. For a read without a relay restriction,
the admission condition succeeds without looking at the locked data. The read still holds the lock
through its matching, coordinate checks, and limit selection. Ordered intention updates from
fava-events need this same lock. Exact ID lookups from the event worker also call the unrestricted
query.
[Query loop](../../../../crates/fava-event-store/src/lib.rs#L429-L466) ·
[Intention writer](../../../../crates/fava-event-store/src/lib.rs#L534-L544) ·
[Worker's exact read](../../../../crates/fava-events/src/lib.rs#L222-L234)

A restricted read needs a consistent view of which intended relays currently qualify. An
unrestricted read has no reason to await or block updates to that data. No run measured lock
wait or its effect on current workloads.

**Keep or cut.** Acquire the projection only for a restricted read, keeping the same candidate
loop and the same shared admission rule. Measure before introducing any more detailed locking or
another cache.
