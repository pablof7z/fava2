---
audit_concern: Unnecessary work
audit_crates: ["fava-live"]
audit_subsystem: "Queries & Live State"
audit_violation: unnecessary-work
audit_summary: "Change cursors rebuild the receiver map after each wake despite having fixed inputs."
audit_severity: Medium
---

# A fixed wake cursor rebuilds its inputs after each wake

A fixed `fava-live` change cursor boxes a future per input and rebuilds its receiver map after each
wake. The source set cannot change. `fava-subscriptions` uses these cursors for filters and routes.
Wall-clock cost was not measured.

Skip retargeting for fixed inputs. Preserve pending wakes, cancellation, and copied-cursor
positions.

[Fixed construction](../../../../crates/fava-live/src/lib.rs#L640-L666) ·
[Refresh and wait](../../../../crates/fava-live/src/lib.rs#L675-L762) ·
[Direct wait](../../../../crates/fava-live/src/lib.rs#L981-L988) ·
[Read setup](../../../../crates/fava-subscriptions/src/lib.rs#L553-L592) ·
[One change signal contract](../../../../docs/specs/live-values.md#L501-L511)
