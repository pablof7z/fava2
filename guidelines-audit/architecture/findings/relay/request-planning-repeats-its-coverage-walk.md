---
audit_concern: Unnecessary work
audit_crates:
  - fava-relay
audit_subsystem: Request Coverage
audit_violation: duplicated-policy
audit_summary: "The planner and replacement check independently walk the same filter remainder."
audit_severity: Low
---

# Request planning repeats its coverage walk

`fava-relay`'s planner and replacement check both walk candidates, subtract overlaps and stop when
nothing remains. The planner separately prefers a single full cover.

Share the remainder walk. Keep the planner's full-cover preference and the existing time-window and
limit rules.

[Replacement coverage walk](../../../../crates/fava-relay/src/requests.rs#L40-L55) ·
[Planning coverage walk](../../../../crates/fava-relay/src/requests.rs#L245-L297) ·
[Replacement caller](../../../../crates/fava-relay/src/requests.rs#L480-L495)
