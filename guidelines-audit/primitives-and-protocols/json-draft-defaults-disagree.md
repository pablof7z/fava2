---
audit_concern: Documentation
audit_crates: ["fava-event-builder"]
audit_subsystem: "JSON Draft Parsing"
audit_violation: contract-mismatch
audit_summary: "Draft parsing accepts omitted tags and content but rejects explicit null despite the documented unset rule."
audit_severity: Low
---

# The event draft guide gives two answers for explicit null values

Draft JSON treats `null` as unset on optional fields such as kind, but rejects it for tags and
content. Omission works and the serialized defaults are `[]` and `""`. Document the actual
contract or handle explicit null in the same parser if it should also select those defaults.

[Parsing rule in the spec](../../docs/specs/event-builder.md#L197) ·
[Public parser](../../crates/fava-event-builder/src/lib.rs#L263) ·
[Exact output test](../../crates/fava-event-builder/src/tests.rs#L161)
