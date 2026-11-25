---
audit_concern: Unnecessary work
audit_crates:
  - fava-repl
audit_subsystem: Tooling & Examples
audit_violation: unnecessary-work
audit_summary: "Attaching a widget still serializes the command result to JSON and discards it."
audit_severity: Low
---

# Attaching a terminal widget also serializes its unused text result

`fava-repl` renders a statement to JSON before checking whether an attached widget owns the output.
A feed can serialize events and relay rows that its typed card reads independently and whose JSON is
discarded.

Choose text or widget output before rendering.

[Result serialization and widget decision](../../../../examples/fava-repl/src/engine.rs#L1183-L1248) ·
[Native values invoke their renderer](../../../../examples/fava-repl/src/value.rs#L533-L549) ·
[Feed result JSON](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L187-L194) ·
[Feed object's renderer](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L243-L267)
