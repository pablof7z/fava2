---
audit_concern: Lifetime and state
audit_crates:
  - fava-transport-mock
audit_subsystem: Traffic Observers
audit_violation: contract-mismatch
audit_summary: "A mock write can report start and completion to different observers despite the transport contract."
audit_severity: Low
---

# Mock traffic switching can split one write between observers

The transport contract delays an observer switch until the active write finishes.
`fava-transport-mock` can report start to one observer and completion to another. Its stepped
connection-end path can also omit `SendFailed`. The existing mock test covers an incoming event
only.

Keep production timing coverage in loopback. If the mock advertises the same contract, pin one
observer per active write and delay switch acknowledgement.

[Shared contract](../../../../crates/fava-relay/src/transport.rs#L77-L106) ·
[Production switch](../../../../crates/fava-transport-websocket/src/connection.rs#L132-L173) ·
[Production write completion](../../../../crates/fava-transport-websocket/src/connection.rs#L204-L236) ·
[Mock callback lookup](../../../../crates/fava-transport-mock/src/lib.rs#L310-L325) ·
[Mock write and switch](../../../../crates/fava-transport-mock/src/lib.rs#L703-L761) ·
[Mock coverage](../../../../crates/fava-transport-mock/src/lib.rs#L907-L940)
