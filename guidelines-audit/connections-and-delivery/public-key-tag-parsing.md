---
audit_concern: Duplicated policy
audit_crates: ["fava-primitives", "fava-routing", "fava-signer"]
audit_subsystem: "Public-Key Tag Decoding"
audit_violation: duplicated-policy
audit_summary: "Three crates independently decode the same public-key tags before applying their own selection rules."
audit_severity: Low
---

# Three crates decode the same event tags

`fava-primitives`, `fava-routing`, and `fava-signer` each decode lowercase `p` tags as public
keys. Share that extraction while leaving each caller to use an ordered list, a unique set, or
the first matching key. Preserve the signer’s early exit. Matching a `#p` filter is a separate
operation.

[Public-key extraction](../../crates/fava-primitives/src/mapping.rs#L26) ·
[Routing recipients](../../crates/fava-routing/src/lib.rs#L62) ·
[Signing peer](../../crates/fava-signer/src/lib.rs#L120)
