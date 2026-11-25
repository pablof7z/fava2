---
audit_concern: Unnecessary work
audit_crates: ["fava-live"]
audit_subsystem: "Queries & Live State"
audit_violation: unnecessary-work
audit_summary: "Derived snapshots traverse dependencies again for closure while holding the memo lock."
audit_severity: Medium
---

# Reading a derived value checks the same sources again for closure

A `fava-live` snapshot walks its sources for revisions, then walks them again for closure under the
memo lock. A memo miss also needs the post-compute revision check. Dynamic dependency collection can
execute another view's computation under the lock. The sole production caller discards the returned
revisions. No deadlock or throughput effect was measured.

Reuse the source information for revisions and closure, preserve before/after validation, and keep
dynamic dependency work outside the lock. Drop the unused revision return.

[Source collection and closure](../../../../crates/fava-live/src/derived.rs#L90-L129) ·
[Memo read and capture](../../../../crates/fava-live/src/derived.rs#L162-L225) ·
[Value-only read](../../../../crates/fava-live/src/lib.rs#L907-L960) ·
[Read interface](../../../../crates/fava-live/src/derived.rs#L17-L24) ·
[Only read call](../../../../crates/fava-live/src/lib.rs#L953-L961) ·
[User's CPU report and approved traversal goal](../../../../docs/specs/live-values.md#L398-L425)
