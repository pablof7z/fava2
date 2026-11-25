---
audit_concern: Duplicated policy
audit_crates:
  - fava-feed
audit_subsystem: Subscriptions & Feeds
audit_violation: split-state
audit_summary: "A separate paging-state scan can publish an older boundary after a newer one."
audit_severity: Medium
---

# The feed publishes a boundary from a separate read of the same paging state

`fava-feed` recomputes its boundary separately from relay rows, even for ordinary event arrivals.
Multiple watchers can publish a boundary computed from older state after a newer one. `load_older`
recomputes before asking relays, so this race affects the public boundary. Runtime cost and ordering
were not measured.

Publish one ordered set of paging facts and derive the row and boundary views from it. Preserve the
distinction between a combined relay row and eligible individual heads.

[Row derivation](../../../../crates/fava-feed/src/lib.rs#L181-L195) ·
[Progress and connection watchers](../../../../crates/fava-feed/src/lib.rs#L489-L520) ·
[Feed event path](../../../../crates/fava-feed/src/lib.rs#L446-L462) ·
[Revision and boundary publication](../../../../crates/fava-feed/src/lib.rs#L1736-L1768)
