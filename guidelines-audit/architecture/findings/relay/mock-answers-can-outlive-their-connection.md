---
audit_concern: Lifetime and state
audit_crates:
  - fava-transport-mock
audit_subsystem: Session Answers
audit_violation: split-state
audit_summary: "Queued mock answers can continue on a replacement session after the original connection closes."
audit_severity: Low
---

# Mock answers can outlive their connection

Automatic answers in `fava-transport-mock` are queued per connection but sent through the relay's
then-current session. A reconnect can split an old request's events and EOSE across sessions.
`Writer::close` also leaves its reply worker and incoming sender alive. No failing test was
attributed to this behavior.

Bind automatic answers and both close entry points to the session. Preserve explicit test replies
addressed to the current session.

[Queue and session setup](../../../../crates/fava-transport-mock/src/lib.rs#L147-L171) ·
[Answer worker](../../../../crates/fava-transport-mock/src/lib.rs#L342-L355) ·
[Current-session lookup](../../../../crates/fava-transport-mock/src/lib.rs#L435-L458) ·
[Request answer](../../../../crates/fava-transport-mock/src/lib.rs#L506-L546) ·
[Mock writer close](../../../../crates/fava-transport-mock/src/lib.rs#L727-L732) ·
[Production reader](../../../../crates/fava-transport-websocket/src/connection.rs#L240-L299)
