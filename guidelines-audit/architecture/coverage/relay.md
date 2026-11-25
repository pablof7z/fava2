# Relay, pool, and transport

## New findings

- [Relay notices stop at the decoder](../findings/relay/relay-notices-stop-at-the-decoder.md)
- [Request planning repeats its coverage walk](../findings/relay/request-planning-repeats-its-coverage-walk.md)
- [Unchanged relay requests still rebuild status](../findings/relay/unchanged-relay-requests-still-rebuild-status.md)
- [Releasing one request wakes the relay twice](../findings/relay/releasing-one-request-wakes-the-relay-twice.md)
- [Folding checks every request again for each candidate](../findings/relay/folding-checks-every-request-again-for-each-candidate.md)
- [Relay state wakes readers while holding state locks](../findings/relay/relay-state-wakes-readers-while-holding-state-locks.md)
- [Mock answers can outlive their connection](../findings/relay/mock-answers-can-outlive-their-connection.md)
- [Mock traffic switching can split one write between observers](../findings/relay/mock-traffic-switch-can-split-one-write.md)
- [WebSocket write completion has two copies](../findings/relay/websocket-write-completion-has-two-copies.md)

## Ownership

- `fava-relay-pools` supplies a shared relay per URL. `fava-relay` owns per-relay requests, their sharing, and relay answers. [Pool](../../../crates/fava-relay-pools/src/lib.rs) · [Request planning](../../../crates/fava-relay/src/requests.rs) · [Relay](../../../crates/fava-relay/src/relay.rs)
- `fava-transport-websocket` owns network I/O. `fava-transport-mock` supplies controlled connection behavior and wire records. [WebSocket](../../../crates/fava-transport-websocket/src/lib.rs) · [Mock transport](../../../crates/fava-transport-mock/src/lib.rs)
- Subscriptions choose which relay requests to hold. Publications choose delivery and retry, and feeds read connection and request state. `fava-events` verifies incoming events. [Subscriptions](../../../crates/fava-subscriptions/src/lib.rs) · [Publications](../../../crates/fava-publications/src/lib.rs) · [Verification](../../../crates/fava-events/src/verify.rs)
- Earlier findings cover [authentication](../../connections-and-delivery/authentication-is-unbuilt.md), [invalid-event visibility](../../connections-and-delivery/invalid-event-total-is-unbuilt.md), [partial replies](../../connections-and-delivery/partial-relay-answer-remembered.md), [duplicate acceptance](../../connections-and-delivery/relay-acceptance-reported-twice.md), and [shared sends](../../connections-and-delivery/duplicate-send-sharing.md).

## Checked behavior and remaining limits

Scoped Bazel tests and Swift-enabled Rust builds passed. The workspace integration timeout remains unexplained. The listed findings are source checks. No new Swift runtime, live relay behavior, or planning performance was measured.
