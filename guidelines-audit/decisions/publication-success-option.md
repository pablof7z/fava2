---
audit_concern: Contract
audit_crates: ["fava-publications", "fava"]
audit_subsystem: "Publication Success Policy"
audit_violation: contract-mismatch
audit_summary: "The publication spec describes a success policy option the constructor does not accept."
audit_severity: Medium
---

# A promised publishing option appears in a constructor that lacks it

The publication spec describes an app-provided `done_when`, but `FavaPublications::open` accepts
only the store. Delivery can end with every relay refusing the event. Keep the success policy
open and have the publication owner report that outcome when the capability is built.

[Publication assumptions A13a and A27](../../docs/specs/publications.md#assumptions) ·
[Current startup](../../crates/fava/src/lib.rs) ·
[Current publication owner](../../crates/fava-publications/src/lib.rs)
