---
audit_concern: Duplicated policy
audit_crates:
  - fava-observations
audit_subsystem: Queries & Live State
audit_violation: unnecessary-work
audit_summary: "Observation backfill reapplies filters to fresh events already selected by the cache."
audit_severity: Low
---

# Observation backfill repeats the cache's filter decision

`fava-observations` merges fresh cache results with held events before filtering both. The fresh
result already passed `fava-event-store`'s limited query. Held-ID and live rows still need matching.
Runtime cost was not measured.

Keep source identity until selection so only held and live records need another match. Preserve the
existing version and expiry decisions.

[Cache's final filter pass](../../../../crates/fava-event-store/src/lib.rs#L421-L475) ·
[Owner's event query](../../../../crates/fava-events/src/lib.rs#L158-L176) ·
[Joining fresh and held reads](../../../../crates/fava-observations/src/lib.rs#L290-L308) ·
[Second predicate pass](../../../../crates/fava-observations/src/selection.rs#L41-L97) ·
[Backfill and live responsibility](../../../../docs/specs/observations.md#L599-L618)
