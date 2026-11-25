---
audit_concern: Responsibility
audit_crates: ["fava"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: srp
audit_summary: "A Swift live property with its source already supplied still traps if the Fava environment is absent."
audit_severity: Medium
---

# An already supplied Swift live source still requires a library environment

The direct `@Live` initializer already has its source, but the shared update path traps without a
`fava` environment. Existing fixtures and publication views supply one. The path was not run on a
device.

Resolve the environment only for the initializer that needs it. Use the same slot update and
source-identity rules.

[Direct source and update](../../../../crates/fava/swift/LiveProperty.swift#L47-L77) ·
[Fixture form](../../../../fixtures/swift-fava/Tests/SwiftFavaTests/HeldLiveTests.swift#L47-L62) ·
[Group publication view](../../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L219-L239) ·
[Showcase publication view](../../../../examples/fava-showcase/ios/Sources/Tabs.swift#L215-L236)
