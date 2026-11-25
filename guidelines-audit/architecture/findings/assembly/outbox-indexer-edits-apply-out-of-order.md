---
audit_concern: Lifetime and state
audit_crates: ["fava-router-outbox"]
audit_subsystem: "Indexer Subscription Lifecycle"
audit_violation: split-state
audit_summary: "Indexer changes can install work for a relay that a later change removed."
audit_severity: Medium
---

# Outbox indexer edits can leave network work for a removed relay

An indexer add can update the list, pause, and start lookup work after a newer remove has returned.
`Lookup::conclude_if_answered` can likewise check the old list and conclude after a new indexer
joins.

Let `fava-router-outbox` check that subscriptions and conclusions still match the current list when
installing them. Start and drop work outside its lock.

[List update and later application](../../../../crates/routers/outbox/src/lib.rs#L113-L154) ·
[Search and removal](../../../../crates/routers/outbox/src/lib.rs#L347-L377) ·
[Runtime edit contract](../../../../crates/routers/outbox/src/lib.rs#L68-L89) ·
[Decision and later write](../../../../crates/routers/outbox/src/lib.rs#L379-L396) ·
[Expected completion](../../../../docs/specs/routing.md#L943-L950)
