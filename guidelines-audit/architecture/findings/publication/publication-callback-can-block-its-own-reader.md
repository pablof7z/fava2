---
audit_concern: Lifetime and state
audit_crates: ["fava-publications"]
audit_subsystem: "Receipt Callback Dispatch"
audit_violation: split-state
audit_summary: "Publication callbacks run under the receipt lock and can deadlock reading another receipt."
audit_severity: High
---

# A publication callback can block its own reader

`fava-publications` runs event, stop, and intended-relay callbacks under the records lock. A bounded
public-interface run entered an event callback and stalled on `publication(id)`. Normal `fava`
assembly queues work to `fava-events`; the existing reentry test checks a different, unlocked wake.

Give assembly an ordered event-worker handoff. If arbitrary callbacks stay public, run them outside
the lock without losing transition order.

[Record lookup and admission](../../../../crates/fava-publications/src/lib.rs#L690-L717) ·
[Callback invocation](../../../../crates/fava-publications/src/lib.rs#L807-L884) ·
[Progress reentry test](../../../../crates/fava-publications/src/lib.rs#L1374-L1445) ·
[Event worker handoff](../../../../crates/fava-events/src/lib.rs#L125-L156)
