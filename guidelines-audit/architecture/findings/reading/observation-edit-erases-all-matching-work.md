---
audit_concern: Unnecessary work
audit_crates:
  - fava-observations
audit_subsystem: Queries & Live State
audit_violation: unnecessary-work
audit_summary: "Editing one observation clears matching work for unrelated relay scopes."
audit_severity: Medium
---

# One observation edit forgets matching work for every relay scope

Editing one `fava-observations` context clears its entire 16,384-entry matching memory under the
registry lock. A filter edit clears it twice. Observations restricted to other relays must rematch
repeated events.

Measure repeated-event demand against context-local invalidation or removing the memory. Preserve
invalidation when admission changes.

[Context and capacity](../../../../crates/fava-observations/src/routing.rs#L52-L80) ·
[Registration edits](../../../../crates/fava-observations/src/routing.rs#L97-L179) ·
[Per-context lookup](../../../../crates/fava-observations/src/routing.rs#L182-L227) ·
[Registry lock](../../../../crates/fava-observations/src/lib.rs#L275-L289) ·
[Reason for the memory](../../../../docs/specs/observations.md#L589-L603)
