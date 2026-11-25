---
audit_concern: Duplicated policy
audit_crates:
  - fava-repl
audit_subsystem: App Assembly & Bindings
audit_violation: duplicated-policy
audit_summary: "Four terminal event-list paths copy full event payloads even for count-only reads."
audit_severity: Low
---

# Four event-list paths repeat the same payload copy

Feed, collected subscription, cache query `.get()`, and automatic query completion each clone full
event payloads into scripts even for count-only reads. The native values already hold shared events.
Cost was not measured.

Give read-only terminal projections one conversion that retains the shared event handles.

[Feed conversion](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L187-L194) ·
[Subscription conversion](../../../../examples/fava-repl/src/value.rs#L75-L86) ·
[Explicit query result](../../../../examples/fava-repl/modules/fava/mod.rs#L723-L739) ·
[Automatic query result](../../../../examples/fava-repl/src/engine.rs#L1067-L1103)
