---
audit_concern: Verification
audit_crates: ["fava-cli"]
audit_subsystem: "Swift Visibility Checks"
audit_violation: verification-gap
audit_summary: "Default Bazel skips the Swift visibility test while the Swift guide adds a separate Cargo checklist."
audit_severity: Low
---

# The Swift guide and the main check list disagree

The Swift guide adds Cargo checks to the Bazel checklist. It also describes a Swift visibility
test that default Bazel skips. Keep one list and name the Swift-specific check explicitly.
Cargo’s separate job of building the iOS consumer package still belongs in the packaging guide.

[Repository rule](../../docs/specs/verification.md#L805) ·
[Swift proof commands](../../docs/specs/swift-bindings.md#L1286) ·
[Main commands](../../docs/testing.md#checks) ·
[Swift visibility target](../../crates/fava-cli/BUILD.bazel#L23) ·
[Build-tool responsibilities](../../docs/specs/verification.md#L993)
