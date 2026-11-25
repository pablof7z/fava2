---
audit_concern: Unnecessary work
audit_crates:
  - fava-routing
audit_subsystem: Route Installation
audit_violation: unnecessary-work
audit_summary: "Opening a route scans the weak setup index even after router installation has finished."
audit_severity: Medium
---

# Opening a route scans an index used only during setup

`FavaRouting::route` prunes and extends the weak route index under the owner lock after
installation. Only the one-time `install` reads it. New routes keep scanning earlier routes,
including reads reopened after a filter change.

Drain the setup queue at installation and stop indexing subsequent routes.

[Owner and installation](../../../../crates/fava-routing/src/lib.rs#L407-L412) ·
[Only index reader](../../../../crates/fava-routing/src/lib.rs#L481-L501) ·
[Every opening](../../../../crates/fava-routing/src/lib.rs#L514-L543) ·
[Refilter opens a route](../../../../crates/fava-subscriptions/src/lib.rs#L598-L609) ·
[Why early routes exist](../../../../docs/specs/fava.md#L863-L867) ·
[What retains live route work](../../../../crates/fava-routing/src/lib.rs#L244-L249)
