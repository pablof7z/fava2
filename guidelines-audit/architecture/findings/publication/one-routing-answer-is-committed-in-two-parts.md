---
audit_concern: Lifetime and state
audit_crates: ["fava-publications"]
audit_subsystem: "Route Receipt Updates"
audit_violation: split-state
audit_summary: "Publication saves destinations and completion from one route snapshot separately."
audit_severity: Medium
---

# One routing answer is saved in two parts

`fava-publications` saves destinations and notifies readers before saving completion from the same
route answer. Readers can see an intermediate receipt. If the second save fails, reopen can route
again despite already having all destinations.

Commit destinations and completion from one route snapshot together. Keep earlier partial answers
useful while routing is still open.

[One route snapshot](../../../../crates/fava-publications/src/lib.rs#L1145-L1165) ·
[Each save wakes separately](../../../../crates/fava-publications/src/lib.rs#L777-L835) ·
[One source reports destinations and completion](../../../../docs/specs/publications.md#L1819-L1832) ·
[routers that mark a still-growing result complete](../../../connections-and-delivery/a-running-publication-can-miss-new-relays.md)
