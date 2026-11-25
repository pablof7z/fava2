---
audit_concern: Unnecessary work
audit_crates: ["fava-relay"]
audit_subsystem: "Send Tracking"
audit_violation: too-complex
audit_summary: "Coalescing duplicate event writes adds per-caller attempt, cancellation, and reply tracking."
audit_severity: Medium
---

# fava-relay shares duplicate sends the user said did not need special handling

`fava-relay` coalesces overlapping sends of the same event and tracks attempts, cancellation,
and replies for each caller. The user previously said repeated sends need no special handling.
Compare ordinary independent sends on the same connection. Replies identify the event, so the
relay may still need to track who should receive the answer. Keep publication receipts
independent.

[Human decision](../../docs/specs/relays.md#L572) ·
[Current assumption](../../docs/specs/relays.md#L1258) ·
[Shared send entry](../../crates/fava-relay/src/relay.rs#L582) ·
[Expectations for independent progress](../../crates/fava-relay/tests/relay.rs#L338)
