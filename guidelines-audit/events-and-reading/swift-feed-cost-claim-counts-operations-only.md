---
audit_concern: Documentation
audit_crates: ["fava-feed"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: documentation-drift
audit_summary: "Sending one changed row to Swift can still shift many array elements during insertion."
audit_severity: Low
---

# Swift feed notes overstate the savings from changed rows

Rust can send just one changed row to Swift, but applying it near the front of a Swift array can
move thousands of existing rows. Describe the saving at the language boundary. Measure insertion
position and list size before changing collections or claiming scroll savings.

[Swift row helper and cost claim](../../crates/fava-feed/swift/FeedRows.swift#L4) ·
[Swift applies edits by position](../../crates/fava-feed/swift/FeedRows.swift#L53) ·
[Rust change-list design](../../docs/specs/feed.md#L444)
