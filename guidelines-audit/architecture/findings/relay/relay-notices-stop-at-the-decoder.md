---
audit_concern: Contract
audit_crates:
  - fava-relay
audit_subsystem: NOTICE Dispatch
audit_violation: contract-mismatch
audit_summary: "Decoded relay notices never reach the public relay API."
audit_severity: Medium
---

# Relay notices stop at the decoder

`fava-relay` receives a decoded `NOTICE` but neither dispatches it nor exposes an accessor. The
terminal can read it only through raw connection traffic.

Expose decoded notices on the normal relay path and settle delivery and connection-demand behavior
before adding a stream.

[User decision](../../../../docs/EXPLICIT_REQUIREMENTS.md#L1143-L1154) ·
[Promised operation](../../../../docs/specs/relays.md#L1277-L1279) ·
[Decoder](../../../../crates/fava-relay/src/wire.rs#L221-L228) ·
[Dispatch](../../../../crates/fava-relay/src/relay.rs#L1404-L1465) ·
[Terminal raw display](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L130-L155)
