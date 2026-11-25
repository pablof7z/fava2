---
audit_concern: Unnecessary work
audit_crates:
  - fava-subscriptions
audit_subsystem: Request Reconciliation
audit_violation: unnecessary-work
audit_summary: "Equal filters still schedule relay work and wake the feed to rebuild its request watchers."
audit_severity: Medium
---

# An unchanged subscription demand still wakes feed readers

`fava-subscriptions` detects equal filters but still schedules `Req::set_filters` and publishes a
fresh request list. `fava-feed` rebuilds request watchers on that wake. Close-on-EOSE can still need
a different pre-narrowing filter even with equal sent filters.

Skip unchanged wire moves and publish only a changed request list. Keep relay-level idempotence and
independent progress and connection signals.

[Subscription comparison and move](../../../../crates/fava-subscriptions/src/lib.rs#L726-L752) ·
[Subscription projection](../../../../crates/fava-subscriptions/src/lib.rs#L303-L316) ·
[Refresh publishes unconditionally](../../../../crates/fava-subscriptions/src/lib.rs#L790-L814) ·
[Feed watcher rebuild](../../../../crates/fava-feed/src/lib.rs#L619-L633) ·
[Relay-level finding](../relay/unchanged-relay-requests-still-rebuild-status.md) ·
[Direct terminal caller](../../../../examples/fava-repl/modules/fava_relay/requests.rs#L89-L103)
