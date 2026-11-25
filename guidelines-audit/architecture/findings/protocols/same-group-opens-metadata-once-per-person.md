---
audit_concern: Lifetime and state
audit_crates: ["fava-simple-groups"]
audit_subsystem: "Group Metadata Query Ownership"
audit_violation: srp
audit_summary: "The same group can open a separate metadata observation for each person who saved it."
audit_severity: Medium
---

# Several people can cause separate metadata reads for the same group

`SimpleGroupQueries::with_metadata` binds a child per `(person, group)` tuple. Alice and Bob saving
the same group create identical metadata reads and separate local views. Relay request sharing may
hide the extra wire work.

Share a metadata read by group and relay selection if warranted. Keep separately attributed rows and
evidence, and release the read with its last holder.

[Group enrichment](../../../../crates/fava-simple-groups/src/composition.rs#L64-L104) ·
[Metadata description](../../../../crates/fava-simple-groups/src/reads.rs#L40-L49) ·
[One child per parent row](../../../../crates/fava/src/live_query/bind.rs#L90-L112) ·
[Content identity](../../../../crates/fava-simple-groups/src/composition.rs#L96-L104) ·
[Parent and child event evidence](../../../../crates/fava/src/live_query/bind.rs#L156-L175) ·
[Group query requirements](../../../../docs/specs/protocols.md#L958-L973)
