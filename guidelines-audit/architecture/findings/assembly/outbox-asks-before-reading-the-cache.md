---
audit_concern: Unnecessary work
audit_crates: ["fava-router-outbox"]
audit_subsystem: "Relay List Lookup"
audit_violation: unnecessary-work
audit_summary: "Outbox starts indexer subscriptions before checking stored relay lists."
audit_severity: Medium
---

# Outbox asks indexers before reading the lists it already has

`fava-router-outbox` starts indexer searches for keys absent from its map before reading their
stored relay lists. A stored list can answer immediately and still incur an indexer subscription.
The existing mock case exercises a network lookup; the stored-list path was only traced.

Read the ordinary held observation first. Start indexer subscriptions only for unresolved keys.

[Open order](../../../../crates/routers/outbox/src/lib.rs#L162-L217) ·
[What the search starts](../../../../crates/routers/outbox/src/lib.rs#L347-L363) ·
[Synchronous initial observation](../../../../crates/fava-observations/src/lib.rs#L108-L116) ·
[Cache-first design](../../../../docs/specs/routing.md#L878-L889) ·
[Existing mock-server case](../../../../crates/routers/outbox/src/lib.rs#L835-L887)
