---
audit_concern: Verification
---

# One command does not necessarily test every package

The default Bazel command selects tests under `crates/` and `examples/`. It leaves out two
`fixtures/` workspace packages and the iPhone groups Rust bridge has no Bazel package of its
own. Keep separate fixture, generated-package, and platform checks attached to the code they
exercise.

[Check command](../../docs/testing.md#checks) ·
[Package list](../../Cargo.toml) ·
[Swift verification](../../docs/specs/swift-bindings.md#verification) ·
[iPhone group proof](../../docs/measurements/nip29-iphone-proof.md) ·
[Competing Swift check lists](../examples-and-proof/swift-checks-have-two-owners.md)
