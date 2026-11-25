---
audit_concern: Unnecessary work
audit_crates:
  - fava-relay
audit_subsystem: Request Folding
audit_violation: unnecessary-work
audit_summary: "Request folding can rescan all wire requests per candidate after a demand change or relay answer."
audit_severity: Medium
---

# Folding checks every request again for each candidate

`start_folds` copies holder IDs to test for one holder, then `in_fold` rescans all requests per
eligible candidate. This can be quadratic after demand changes and relay answers. No timings were
taken.

Read replacement membership once per pass and check holder count directly. Keep the sole-holder and
completed-answer rules.

[Eligibility lookup](../../../../crates/fava-relay/src/requests.rs#L423-L442) ·
[Candidate pass](../../../../crates/fava-relay/src/requests.rs#L514-L542) ·
[Demand-change and relay-answer callers](../../../../crates/fava-relay/src/requests.rs#L299-L319) ·
[Relay-answer caller](../../../../crates/fava-relay/src/requests.rs#L448-L477)
