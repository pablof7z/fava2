---
audit_concern: Verification
audit_crates: ["fava-relay"]
audit_subsystem: "Shared Request Scenarios"
audit_violation: verification-gap
audit_summary: "The Swift relay experiment covers four request-sharing scenarios and leaves production networking and maintenance costs open."
audit_severity: Low
---

# The two-language relay experiment checks one small part

Rust and the standalone Swift relay experiment pass four shared request-coalescing scenarios.
Rust already had the expanded behavior, and Swift records messages in memory. The run measures
shared scenarios and runner adaptation. It leaves production network behavior and the cost of
implementing the same new change in both languages open.

[Experiment results and scope](../../spikes/native-relay-contract/README.md#findings-and-limits) ·
[Four shared scenarios](../../crates/fava-relay/tests/features/request_grouping.feature) ·
[What the user authorized](../../docs/specs/native-contract-experiment.md#requested) ·
[Swift runner's setup and step definitions](../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L118)
