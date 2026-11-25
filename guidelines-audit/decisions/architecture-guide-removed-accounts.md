---
audit_concern: Documentation
audit_crates: ["fava"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: documentation-drift
audit_summary: "The architecture guide uses a deleted account component and describes the old event and publication ownership."
audit_severity: Low
---

# The architecture guide teaches a removed account component

The architecture guide starts with the deleted `FavaAccounts` and puts publications below
`fava-events`. Current assembly takes the signer from the operation scope, builds the event
owner over the cache, and connects it to publication delivery. Point readers at the current
owners.

[Startup guide](../../docs/internals/architecture-overview.md#what-favanew-does-in-order) ·
[Current startup](../../crates/fava/src/lib.rs) ·
[Scope and signer](../../docs/specs/signer.md) ·
[Product direction](../../docs/specs/product.md#design)
