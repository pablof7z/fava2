---
audit_concern: Verification
audit_crates:
  - fava-delivery-bench
audit_subsystem: Tooling & Examples
audit_violation: verification-gap
audit_summary: "A misspelled backend argument silently runs memory but labels it with the misspelling."
audit_severity: Low
---

# A misspelled delivery benchmark store is printed as if it ran

`fava-delivery-bench` selects memory for every store argument except `sqlite` but prints the raw
name. The Bazel-built binary at `c64ee034` accepted `sqllite all 1 1 1` and printed `sqllite,all,1,`
in a smoke run.

Parse the supported store names once and use that value both to choose and label the backend.

[Arguments](../../../../benchmarks/fava-delivery-bench/README.md#L17-L23) ·
[Backend selection](../../../../benchmarks/fava-delivery-bench/src/main.rs#L243-L277) ·
[Reported label](../../../../benchmarks/fava-delivery-bench/src/main.rs#L446-L450) ·
[Argument read](../../../../benchmarks/fava-delivery-bench/src/main.rs#L485-L497)
