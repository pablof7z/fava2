---
audit_concern: Duplicated policy
audit_crates: ["fava-repl", "fava"]
audit_subsystem: "Subscription Settings Display"
audit_violation: duplicated-policy
audit_summary: "The REPL stores a second copy of subscription settings and repeats the library's cache-skipping rules."
audit_severity: Medium
---

# The terminal repeats subscription settings it does not own

The REPL keeps display copies of subscription settings and fills them with defaults when it
wraps an existing builder. It also repeats what `skip_cache()` does to grouping and recent
checks. The duplicate remains at `340c9c3b`. Remove the display or read the effective settings
from `fava`. No discrepancy in the current group adapter was reproduced.

[Terminal wrapper and defaults](../../examples/fava-repl/src/collect.rs#L60) ·
[Repeated setting rules](../../examples/fava-repl/src/collect.rs#L142) ·
[Printed values](../../examples/fava-repl/src/value.rs#L338) ·
[Rules in fava](../../crates/fava/src/lib.rs#L773) ·
[Group binding](../../examples/fava-repl/modules/fava_simple_groups/mod.rs#L119)
