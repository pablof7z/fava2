---
audit_concern: Responsibility
---

# One relay acceptance enters the event store twice

`fava-relay` sends its acceptance to `fava-events` and to `fava-publications`, which
independently emits the same event and accepting relay to `fava-events`. Readers see one merged
result, but the event owner processes the fact twice. Choose one live handoff while preserving
delivery receipts, direct sends, and restored history.

[Relay answer handling](../../crates/fava-relay/src/relay.rs#L1434) ·
[Publication answer handling](../../crates/fava-publications/src/lib.rs#L1080) ·
[Publication event emission](../../crates/fava-publications/src/lib.rs#L807) ·
[Assembly of both paths](../../crates/fava/src/lib.rs#L184)
