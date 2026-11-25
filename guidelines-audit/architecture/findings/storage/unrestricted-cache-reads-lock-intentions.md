---
audit_concern: Unnecessary work
audit_crates:
  - fava-event-store
audit_subsystem: Events & Storage
audit_violation: unnecessary-work
audit_summary: "Unrestricted cache reads hold the intentions lock without consulting its data."
audit_severity: Medium
---

# Cache reads use the intentions lock even without a relay restriction

`EventStore::query` holds the intentions lock through matching, coordinate checks, and limit
selection even for unrestricted queries, including exact ID lookups by `fava-events`. Intention
writers need the same lock. Contention was not measured.

Acquire the intentions view only for reads with a relay restriction.

[Query loop](../../../../crates/fava-event-store/src/lib.rs#L429-L466) ·
[Intention writer](../../../../crates/fava-event-store/src/lib.rs#L534-L544) ·
[Worker's exact read](../../../../crates/fava-events/src/lib.rs#L222-L234)
