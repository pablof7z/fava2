# One command does not necessarily test every package

The verification spec presents the Rust checks as covering the workspace. The runbook's Bazel
command only selects test targets declared under `crates/` and `examples/`. Two Swift fixture
packages are workspace members under `fixtures/`, outside those patterns, and the iPhone groups
app's Rust bridge has a Cargo manifest but no Bazel package of its own. Its app and generated
package have documented checks of their own. The audit compared declared package locations with
the default command and reran that command. The separate phone and fixture runs remain outside
this result.
[Check command](../../docs/testing.md#checks) · [Package list](../../Cargo.toml) ·
[Swift verification](../../docs/specs/swift-bindings.md#verification) ·
[iPhone group proof](../../docs/measurements/nip29-iphone-proof.md)

The Swift guide also lists a separate set of commands for some of the same checks.
[Competing Swift check lists](../examples-and-proof/swift-checks-have-two-owners.md)

**Advice.** Identify the evidence needed for each surface rather than adding a second runner for
the same checks. A successful Rust run can support its stated graph. Changes to Swift or iOS also
need their applicable fixture, generated-package or device steps.
