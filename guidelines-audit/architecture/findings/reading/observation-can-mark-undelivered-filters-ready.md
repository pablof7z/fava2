---
audit_concern: Lifetime and state
audit_crates:
  - fava-observations
audit_subsystem: Queries & Live State
audit_violation: split-state
audit_summary: "Closing a refiltered observation can mark filters delivered after suppressing the membership callback."
audit_severity: Medium
---

# Closing an observation can mark an undelivered filter change as ready

`refilter` commits filters before calling the membership callback. A concurrent close can suppress
that callback but advertise the committed filters as delivered. `fava` can then report readiness
for membership the consumer never received.

Advance the delivered marker after actual delivery. Preserve safe close from inside the callback.

[Delivered value's contract](../../../../crates/fava-observations/src/lib.rs#L219-L233) ·
[Transition and callback order](../../../../crates/fava-observations/src/lib.rs#L309-L326) ·
[Close and callback gates](../../../../crates/fava-observations/src/lib.rs#L370-L401) ·
[Facade readiness](../../../../crates/fava/src/lib.rs#L890-L904)
