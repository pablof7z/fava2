---
audit_concern: Verification
audit_crates:
  - fava-delivery-bench
audit_subsystem: Tooling & Examples
audit_violation: verification-gap
audit_summary: "Counting callbacks without event and observer identity can hide missed delivery."
audit_severity: Low
---

# The delivery benchmark checks a total that cannot identify a missed observer

`fava-delivery-bench` times cumulative callback counts without event or observer identity. An extra
callback can hide missing delivery; an unmatched miss can stall the paced run. The burst run prints
a wrong total and exits successfully. Its forecast uses the same matcher and therefore does not
independently check that rule.

Fail on an overdue run or wrong count. Verify event/observer pairs in a small untimed run before
claiming complete delivery.

[Benchmark promise](../../../../benchmarks/fava-delivery-bench/README.md#L3-L7) ·
[Callback and expectation](../../../../benchmarks/fava-delivery-bench/src/main.rs#L303-L337) ·
[Paced wait](../../../../benchmarks/fava-delivery-bench/src/main.rs#L345-L369) ·
[Burst result](../../../../benchmarks/fava-delivery-bench/src/main.rs#L413-L476)
