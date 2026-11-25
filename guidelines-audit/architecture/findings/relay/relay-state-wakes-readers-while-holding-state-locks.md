---
audit_concern: Lifetime and state
audit_crates:
  - fava-relay
  - fava-relay-pools
audit_subsystem: Live State Notification
audit_violation: srp
audit_summary: "Notifying readers under relay state locks permits an inline waker to reenter and block on the same lock."
audit_severity: High
---

# Relay state wakes readers while holding state locks

`fava-live::Value::set` may call a waker inline. `fava-relay-pools` uses it under its relay-creation
lock and `fava-relay` uses it under request and send state locks. A reader re-entering the same
owner could block. No app stall was observed.

Install the snapshot under the owner lock and notify after unlock using `set_notify_later`.

[Live notification](../../../../crates/fava-live/src/lib.rs#L400-L420) ·
[Pool writer](../../../../crates/fava-relay-pools/src/lib.rs#L108-L127) ·
[Request progress](../../../../crates/fava-relay/src/requests.rs#L165-L191) ·
[Send attempts](../../../../crates/fava-relay/src/relay.rs#L1111-L1120) ·
[Request snapshot](../../../../crates/fava-relay/src/relay.rs#L912-L928) ·
[Deferred notifications](../../../../crates/fava-live/src/lib.rs#L413-L452) ·
[Existing use](../../../../crates/fava-routing/src/lib.rs#L350-L383)
