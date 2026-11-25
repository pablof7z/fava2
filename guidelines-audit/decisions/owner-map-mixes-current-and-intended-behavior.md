---
audit_concern: Documentation
audit_crates: ["fava", "fava-events", "fava-subscriptions", "fava-observations"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: documentation-drift
audit_summary: "The owner map misstates event verification, recent relay checks, and ownership of subscription opening."
audit_severity: Low
---

# The owner map gives conflicting accounts of the current library

The owner map sends contributors to the wrong places. `fava-events` verifies incoming events,
`fava-subscriptions` keeps recent relay checks, and `fava` directly calls `fava-observations`
when opening a subscription. The table says otherwise or omits the connection. Keep ownership in
this guide and dependency facts in the manifests.

[What the map claims](../../docs/specs/boundaries.md#L1410) ·
[What the guide says about dependencies](../../docs/specs/boundaries.md#L1469) ·
[Table](../../docs/specs/boundaries.md#L1430) ·
[Rule](../../docs/specs/boundaries.md#L1481) ·
[Check](../../crates/fava-events/src/lib.rs#L236) ·
[Table](../../docs/specs/boundaries.md#L1444) ·
[Implementation](../../crates/fava-subscriptions/src/lib.rs#L451) ·
[How subscriptions use that memory](../../crates/fava-subscriptions/src/lib.rs#L542) ·
[Table](../../docs/specs/boundaries.md#L1445) ·
[Dependency list](../../crates/fava/Cargo.toml#L17) ·
[Subscription setup](../../crates/fava/src/lib.rs#L884)
