---
audit_concern: Lifetime and state
audit_crates: []
audit_subsystem: "NativeRelayContract · Swift Relay Write Ordering"
audit_violation: split-state
audit_summary: "Canceling a suspended Swift relay write can send CLOSE before its REQ reaches the transport."
audit_severity: Medium
---

# The Swift experiment can close a request before sending it

The Swift `RelayRequests` experiment marks a request sent before awaiting the transport.
Cancellation can enter a second send and issue `CLOSE` before the original request arrives.
Production `fava-relay` serializes writes in its connection loop.

A temporary package held `REQ` at a continuation, canceled its holder, and observed `CLOSE` then
`REQ` for `swift-1`. The four shared scenarios have a synchronous recording transport and still
pass. If the experiment supports suspending writes, let one writer drain the batches and prove the
cancellation schedule.

[Swift scheduling and output](../../../../spikes/native-relay-contract/swift/Sources/NativeRelay/RelayRequests.swift#L104-L150) ·
[Rust connection loop](../../../../crates/fava-relay/src/relay.rs#L1014-L1047) ·
[Shared contract decisions](../../../../docs/specs/native-contract-experiment.md#L48-L61) ·
[Canonical recording transport](../../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L4-L25)
