---
audit_concern: Contract
audit_crates: ["fava", "fava-observations", "fava-events"]
audit_subsystem: "Subscriptions & Feeds"
audit_violation: contract-mismatch
audit_summary: "Initial, refilter, and network callbacks can run on different threads despite the single-worker promise."
audit_severity: Medium
---

# Subscription callbacks can run on different threads

The builder promises one event-worker callback thread. Cache results can arrive synchronously on
the caller’s thread, filter edits can call from another task, and network events use the worker.
The delivery lock orders work within an observation. Describe the actual ordering and thread
contract before introducing another queue.

[Promise](../../crates/fava/src/lib.rs#L600) ·
[Opening and changing a view](../../crates/fava-observations/src/lib.rs#L111) ·
[Callback from the filter change](../../crates/fava-observations/src/lib.rs#L324) ·
[Arrival on the event worker](../../crates/fava-events/src/lib.rs#L191) ·
[Delivery of arrivals](../../crates/fava-observations/src/lib.rs#L210) ·
[Initial results before return](../../crates/fava/src/lib.rs#L687) ·
[Runtime wrapper](../../crates/fava/src/lib.rs#L873) ·
[Filter change delivery lock](../../crates/fava-observations/src/lib.rs#L256) ·
[Incoming event delivery lock](../../crates/fava-observations/src/lib.rs#L334)
