---
audit_concern: Verification
audit_crates: []
audit_subsystem: "NativeRelayContract · Scenario Table Handling"
audit_violation: verification-gap
audit_summary: "The Swift runner reports passing steps even when it ignores their unsupported tables."
audit_severity: Low
---

# The Swift scenario runner accepts tables it never checks

The Swift scenario parser accepts step tables, but only `their filters are:` consumes them. A
temporary feature with the table below on the last `CLOSE` assertion still reported 4/4 scenarios
and 35 steps passed. The canonical feature uses only supported syntax.

Reject tables on steps that cannot consume them.

```gherkin
      | expected_close_order |
      | bob-before-alice     |
```

[Table parser](../../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L48-L79) ·
[Step dispatch and only table reader](../../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L118-L205) ·
[Runner promise](../../../../spikes/native-relay-contract/README.md#L48-L59)
