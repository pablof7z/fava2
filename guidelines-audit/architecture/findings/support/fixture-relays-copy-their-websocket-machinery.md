---
audit_concern: Duplicated policy
audit_crates:
  - e2e-support
audit_subsystem: Fixture WebSocket Framing
audit_violation: duplicated-policy
audit_summary: "Three fixture relays own separate upgrade and frame readers that already disagree on wire handling."
audit_severity: Low
---

# Three fixture relays maintain copies of their WebSocket reader

Three fixture relays repeat the upgrade and frame reader. Their behaviors have already diverged on
masking, pings, and non-text frames. The fixtures deliberately differ in how they answer, refuse,
consume, or close after a message.

Share fixture server framing. Preserve the close fixture's masked-event requirement and the
publication fixture's silence mode.

[Read fixture](../../../../examples/crates/e2e-support/live/run-scripted-relay.py#L24-L111) ·
[Publication fixture](../../../../examples/crates/e2e-support/live/run-publication-relay.py#L17-L107) ·
[Closing fixture](../../../../examples/crates/e2e-support/live/run-post-handshake-close.py#L16-L107) ·
[Expected fixture distinctions](../../../../examples/crates/e2e-support/live/README.md#L42-L75)
