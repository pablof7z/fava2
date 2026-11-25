---
audit_concern: Unnecessary work
audit_crates:
  - fava-repl
audit_subsystem: Tooling & Examples
audit_violation: unnecessary-work
audit_summary: "Interactive startup builds separate copies of the command registry for completion and evaluation."
audit_severity: Low
---

# Interactive startup builds the command registry twice

Interactive startup builds one registry for completion and another for evaluation. Each also
rebuilds all definitions to account for partial test mounts. No divergence or startup cost was
measured.

Build definitions once and share the registry. Keep the test harness able to provide a partial
mount.

[Completion startup](../../../../examples/fava-repl/src/app.rs#L158-L187) ·
[Evaluation startup](../../../../examples/fava-repl/src/run.rs#L125-L145) ·
[Registry construction](../../../../examples/fava-repl/src/module.rs#L290-L328) ·
[Registered modules](../../../../examples/fava-repl/modules/mod.rs#L70-L104)
