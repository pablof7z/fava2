---
audit_concern: Lifetime and state
audit_crates: ["fava-router-outbox", "fava", "fava-routing"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: ownership-cycle
audit_summary: "The installed outbox router holds a strong handle to its owning library and prevents cleanup."
audit_severity: High
---

# fava-router-outbox keeps fava alive after the app drops it

`Fava` owns the installed `fava-router-outbox`, which stores a strong copy of `Fava`. Dropping the
final app handle leaves both alive and prevents router cleanup, even with no reads or publications
open. Independent network work may still stop. Give the router access to the ordinary read
operation without letting it own its installer.

[Assembly](../../crates/fava/src/lib.rs#L212) ·
[Router construction](../../crates/routers/outbox/src/lib.rs#L39) ·
[Router cleanup](../../crates/routers/outbox/src/lib.rs#L274) ·
[Installed routers](../../crates/fava-routing/src/lib.rs#L482) ·
[fava construction notes](../../docs/specs/fava.md#L863)
