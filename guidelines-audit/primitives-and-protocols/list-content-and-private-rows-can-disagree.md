---
audit_concern: Lifetime and state
audit_crates: ["fava-nip51", "fava-event-builder"]
audit_subsystem: "Private List Editing"
audit_violation: split-state
audit_summary: "Replacing encrypted content leaves old decoded rows that can overwrite the replacement on the next edit."
audit_severity: High
---

# Replacing a list's content leaves its private items behind

Replacing encrypted content leaves previously decoded private list rows intact. The next private
edit can discard the replacement by re-encrypting the old rows with the edit. Keep one
authoritative private section. Replacing raw content can invalidate decoded rows, or the typed
list can leave raw edits to the event builder.

[List contract](../../docs/specs/nip51.md#L137) ·
[Draft content setter](../../crates/fava-event-builder/src/lib.rs#L569) ·
[Private item read and edit](../../crates/fava-nip51/src/lib.rs#L107)
