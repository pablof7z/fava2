# Build inventory

## Package and target inventory

- The [root workspace](../../Cargo.toml) covers first-party Rust libraries, examples, and Swift fixtures. The [Bazel root](../../BUILD.bazel) defines the Swift build setting and the external relay target.
- The [separate relay fixture](../../fixtures/nostr-rs-relay/Cargo.toml) pins the relay dependency. Its [Bazel target](../../fixtures/nostr-rs-relay/BUILD.bazel) exports the manifests.
- [fava-groups-native](../../examples/fava-groups/crates/fava-groups-native/Cargo.toml) builds through Cargo in the [iPhone packaging path](../../examples/fava-groups/README.md#build-and-run). [fava-showcase-native](../../examples/fava-showcase/crates/fava-showcase-native/BUILD.bazel) has its own Bazel library rule.
- The [fava-repl entry point](../../examples/fava-repl/src/main.rs) reaches separate binding modules. The [Swift generation rule](../../tools/uniffi.bzl) owns binding generation for Bazel.

## Declared internal package dependencies

The Swift-enabled Bazel library graph matches the Cargo production dependency graph apart from the Cargo-only `fava-groups-native`. The default graph omits the optional `fava-uniffi` edges. The Cargo production graph is acyclic. The outbox router can still form a runtime ownership cycle. [Cargo workspace](../../Cargo.toml) · [Swift build setting](../../BUILD.bazel) · [Outbox retention](../connections-and-delivery/outbox-keeps-fava-alive.md)

## Public interfaces

The [Symbol Gate configuration](../../.symbol-gate/policy.toml) covers selected Rust roots. [Swift bindings](coverage/platform.md) have their own build checks.
