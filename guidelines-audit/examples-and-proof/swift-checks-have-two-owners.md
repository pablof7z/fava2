---
audit_concern: Verification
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
