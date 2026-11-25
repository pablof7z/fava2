---
audit_concern: Contract
audit_crates: ["fava-feed"]
audit_subsystem: "Multiple-Filter Paging"
audit_violation: contract-mismatch
audit_summary: "The feed stops paging a relay when a request has multiple filters without separate cursor evidence."
audit_severity: Medium
---

# A second filter can stop a relay from paging

If routers produce multiple filters for one relay request, `fava-feed` reports `Unpaged` and
never requests older pages for it. Each filter needs its own answer to establish a cursor. Keep
the visible limit if that is acceptable, or give each distinct filter its own answer before
enabling pagination.

[Feed specification](../../docs/specs/feed.md#L226) ·
[Example of two filters on one relay](../../docs/specs/feed.md#L413) ·
[Feed cursor decision](../../crates/fava-feed/src/lib.rs#L747)
