# Assembly, scope, and router providers

## Findings

- [Assembly and provider findings](../findings/assembly/README.md)
- [Outbox router retains its installer](../../connections-and-delivery/outbox-keeps-fava-alive.md) · [Later settings can split earlier clones](../../connections-and-delivery/setup-splits-shared-owners.md)
- [App and fallback duplicate relay-list editing](../findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md) · [Fallback can miss per-filter demand](../../connections-and-delivery/fallback-loses-filters.md)

## Ownership

- `fava` assembles the session, stores, subscriptions, publications, and app builders. Generic composition serves the profile, follow, and group crates. [Facade](../../../crates/fava/src/lib.rs) · [Group composition](../../../crates/fava-simple-groups/src/composition.rs)
- `fava-scope` resolves the signer and relay policy for an operation. Reads, subscriptions and publications apply the resolved policy. [Scope](../../../crates/fava-scope/src/lib.rs) · [Relay demand](../../../crates/fava-subscriptions/src/lib.rs#L553-L652)
- `fava-router-app` supplies configured destinations, `fava-router-fallback` covers remaining demand, and `fava-router-outbox` discovers author and recipient relays. `fava-routing` combines their answers. [Provider behavior](../routing-pilot.md#inputs-ownership-and-callers)
- `fava` exposes its Rust builders and held live sources to Swift. [Projection](../../../crates/fava/src/uniffi.rs) · [Swift lifecycle fixture](../../../fixtures/swift-fava/Tests/SwiftFavaTests/HeldLiveTests.swift)

## Verification

The library targets built with `--//:uniffi`. A scoped Bazel run failed one assertion about a missing wire `CLOSE`. It passed in isolation and the cause remains open. No SwiftUI or live relay run covered these findings. [Failing assertion](../../../crates/fava/tests/close_on_eose.rs#L112-L135)
