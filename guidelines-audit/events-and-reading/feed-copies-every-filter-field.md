---
audit_concern: Duplicated policy
audit_crates: ["fava-feed", "fava-primitives", "fava"]
audit_subsystem: "Page Filter Conversion"
audit_violation: duplicated-policy
audit_summary: "The feed reconstructs the shared filter field by field, so new fields can disappear from page requests."
audit_severity: Medium
---

# The feed must copy every field of a library filter

`fava-feed` reconstructs a live filter by copying every field from a relay request. A newly
added filter field can work in ordinary subscriptions and silently disappear from pages. Let the
filter owner provide reconstruction and keep time range, limit, and relay choices in the feed.

[Per-field copy in fava-feed](../../crates/fava-feed/src/lib.rs#L414) ·
[Shared filter fields](../../crates/fava-primitives/src/filter.rs#L8) ·
[Live filter owner](../../crates/fava/src/filter.rs)
