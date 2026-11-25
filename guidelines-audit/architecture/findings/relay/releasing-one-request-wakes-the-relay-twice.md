---
audit_concern: Unnecessary work
audit_crates:
  - fava-relay
audit_subsystem: Demand Detachment
audit_violation: unnecessary-work
audit_summary: "Dropping one request wakes the relay again after detachment has already signaled it."
audit_severity: Low
---

# Releasing one request wakes the relay twice

`Req` drop calls `detach_demand`, which updates state and wakes the relay task. Drop then wakes it
again without another state change. Coalescing can hide the extra notification.

Let `detach_demand` own the wake.

[Destructor](../../../../crates/fava-relay/src/relay.rs#L220-L224) ·
[Detachment](../../../../crates/fava-relay/src/relay.rs#L904-L910) ·
[Task wake handling](../../../../crates/fava-relay/src/relay.rs#L1019-L1044)
