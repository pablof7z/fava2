---
audit_concern: Duplicated policy
audit_crates: ["fava-simple-groups"]
audit_subsystem: "Member Key Parsing"
audit_violation: duplicated-policy
audit_summary: "Simple group member reads repeat the existing public-key tag parser."
audit_severity: Medium
---

# Two group member reads repeat the public-key row rule

`SimpleGroup::members` repeats `fava-primitives::public_keys`' scan and hex parsing of `p` tags.
Both preserve order and duplicates. The group method also attributes each key to the signer.

Reuse `public_keys` for direct members. Keep row-level handling for admin roles and the stricter
lowercase rule for follows.

[Direct member query](../../../../crates/fava-simple-groups/src/reads.rs#L70-L87) ·
[Manual decoder](../../../../crates/fava-simple-groups/src/reads.rs#L120-L128) ·
[Related-group decoder](../../../../crates/fava-simple-groups/src/composition.rs#L50-L61) ·
[Shared decoder](../../../../crates/fava-primitives/src/mapping.rs#L26-L35) ·
[Administrator roles](../../../../crates/fava-simple-groups/src/reads.rs#L102-L118) ·
[Follows matching decision](../../../../docs/specs/protocols.md#L1015-L1021) ·
[Related repeated public-key decoding](../../../connections-and-delivery/public-key-tag-parsing.md)
