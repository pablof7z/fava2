---
audit_concern: Responsibility
audit_crates: ["fava-observations", "fava-event-store"]
audit_subsystem: "Refilter Version Selection"
audit_violation: srp
audit_summary: "Widening an exact-ID observation can retain an obsolete event because the held result lacks replacement information."
audit_severity: High
---

# A wider observation can keep an old version

Open an obsolete event by exact ID after its replacement is already stored, then broaden that same
observation. The cache result carries no replacement flag, so the existing view can keep the old ID
next to the current version. The existing test replaces the event after opening, so it sees the
update. Get version selection from `fava-event-store` when refiltering.

[Version selection](../../crates/fava-event-store/src/lib.rs#L401) ·
[Keeping held IDs when the filter changes](../../crates/fava-observations/src/lib.rs#L290) ·
[Selecting candidates](../../crates/fava-observations/src/selection.rs#L49) ·
[Rule for replaced events](../../docs/specs/observations.md#L765) ·
[Existing test](../../crates/fava-observations/src/tests/observations.rs#L518)
