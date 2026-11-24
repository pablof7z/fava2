# Architecture review tracker

The [inventory](../inventory.md) lists 48 first-party Rust packages and their authored sources.
This tracker links each package to its review. The production paths get the full operations and
ownership review. Test fixtures and benchmarks get a separate review of their purpose, their
production dependencies, and what their results can establish.

| Area | Packages | Review |
| --- | --- | --- |
| Routing | `fava-routing` | [Reviewed](../routing-pilot.md) |
| Event acceptance and storage | `fava-event-model`, `fava-event-store`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-events` | [Reviewed](storage.md) |
| Reading and feed | `fava-observations`, `fava-subscriptions`, `fava-feed` | [Reviewed](reading.md) |
| Relay and network | `fava-relay`, `fava-relay-pools`, `fava-transport-websocket`, `fava-transport-mock` | [Reviewed](relay.md) |
| Publication | `fava-publications`, `fava-publications-store-json`, `fava-publications-store-memory` | [Reviewed](publication.md) |
| Assembly and router providers | `fava`, `fava-scope`, `fava-router-app`, `fava-router-fallback`, `fava-router-outbox` | [Reviewed](assembly.md) |
| Shared operations | `fava-primitives`, `fava-event-builder`, `fava-live`, `fava-nip19`, `fava-nip49`, `fava-signer`, `fava-signer-local`, `fava-encryption-store`, `fava-encryption-store-fs` | [Reviewed](foundations.md) |
| App protocol operations | `fava-nip51`, `fava-profile`, `fava-follows`, `fava-simple-groups` | [Reviewed](protocols.md) |
| Swift, native apps, and packages | `fava-cli`, `fava-uniffi`, `fava-uniffi-macros`, `fava-groups-native`, `fava-showcase-native` | [Reviewed](platform.md) |
| Test and performance support | `fava-test-support`, `fava-delivery-bench`, `fava-uniffi-bench`, `e2e-support`, `event-samples`, `fava-e2e-relay-fixture`, `swift-fava-native`, `swift-pipeline-native` | [Reviewed](support.md) |
| Terminal example | `fava-repl` | [Reviewed](terminal.md) |

The [inventory](../inventory.md#swift-terminal-and-build-surfaces) also identifies the authored
Swift sources and build scripts that sit outside individual Rust packages. The native app review
includes the independent Swift relay experiment. The cross-package
comparison uses the [inventory's dependency edges](../inventory.md#declared-internal-package-dependencies)
and the same decisions identified by separate package reviewers. [Cross-crate review](cross-boundary.md)
