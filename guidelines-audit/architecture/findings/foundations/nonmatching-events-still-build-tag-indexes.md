---
audit_concern: Unnecessary work
audit_crates: ["fava-primitives"]
audit_subsystem: "Queries & Live State"
audit_violation: unnecessary-work
audit_summary: "Filter matching builds a tag index before checking header fields that can already rule out the event."
audit_severity: Medium
---

# A one-off filter can index tags on an event it already rules out

`matches_filter` builds the whole tag index before checking ID, author, kind, and time. A header
mismatch wastes it, and testing several alternatives can rebuild it repeatedly. The pending store
and mock relay use this path.

Reject header mismatches first and reuse prepared matching across alternatives. Keep the matching
rule in `fava-primitives`.

[Matcher and full tag preparation](../../../../crates/fava-primitives/src/filter.rs#L231-L290) ·
[Pending record matching](../../../../crates/fava-event-store/src/lib.rs#L340-L351) ·
[Mock recipient matching](../../../../crates/fava-transport-mock/src/lib.rs#L368-L374) ·
[Prepared candidate matching](../../../../crates/fava-observations/src/lib.rs#L171-L179)
