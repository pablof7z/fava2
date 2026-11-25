---
audit_concern: Duplicated policy
audit_crates:
  - fava-observations
audit_subsystem: Queries & Live State
audit_violation: duplicated-policy
audit_summary: "Plain and composed observations compute the same witness count and timestamp bounds independently."
audit_severity: Low
---

# Mapped observations compute event counts and times in two places

Plain and composed mapped observations independently compute `Seen`'s count, newest time, and oldest
time. Both require distinct event witnesses; the plain path deduplicates values on insertion and the
composed path keeps a witness map.

Share the statistic updates in `fava-observations` without forcing either input to use the other's
deduplication structure.

[Plain accumulation](../../../../crates/fava-observations/src/mapped.rs#L170-L190) ·
[Plain output and witness projection](../../../../crates/fava-observations/src/mapped.rs#L213-L246) ·
[Witness aggregation](../../../../crates/fava-observations/src/mapped.rs#L23-L39) ·
[Composed consumer](../../../../crates/fava/src/live_query/compose.rs#L10-L24)
