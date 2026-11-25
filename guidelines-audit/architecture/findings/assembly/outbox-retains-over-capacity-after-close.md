---
audit_concern: Lifetime and state
audit_crates: ["fava-router-outbox"]
audit_subsystem: "Relay Assignment Cache"
audit_violation: split-state
audit_summary: "Closing routes can leave unpinned entries and tasks above the outbox cache limit."
audit_severity: Medium
---

# The outbox map stays above its limit after routes close

The map may exceed 1,000 keys while routes use them. It trims only when a route introduces an unseen
key. After a large route closes, unpinned settled entries and observation tasks can remain above the
limit. The capacity test opens another key before checking.

If the idle cache must be bounded on release, run `evict_unused` then and abort collected tasks
outside the map lock. Keep open-route entries.

[When trimming runs](../../../../crates/routers/outbox/src/lib.rs#L162-L224) ·
[Lookup drop](../../../../crates/routers/outbox/src/lib.rs#L399-L422) ·
[Capacity test](../../../../crates/routers/outbox/src/lib.rs#L1063-L1100) ·
[Capacity design](../../../../docs/specs/routing.md#L871-L877)
