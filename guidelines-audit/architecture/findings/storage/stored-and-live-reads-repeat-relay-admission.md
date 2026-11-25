---
audit_concern: Duplicated policy
audit_crates:
  - fava-event-store
  - fava-observations
audit_subsystem: Events & Storage
audit_violation: duplicated-policy
audit_summary: "Stored and live reads separately decide whether confirmed or intended relays qualify an event."
audit_severity: Medium
---

# Stored and live reads have separate relay admission rules

`fava-event-store` and `fava-observations` separately admit events when confirmed or current
intended relays intersect the request. The predicates agree today, but changing one can make live
and stored reads disagree.

Put the pure decision in a shared owner such as `fava-event-model`. Keep previously seen
confirmations and other live selection state with `fava-observations`.

[Agreed rule](../../../../docs/specs/event-store.md#L921-L930) ·
[Stored check](../../../../crates/fava-event-store/src/lib.rs#L434-L445) ·
[Live check](../../../../crates/fava-observations/src/selection.rs#L220-L230) ·
[Live membership](../../../../crates/fava-observations/src/selection.rs#L152-L186) ·
[Approved behavior](../../../../docs/specs/observations.md#L326-L337)
