---
audit_concern: Duplicated policy
audit_crates: ["fava-publications"]
audit_subsystem: "Retry Acceptance State"
audit_violation: split-state
audit_summary: "Retry keeps an acceptance flag that can disagree with the recorded first answer."
audit_severity: High
---

# Retry can use an acceptance the publication did not record

The retry task's acceptance flag can diverge from the receipt. A wire acceptance can set it even
after the first-answer rule preserved a refusal. A manual first acceptance can update the record
without setting it. Normal `fava` uses the automatic path.

Base the twenty-attempt decision on the same recorded acceptance as the receipt. Settle the manual
answer operation's job separately.

[First-answer rule](../../../../crates/fava-publications/src/lib.rs#L719-L746) ·
[Flag initialization](../../../../crates/fava-publications/src/lib.rs#L982-L994) ·
[Wire answer](../../../../crates/fava-publications/src/lib.rs#L1080-L1097) ·
[Give-up rule](../../../../crates/fava-publications/src/lib.rs#L1201-L1219)
