# The Swift guide and the main check list disagree

The verification rules give Bazel the repository checks and say Cargo runs no check there.
The Swift guide nevertheless lists Cargo formatting and code checks in its “whole proof”
sequence. It also requires running Bazel with Swift bindings enabled, but the main testing guide
lists only the default checks. Following the main commands misses the check that verifies the
generated Swift package has one public way to call profile and follow operations. In the audit's
default test run, Bazel skipped that named target by design.
[Repository rule](../../docs/specs/verification.md#L805)
[Swift proof commands](../../docs/specs/swift-bindings.md#L1286)
[Main commands](../../docs/testing.md#checks)
[Swift visibility target](../../crates/fava-cli/BUILD.bazel#L23)

The packaging command itself deliberately uses Cargo to build a consumer's native library for
iOS. That job differs from running two Rust checks on the same repository.
[Build-tool responsibilities](../../docs/specs/verification.md#L993)

**Advice.** Keep one repository check list and link to it from the Swift guide. Mark the extra
Bazel mode for bindings explicitly. Document real Swift app runs and iOS package generation as
separate evidence. Principles III and IV apply to competing instructions as well as competing code.
