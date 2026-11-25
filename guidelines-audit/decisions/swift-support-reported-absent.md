---
audit_concern: Documentation
audit_crates: ["fava-cli", "fava-groups-native"]
audit_subsystem: "Swift Capability Status"
audit_violation: documentation-drift
audit_summary: "The platform notes describe Swift bindings and iOS as unbuilt despite the packaging and group app implementation."
audit_severity: Low
---

# The platform notes still describe a Rust-only library

The platform notes still describe Swift and iOS as unbuilt. The code has Rust-to-Swift packaging
and an iPhone group app. The independent Swift relay is a separate experiment. Point readers to
the current bindings and packaging evidence.

[Product](../../docs/specs/product.md#requested-not-met-by-master) ·
[Capabilities](../../docs/notes/wanted-capabilities.md#platform-bindings) ·
[Swift build history](../../docs/specs/swift-bindings.md#build-order-steps-1-to-7-are-built-step-7s-device-run-is-owed) ·
[Native relay experiment](../../docs/specs/native-contract-experiment.md)
