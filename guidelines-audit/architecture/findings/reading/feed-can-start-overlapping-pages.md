---
audit_concern: Lifetime and state
audit_crates:
  - fava-feed
audit_subsystem: Subscriptions & Feeds
audit_violation: split-state
audit_summary: "Separate availability checks and reservations let two callers open the same head and relay window."
audit_severity: Medium
---

# The feed checks for an active page separately from reserving one

`fava-feed` checks for an active page before taking a separate lock to reserve one. Two calls,
including an app call racing the retry path, can reserve duplicate windows for the same head and
relay. Page requests do not share, so both can count as completed.

Reserve a page or replace its pending count in one operation. Keep subscriptions and callbacks
outside the lock.

[Initial in-flight test](../../../../crates/fava-feed/src/lib.rs#L887-L916) ·
[Construction and add](../../../../crates/fava-feed/src/lib.rs#L945-L987) ·
[Registration checks](../../../../crates/fava-feed/src/lib.rs#L1471-L1490) ·
[Separate in-flight read](../../../../crates/fava-feed/src/lib.rs#L1596-L1603) ·
[Independent relay requests](../../../../crates/fava-feed/src/lib.rs#L352-L379) ·
[Internal retry](../../../../crates/fava-feed/src/lib.rs#L1098-L1111) ·
[Page count](../../../../crates/fava-feed/src/lib.rs#L1426-L1449)
