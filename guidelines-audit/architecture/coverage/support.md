# Test support, benchmarks, and fixtures

## Findings

- [The delivery benchmark checks a total that cannot identify a missed observer](../findings/support/delivery-benchmark-counts-callbacks-without-checking-delivery.md)
- [A misspelled delivery benchmark store is printed as if it ran](../findings/support/delivery-benchmark-label-can-claim-the-wrong-store.md)
- [Several helpers repeat the same store that discards publications](../findings/support/no-op-publication-store-is-repeated.md)
- [Three fixture relays maintain copies of their WebSocket reader](../findings/support/fixture-relays-copy-their-websocket-machinery.md)
- [Two cleanup checks rebind an arbitrary port instead of the one the child used](../findings/support/lifetime-check-rebinds-a-different-port.md)
- [The Swift feed benchmark loads notes through local publication](../findings/support/swift-feed-benchmark-uses-local-publications.md)
- [Rewriting corpus tags forces an unrelated event content copy](../findings/support/corpus-tag-rewriter-forces-an-event-content-copy.md)

## Responsibilities

- `fava-test-support` supplies stable identities and signed events. `event-samples` owns sample workloads and uses ordinary verified event reads. [Test identity](../../../crates/fava-test-support/src/lib.rs) · [Corpus](../../../examples/crates/event-samples/src/lib.rs)
- `fava-delivery-bench` measures cache delivery. `fava-uniffi-bench` measures Rust–Swift value and live-feed crossings. [Delivery workload](../../../crates/fava-delivery-bench/src/main.rs) · [Crossings](../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift)
- `e2e-support` owns fixture process lifetimes, readiness, and controlled faults. `fava-e2e-relay-fixture` pins the external relay. [Fixtures](../../../examples/crates/e2e-support/live/README.md) · [Relay fixture](../../../fixtures/nostr-rs-relay/README.md)
- `swift-fava-native` exercises app flows. `swift-pipeline-native` isolates Swift bindings and live updates. [App-flow fixture](../../../fixtures/swift-fava/README.md) · [Pipeline fixture](../../../fixtures/swift-pipeline/README.md)

## Verification and limits

Scoped support and sample Bazel tests passed. Swift-enabled native fixture libraries built. Local runs reproduced the benchmark label and cleanup witness issues. The vendored relay internals, Swift package execution, and release performance were outside these checks.
