---
audit_concern: Contract
audit_crates: ["fava-publications", "fava"]
audit_subsystem: "Publication Stop and Acknowledgment"
audit_violation: contract-mismatch
audit_summary: "Publication stop and answer operations expose store errors that their implementations never return."
audit_severity: Low
---

# Stopping a publication advertises an error it cannot return

After admission, `fava-publications` keeps memory and delivery running even when saving fails.
Its stop and relay-answer operations still declare store errors they never return. `fava`,
Swift, and the delivery loop each handle an impossible branch. Narrow those results and keep the
admission failure.

[Storage decision A17](../../docs/specs/publications.md#L1672) ·
[Stop, answer and save](../../crates/fava-publications/src/lib.rs#L719) ·
[Delivery callers](../../crates/fava-publications/src/lib.rs#L1080) ·
[App stop](../../crates/fava/src/lib.rs#L470) ·
[Swift-facing stop](../../crates/fava/src/uniffi.rs#L157)
