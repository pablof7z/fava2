---
audit_concern: Documentation
audit_crates: ["fava-event-store", "fava-publications"]
audit_subsystem: "Optimistic Relay Visibility"
audit_violation: documentation-drift
audit_summary: "The offline guide requires acceptance before a relay-limited view can show an event intended for that relay."
audit_severity: Low
---

# The offline guide teaches the replaced relay-visibility rule

The offline guide says a relay-limited read gets an outgoing event only after acceptance. Once
the event owner processes the event, an intended destination can make it visible to reads
limited to that relay. Confirmed relay history still records acceptance or observation. Describe
both facts and preserve the delivery timing caveat.

[Offline guide](../../docs/internals/offline-first.md#2-publishing-as-durable-intent) ·
[Approval](../../docs/specs/observations.md#optimistic-reads-restricted-to-relays) ·
[Current cache contract](../../crates/fava-event-store/src/lib.rs) ·
[Current visibility specification](../../docs/specs/publications.md#visibility)
