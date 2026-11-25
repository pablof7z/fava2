# Architecture audit inventory

At `c64ee034`, the audit covers the root workspace, the separate relay fixture, first-party Swift apps and bindings, terminal fixtures, and build tooling. [Package-by-package coverage](coverage/README.md)

## Package and target inventory

- [Root Cargo workspace](../../Cargo.toml) covers first-party libraries, examples, and Swift fixtures. [Bazel root](../../BUILD.bazel) supplies the build configuration and the external relay target.
- [Separate relay fixture](../../fixtures/nostr-rs-relay/Cargo.toml) pins the relay dependency. [Fixture Bazel declaration](../../fixtures/nostr-rs-relay/BUILD.bazel) exports its manifests.
- [fava-groups-native](../../examples/fava-groups/crates/fava-groups-native/Cargo.toml) builds through Cargo in the [iPhone packaging path](../../examples/fava-groups/README.md#build-and-run). [fava-showcase-native](../../examples/fava-showcase/crates/fava-showcase-native/BUILD.bazel) has its own Bazel library rule.

## Declared internal package dependencies

The Swift-enabled Bazel library graph matches the Cargo production dependency graph apart from the Cargo-only `fava-groups-native`. The default graph omits the optional `fava-uniffi` edges. The Cargo production graph is acyclic. Runtime ownership can still form a cycle. [Cargo workspace](../../Cargo.toml) · [Swift build setting](../../BUILD.bazel) · [Outbox retention](../connections-and-delivery/outbox-keeps-fava-alive.md)

## Rust source checklist

The [package reviews](coverage/README.md) link to production code, first-party fixtures, benchmarks, and relevant tests. The [fava-repl entry point](../../examples/fava-repl/src/main.rs) reaches the separate binding modules.

## Swift, terminal, and build surfaces

[Swift and native apps](coverage/platform.md) · [Swift and relay fixtures](coverage/support.md) · [fava-repl](coverage/terminal.md) · [Swift generation rule](../../tools/uniffi.bzl)

## Public interface evidence

The [Symbol Gate configuration](../../.symbol-gate/policy.toml) covers selected Rust roots. Optional Rust bindings and generated Swift exports have separate build checks. [Swift verification](coverage/platform.md#verification-and-limits)
