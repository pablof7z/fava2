---
audit_concern: Contract
audit_crates: ["fava-simple-groups", "fava"]
audit_subsystem: "Group Filter Ownership"
audit_violation: srp
audit_summary: "A caller can replace the seeded filter and return events from another group on the same relay."
audit_severity: Medium
---

# A group read can lose the group it was asked to read

`content_subscribe` seeds a group filter and lets the caller replace it. A freshly constructed
filter can therefore read messages from a different group on the same relay. If the group handle
promises one group, set that condition after the caller selects the other fields. Ordinary
subscriptions already serve arbitrary relay requests.

[Group read design](../../docs/specs/protocols.md#L1263) ·
[Group operation](../../crates/fava-simple-groups/src/reads.rs#L17) ·
[Group condition setter](../../crates/fava/src/filter.rs#L354) ·
[Feed-source construction](../../crates/fava-simple-groups/src/composition.rs#L96)
