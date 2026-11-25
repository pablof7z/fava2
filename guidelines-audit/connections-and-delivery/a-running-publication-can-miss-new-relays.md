---
audit_concern: Responsibility
audit_crates: ["fava-publications", "fava-routing", "fava-router-app", "fava-router-fallback"]
audit_subsystem: "Destination Tracking"
audit_violation: split-state
audit_summary: "Publishing treats a route as final while router providers can still add destinations."
audit_severity: Medium
---

# A running publication can miss a newly added relay

`fava-router-app` and `fava-router-fallback` report completion on their first answer but can
continue updating a held route. `fava-publications` drops the route at completion, so adding relay
B while relay A’s reply is pending can leave B out. Routing should own the point after which
destinations stop changing. Publication delivery should follow that contract.

[App router](../../crates/routers/app/src/lib.rs#L103) ·
[Fallback router](../../crates/routers/fallback/src/lib.rs#L143) ·
[Route refresh](../../crates/fava-routing/src/lib.rs#L323) ·
[Publication stops listening](../../crates/fava-publications/src/lib.rs#L966) ·
[Publication stores the finished flag](../../crates/fava-publications/src/lib.rs#L1145) ·
[Live router lists](../../docs/specs/routing.md#L960) ·
[Route completion](../../docs/specs/routing.md#L1149) ·
[Earlier decision about live lists](../../docs/specs/publications.md#L877)
