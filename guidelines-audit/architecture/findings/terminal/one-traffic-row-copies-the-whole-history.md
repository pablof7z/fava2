---
audit_concern: Unnecessary work
audit_crates:
  - fava-repl
audit_subsystem: Traffic Log Inspection
audit_violation: unnecessary-work
audit_summary: "Opening a single traffic frame copies the entire log under the recording lock."
audit_severity: Low
---

# Opening one traffic frame copies the whole log

Printing a selected traffic frame calls the whole-log `entries` export under the same lock used for
recording. It copies everything before extracting one frame. Lock delay was not measured.

Read and copy one frame in the log owner. Keep full export for explicit `entries` reads.

[History append](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L71-L98) ·
[Frame action](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L435-L469) ·
[Whole-log conversion](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L537-L563) ·
[List indexing](../../../../examples/fava-repl/src/value.rs#L587-L608)
