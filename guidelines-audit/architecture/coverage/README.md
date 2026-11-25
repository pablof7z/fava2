# Package coverage

The source audit at `c64ee034` includes the libraries, examples, fixtures, and benchmarks. The [build inventory](../inventory.md) identifies separate build paths and feature settings.

| Area | Packages | Review |
| --- | --- | --- |
| Routing | `fava-routing` | [Review](../routing-pilot.md) |
| Event acceptance and storage | `fava-event-model`, `fava-event-store`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-events` | [Review](storage.md) |
| Reading and feed | `fava-observations`, `fava-subscriptions`, `fava-feed` | [Review](reading.md) |
| Relay and network | `fava-relay`, `fava-relay-pools`, `fava-transport-websocket`, `fava-transport-mock` | [Review](relay.md) |
| Publication | `fava-publications`, `fava-publications-store-json`, `fava-publications-store-memory` | [Review](publication.md) |
| Assembly and router providers | `fava`, `fava-scope`, `fava-router-app`, `fava-router-fallback`, `fava-router-outbox` | [Review](assembly.md) |
| Shared operations | `fava-primitives`, `fava-event-builder`, `fava-live`, `fava-nip19`, `fava-nip49`, `fava-signer`, `fava-signer-local`, `fava-encryption-store`, `fava-encryption-store-fs` | [Review](foundations.md) |
| App protocol operations | `fava-nip51`, `fava-profile`, `fava-follows`, `fava-simple-groups` | [Review](protocols.md) |
| Swift, native apps, and packages | `fava-cli`, `fava-uniffi`, `fava-uniffi-macros`, `fava-groups-native`, `fava-showcase-native` | [Review](platform.md) |
| Test and performance support | `fava-test-support`, `fava-delivery-bench`, `fava-uniffi-bench`, `e2e-support`, `event-samples`, `fava-e2e-relay-fixture`, `swift-fava-native`, `swift-pipeline-native` | [Review](support.md) |
| Terminal example | `fava-repl` | [Review](terminal.md) |

[Cross-crate findings](cross-boundary.md)
