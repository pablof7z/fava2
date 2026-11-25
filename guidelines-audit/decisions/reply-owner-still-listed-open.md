---
audit_concern: Documentation
audit_crates: ["fava-event-builder"]
audit_subsystem: "Reply Construction"
audit_violation: documentation-drift
audit_summary: "Working notes reopen ownership of reply construction even though the event builder already has the helper."
audit_severity: Low
---

# The working questions still reopen the reply owner

The questions pad at revision 24 reopened reply construction. `fava-event-builder` already owns
event and key tagging and has the reply helper. Keep the unresolved repost and multi-relay hint
choices separate from the reply operation.

[Owner discussion](../../docs/specs/boundaries.md#assumptions) ·
[Current reply helper](../../crates/fava-event-builder/src/lib.rs) ·
[Construction specification](../../docs/specs/event-builder.md)
