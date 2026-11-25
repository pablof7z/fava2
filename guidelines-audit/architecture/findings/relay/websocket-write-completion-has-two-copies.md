---
audit_concern: Duplicated policy
audit_crates:
  - fava-transport-websocket
audit_subsystem: Write Completion
audit_violation: duplicated-policy
audit_summary: "Observer switching and ordinary writes duplicate result reporting and failure handling."
audit_severity: Low
---

# WebSocket write completion has two copies

The WebSocket writer has separate wait branches for normal operation and switching traffic
observers. Both report the result, reply to the caller, and stop on failure.

Share one completion step. Finish writes under the old observer before acknowledging a switch and
preserve the no-monitor path.

[Switch and ordinary completion](../../../../crates/fava-transport-websocket/src/connection.rs#L204-L236) ·
[In-flight switch case](../../../../crates/fava-transport-websocket/src/connection/tests.rs#L250-L333)
