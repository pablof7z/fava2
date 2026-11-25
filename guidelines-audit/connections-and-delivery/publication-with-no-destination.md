---
audit_concern: Contract
audit_crates: ["fava-publications", "fava-scope", "fava-routing"]
audit_subsystem: "Publication Admission"
audit_violation: contract-mismatch
audit_summary: "Publishing without installed routers or explicit destinations can finish without asking any relay."
audit_severity: High
---

# A publication can finish without reaching any relay

With zero installed routers and zero explicit destinations, default publish passes the scope
check, records the event, then finishes without a send. Reject this known-empty setup at
admission. The expected result when an installed router finishes discovery with no destination
remains open.

[Human decision](../../docs/specs/publications.md#L890) ·
[Path check](../../crates/fava-scope/src/lib.rs#L199) ·
[Admission](../../crates/fava-publications/src/lib.rs#L637) ·
[Routing completion](../../crates/fava-routing/src/lib.rs#L323) ·
[Terminal state](../../crates/fava-publications/src/lib.rs#L161) ·
[Delivery exit](../../crates/fava-publications/src/lib.rs#L992)
