---
audit_concern: Verification
audit_crates:
  - fava-uniffi-bench
audit_subsystem: Swift Feed Benchmark
audit_violation: verification-gap
audit_summary: "The Swift feed benchmark exercises local publications where it claims to simulate relay arrivals."
audit_severity: Low
---

# The Swift feed benchmark loads notes through local publication

The Swift feed benchmark starts local publications for pre-signed events with no routers and turns
relay use off. The timed path includes publication start and Rust-to-Swift delivery. Relay ingest,
verification, and true SwiftUI rendering or scrolling are outside that measurement.

Label results as local publication delivery. Add a relay-arrival measurement only when a decision
needs it.

[Rig and stated arrival](../../../../crates/fava-uniffi-bench/src/feed_rig.rs#L40-L91) ·
[Local feed and prepared batches](../../../../crates/fava-uniffi-bench/src/feed_rig.rs#L93-L111) ·
[Clock boundaries](../../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift#L238-L256) ·
[Delivery timing](../../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift#L294-L315) ·
[Benchmark descriptions](../../../../crates/fava-uniffi-bench/README.md#L31-L46) ·
[ID comparison loops](../../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift#L258-L292)
