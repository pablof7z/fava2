---
audit_concern: Unnecessary work
audit_crates: ["fava-simple-groups", "fava-nip51"]
audit_subsystem: "Private Relay List Editing"
audit_violation: unnecessary-work
audit_summary: "A group edit serializes a full private list after each intermediate row change."
audit_severity: Medium
---

# One private group edit serializes every intermediate list

`fava-simple-groups` edits private lists one relay row at a time. Each edit makes `fava-nip51`
clone and serialize the whole current list; only the last plaintext gets encrypted. Three new rows
on a ten-row list serialize eleven, twelve, and thirteen rows.

Stage one plaintext per edit batch in `fava-nip51`. Preserve row matching, order, and unreadable-row
behavior.

[Group private edits](../../../../crates/fava-simple-groups/src/list.rs#L38-L51) ·
[List private edits](../../../../crates/fava-nip51/src/lib.rs#L132-L168) ·
[Pending content replacement](../../../../crates/fava-event-builder/src/lib.rs#L569-L587) ·
[Saved-group row design](../../../../docs/specs/protocols.md#L1298-L1304) ·
[Private row order and preservation](../../../../docs/specs/nip51.md#L151-L185)
