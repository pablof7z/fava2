---
audit_concern: Verification
audit_crates: ["fava-showcase-native"]
audit_subsystem: "Device Scroll Measurements"
audit_violation: verification-gap
audit_summary: "Both device runs reached 3,000 rows, with some hitch, latency, and profile request measurements still missing."
audit_severity: Low
---

# The phone scroll checks are incomplete

Both physical iPhone runs reached 3,000 rows. Only the empty-cache run produced a hitch figure.
Average row time leaves the requested 95th percentile open, and feed update timings and profile
requests per row are missing.

[Phone pass criteria](../../docs/specs/swift-bindings.md#L1252) ·
[Corrected phone run and results](../../docs/measurements/swift-showcase-scroll-device.md#run-2-2026-11-07-fling-cannot-tap-metrics-in-the-test) ·
[Simulator measurements](../../docs/measurements/swift-showcase-scroll-simulator.md)
