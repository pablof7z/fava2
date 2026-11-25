---
audit_concern: Documentation
audit_crates: ["fava-routing"]
audit_subsystem: "Reference Relay Hints"
audit_violation: documentation-drift
audit_summary: "The routing guide describes a built-in hints router although the read request carries only filters."
audit_severity: Low
---

# Relay hints are described as a built-in router

The routing guide lists a `RelayHints` router, but `ReadRouteRequest` carries filters only. The
built-in routers are `fava-router-app`, `fava-router-fallback`, and `fava-router-outbox`.
Reference hints and cached event locations remain open design work. Outbox routing can already
use the author’s known relay list.

[Router table](../../docs/specs/routing.md#L1113) ·
[September correction](../../docs/specs/routing.md#L895) ·
[Open reference support](../../docs/specs/routing.md#L1153) ·
[Read request](../../crates/fava-routing/src/lib.rs#L50)
