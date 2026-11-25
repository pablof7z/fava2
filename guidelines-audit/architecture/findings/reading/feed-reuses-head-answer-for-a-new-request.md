---
audit_concern: Lifetime and state
audit_crates:
  - fava-feed
audit_subsystem: Subscriptions & Feeds
audit_violation: split-state
audit_summary: "After reconnect, an empty head answer can reuse the previous connection’s last event as its cursor."
audit_severity: Medium
---

# A feed can use a previous connection's last event for a new answer

A head retains its last event by relay URL and resets it only when filters differ. After reconnect,
an empty `EOSE` can reuse the previous request's time 90. Removing a relay also leaves its saved
answer.

Bind head answers to the request and connection that supplied them. Clear them when the relay leaves
and state what selected history survives reconnect.

[Relay reset](../../../../crates/fava-relay/src/requests.rs#L621-L667) ·
[Head answer and EOSE](../../../../crates/fava-feed/src/lib.rs#L663-L721) ·
[Cursor](../../../../crates/fava-feed/src/lib.rs#L747-L777) ·
[Relay reconciliation](../../../../crates/fava-feed/src/lib.rs#L1113-L1133) ·
[What resets an answer](../../../../crates/fava-feed/src/lib.rs#L1294-L1315) ·
[Current-answer rule](../../../../docs/specs/feed.md#L226-L249)
