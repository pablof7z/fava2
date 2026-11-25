---
audit_concern: Contract
audit_crates: ["fava-nip51"]
audit_subsystem: "List Tag Matching"
audit_violation: contract-mismatch
audit_summary: "Removing a bare tag name can also remove populated entries in public and private lists."
audit_severity: High
---

# A bare tag name can remove unrelated list entries

Removing a bare `["p"]` can also remove `["p", alice]` and `["p", bob]`. The same matcher is
used in public and private lists and behaves differently depending on which input is bare. Apply
the exact-match rule in either argument order and check it through both edit surfaces.

[Matching rule in the spec](../../docs/specs/nip51.md#L152) ·
[Public and private edits](../../crates/fava-nip51/src/lib.rs#L113) ·
[Shared comparison](../../crates/fava-nip51/src/lib.rs#L181)
