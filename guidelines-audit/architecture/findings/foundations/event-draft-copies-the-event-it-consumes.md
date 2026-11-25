---
audit_concern: Unnecessary work
audit_crates: ["fava-event-builder"]
audit_subsystem: "Owned Draft Conversion"
audit_violation: unnecessary-work
audit_summary: "Converting an owned event into a draft clones its tags and content."
audit_severity: Low
---

# An owned event is copied when it becomes a draft

`From<Event>` calls the borrowed conversion, cloning tags and content from the event it consumes.
Both conversions clear author, time, ID, and signature when deriving a fresh event.

Move tags and content for `Signer::sign(event)`. Keep copying for `Signer::sign(&event)`, whose
caller retains the original.

[Both conversions](../../../../crates/fava-event-builder/src/lib.rs#L288-L306) ·
[Owned tag storage and extraction](../../../../crates/fava-primitives/src/tag.rs#L221-L240) ·
[Public signing convenience](../../../../crates/fava-signer/src/lib.rs#L47-L72) ·
[User's rule and agent choice](../../../../docs/specs/event-builder.md#L406-L413)
