---
audit_concern: Lifetime and state
audit_crates:
  - fava-routing
audit_subsystem: Router Lookup
audit_violation: srp
audit_summary: "Router lookup executes caller-defined cloning under its lock, permitting reentrant deadlock."
audit_severity: Medium
---

# Router lookup runs the caller's clone code under the routing lock

`FavaRouting::router::<R>()` calls caller-defined `Clone` under the routing lock. A clone that
re-enters lookup or route creation can block, and a panic can poison the lock. Built-in clones are
handle copies; no deadlock was reproduced.

Retain the matching shared pointer under the lock and clone the router after release.

[Lookup](../../../../crates/fava-routing/src/lib.rs#L502-L513) ·
[Ordinary app entry](../../../../crates/fava/src/lib.rs#L239-L245) ·
[Custom router recipe](../../../../docs/specs/routing.md#L999-L1017) ·
[Built-in handles](../../../../crates/routers/app/src/lib.rs#L15-L23) ·
[Ordered lookup tests](../../../../crates/fava-routing/src/tests.rs#L526-L553) ·
[Existing lock boundary](../../../../crates/fava-routing/src/lib.rs#L251-L273)
