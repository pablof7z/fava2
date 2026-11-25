---
audit_concern: Duplicated policy
audit_crates: ["fava-event-builder"]
audit_subsystem: "Semantic Tag Insertion"
audit_violation: duplicated-policy
audit_summary: "Semantic tag helpers repeat the event builder's existing insertion rule."
audit_severity: Medium
---

# Event construction repeats one tag insertion rule

The mention, public-key, and event-tag helpers repeat `tag_unless_referenced`'s check and append.
Their predicates agree today.

Use that operation for semantic tags. Preserve the exact rows supplied to raw setters and incoming
events.

[Existing insertion operation](../../../../crates/fava-event-builder/src/lib.rs#L479-L494) ·
[Mention setter](../../../../crates/fava-event-builder/src/lib.rs#L569-L588) ·
[Key and event tag setters](../../../../crates/fava-event-builder/src/lib.rs#L609-L642) ·
[User examples](../../../../docs/specs/event-builder.md#L55-L60) ·
[Semantic and raw behavior](../../../../docs/specs/event-builder.md#L499-L502)
