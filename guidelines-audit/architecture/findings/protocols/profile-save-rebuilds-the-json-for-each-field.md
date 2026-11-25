---
audit_concern: Unnecessary work
audit_crates: ["fava-profile"]
audit_subsystem: "Profile Field Reconciliation"
audit_violation: unnecessary-work
audit_summary: "Saving a profile reparses and rewrites its JSON separately for each missing field tag."
audit_severity: Medium
---

# Saving a profile rebuilds its JSON for each field that needs a tag

`fava-profile` parses the complete JSON on entry, then `get` and `set` reparse it for every field
missing a tag. Eight non-null fields in a JSON-only profile produce seventeen parses and eight
writes. Counts were read from source, not timed.

Reconcile fields once per object, preserving profile precedence and untouched rows. Leave event
construction with the builder.

[Field lookup and write](../../../../crates/fava-profile/src/lib.rs#L207-L240) ·
[Exit synchronization](../../../../crates/fava-profile/src/lib.rs#L247-L269) ·
[Profile synchronization policy](../../../../docs/specs/profile.md#L114-L120) ·
[Name lookup](../../../../crates/fava-profile/src/lib.rs#L272-L299) ·
[Conversion to a generic event draft](../../../../crates/fava-profile/src/lib.rs#L141-L146)
