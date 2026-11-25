---
audit_concern: Unnecessary work
audit_crates:
  - fava-relay
audit_subsystem: Request Status
audit_violation: unnecessary-work
audit_summary: "An unchanged relay request still rebuilds all request statuses and wakes the connection."
audit_severity: Medium
---

# Unchanged relay requests still rebuild status

`Requests::place` detects unchanged filters, but its caller rebuilds and compares all wire-request
statuses. `Req::set_filters` then wakes the connection anyway.

Carry the unchanged result out to the status and wire wake decisions.

[Equal-filter check](../../../../crates/fava-relay/src/requests.rs#L351-L365) ·
[Status construction and caller](../../../../crates/fava-relay/src/relay.rs#L904-L949) ·
[Public update](../../../../crates/fava-relay/src/relay.rs#L198-L218) ·
[Task wake handling](../../../../crates/fava-relay/src/relay.rs#L1019-L1044)
