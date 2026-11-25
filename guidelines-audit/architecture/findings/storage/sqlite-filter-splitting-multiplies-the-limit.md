---
audit_concern: Contract
audit_crates:
  - fava-event-store-sqlite
audit_subsystem: Events & Storage
audit_violation: contract-mismatch
audit_summary: "Splitting a SQLite filter lets the backend return more rows than the original limit."
audit_severity: Medium
---

# A large SQLite filter can exceed its own limit

When SQLite splits a filter across statements, each part gets the original limit. The adapter
merges their results without reapplying that limit. `StoreBackend::read` reproduced the counts
below in memory at `c64ee034`. It stored IDs prefixed by big-endian `u32` values 1 and 60,000,
followed by 28 zero bytes, with timestamps matching the prefixes.

Apply the limit once across the original filter using the backend's unsplit ordering.
`EventCache::query` already applies its own final limit after admission. The existing split test has
no limit.

| One filter with `limit(1)` | Rows returned |
| --- | ---: |
| Exactly those two IDs | 1 |
| All similarly constructed IDs for `0..65_536` | 2 |

[Read contract](../../../../crates/fava-event-store/src/lib.rs#L26-L31) ·
[Split and combine](../../../../crates/event-store/sqlite/src/records.rs#L54-L100) ·
[Limit in each statement](../../../../crates/event-store/sqlite/src/records.rs#L171-L218) ·
[Logical limit](../../../../crates/fava-event-store/src/lib.rs#L429-L466) ·
[Current split test](../../../../crates/event-store/sqlite/src/records.rs#L801-L847)
