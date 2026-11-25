---
audit_concern: Verification
audit_crates: ["fava"]
audit_subsystem: "Event Delivery Benchmark"
audit_violation: verification-gap
audit_summary: "The performance guide points to a removed benchmark while the available measurement covers a narrower workload."
audit_severity: Low
---

# The performance page points to a removed benchmark

The product guide points to the missing `crates/fava/tests/multiplexing.rs`. The described
replacement measures observer change delivery, a smaller workload. Keep the narrower result and
mark whole-path measurement across relays and readers as missing.

[Product performance goal](../../docs/specs/product.md#performance) ·
[Current diagnostic and historical limits](../../docs/specs/verification.md#benchmarks) ·
[Burst measurements](../../docs/measurements/observation-burst.md)
