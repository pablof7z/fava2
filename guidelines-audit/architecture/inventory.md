# Architecture audit inventory

**Snapshot:** `c64ee034`. This inventory identifies what the review must account for. A listed
package, source file, dependency, or public declaration has no review verdict here. Use the source
lists to see gaps between the build and the human review.

## What is in scope

The root Cargo workspace reports 47 packages: 40 under `crates/`, five under `examples/`, and two
under `fixtures/`. The ordinary relay fixture is a 48th package in a separate Cargo workspace.
The first-party tree has 242 tracked Rust files in those packages: 153 in `crates/`, 86 in
`examples/`, and three in `fixtures/`. The lists below include support and tests so they have
an explicit place in the map. Prioritize the library paths app code runs when interpreting results.
[Root workspace](../../Cargo.toml) · [Relay fixture workspace](../../fixtures/nostr-rs-relay/Cargo.toml)

- [Package and target inventory](#package-and-target-inventory)
- [Declared internal package dependencies](#declared-internal-package-dependencies)
- [Rust source checklist](#rust-source-checklist)
- [Swift, terminal, and build surfaces](#swift-terminal-and-build-surfaces)
- [How the inventory was checked](#how-the-inventory-was-checked)

Bazel lists 143 distinct Rust rule labels: 117 in `crates/`, 23 in `examples/`, and three in
`fixtures/`. It declares 41 libraries, six binaries, one procedural macro, one static library,
60 test rules, and 34 documentation test rules. The configured query returns 145 rows for the
same labels in both modes. The macro and the terminal build program each appear in two build
configurations. These are rule counts. A rule can exercise many cases, reuse files from a sibling
target, or skip a check outside its required configuration.
[Testing guide](../../docs/testing.md) · [Swift build setting](../../BUILD.bazel)

The declared Bazel Rust source inputs contain 240 tracked files. The two outside those source
inputs are `fava-groups-native`, built through Cargo for the iPhone example, and the separate
Cargo relay fixture's `src/lib.rs`. The relay fixture's Bazel directory exports its manifests.
The root relay alias points to the external relay built from the pinned dependency. The iPhone
showcase's other native bridge, `fava-showcase-native`, has its own Bazel library rule.
[Groups build instructions](../../examples/fava-groups/README.md#build-and-run) ·
[Relay fixture build](../../fixtures/nostr-rs-relay/BUILD.bazel) · [Root relay alias](../../BUILD.bazel) ·
[Showcase bridge](../../examples/fava-showcase/crates/fava-showcase-native/BUILD.bazel)

## How to read the package lists

Package names and target kinds come from Cargo's local manifest inspection. The **Bazel rules**
column shows declared rules in the package directory. The **Rust files** list gives every tracked
Rust file under that package and keeps test paths visible. Some files under `src/` are test
modules selected only in test builds. The terminal's root reaches a separate `modules/` tree by
an explicit Rust path. Inline modules are recorded below the lists. Actual compilation and
testing still use Bazel. [Terminal module root](../../examples/fava-repl/src/main.rs)

**Normal** means a declared package dependency for a non-test target. An asterisk marks a
dependency selected by a Cargo feature. **Development** means a dependency available to Cargo
tests and related targets. In the default Bazel configuration there are 200 distinct local
dependency pairs across package directories from non-test Rust rules and 179 from test or
documentation test rules. With Swift enabled those numbers are 221 and 184. The table includes
all 232 normal and 108 development pairs declared by Cargo. After excluding the 11
`fava-groups-native` pairs, the configured Swift-enabled Bazel non-test package pairs and
Cargo normal pairs match. In the default configuration the 21 optional pairs to
`fava-uniffi` are also absent. Test pairs come from different target models. A build edge does
not identify which method is called, who owns a rule, or how long an object stays alive.

A walk of the local Cargo normal-dependency edges found no package dependency cycle. This result
cannot detect a cycle in objects created at runtime. The existing ownership finding about
`fava-router-outbox` concerns such an object cycle.
[Outbox ownership finding](../connections-and-delivery/outbox-keeps-fava-alive.md)

## Review groups

| Group | Main paths to follow |
| --- | --- |
| Construction and protocol features | Primitives, event drafts, public and private list edits, profile/follow/group operations, signers, encryption and export formats. Follow both app and Swift entry points into common behavior. |
| Event acceptance and reading | Event changes, storage, SQLite and memory adapters, observation selection, subscriptions, and feed paging. Follow one event through admission, retention, replacement, removal, and delivery. |
| Relay work and publication | Assembly, scope, routing and providers, relay pool, transport, relay requests, publication and persistence. Follow read and delivery decisions both as a request starts and when it ends. |
| Binding and application boundaries | Swift binding helpers, generation tool, terminal, iPhone examples, fixtures and benchmarks. Separate library policy from display, app policy and test machinery. |

The largest individual files are leads for reading, not judgments about design. The current
line counts include comments and inline tests. The largest production-path files under `crates/`
include `fava-publications/src/lib.rs` (2,921), `fava-subscriptions/src/lib.rs` (2,202),
`fava-feed/src/lib.rs` (2,024), `fava/src/lib.rs` (1,759), and `fava-live/src/lib.rs` (1,702).
The terminal's `src/app.rs` is 2,935 lines. Check their separate decisions, behavior when state
changes, and reasons to change. A shorter file can still put a decision in the wrong package.

## Public interface evidence

The package list includes the available target types. A source search for lines starting with
plain `pub` followed by an item is a lead for inspecting the interface. Public items behind
private modules, a function and its re-export, public fields, trait members without explicit
`pub`, and items created by macros can make source counts differ from compiler-visible
interfaces. The historical compiler inventory used a different revision.

The current Symbol Gate policy lists 23 roots and excludes test and generated code. Its configured
command does not request the Swift feature. The roots omit these 17 packages under `crates/`:
`fava-cli`, `fava-delivery-bench`, `fava-encryption-store`, `fava-encryption-store-fs`,
`fava-event-builder`, `fava-nip19`, `fava-nip49`, `fava-nip51`, `fava-primitives`,
`fava-publications-store-memory`, `fava-relay-pools`, `fava-simple-groups`, `fava-test-support`,
`fava-transport-mock`, `fava-uniffi`, `fava-uniffi-bench`, and `fava-uniffi-macros`.
The policy can supplement a review of the selected Rust interface. It cannot establish a full
inventory of all crate roots, feature settings, or generated Swift exports. This snapshot uses
the source lists and configured build edges below. It does not claim a current compiler export
census.
[Symbol Gate policy](../../.symbol-gate/policy.toml) · [Swift generation rule](../../tools/uniffi.bzl)

## Package and target inventory

| Package and manifest | Cargo targets | Bazel Rust rules | Tracked Rust files |
| --- | --- | --- | ---: |
| [fava-encryption-store-fs](../../crates/encryption-store/fs/Cargo.toml) | lib 1 | library 1, test 1 | 2 |
| [fava-event-store-memory](../../crates/event-store/memory/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 1 |
| [fava-event-store-sqlite](../../crates/event-store/sqlite/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 4 |
| [fava-cli](../../crates/fava-cli/Cargo.toml) | bin 1 | binary 1, test 2 | 4 |
| [fava-delivery-bench](../../crates/fava-delivery-bench/Cargo.toml) | bin 1 | binary 1 | 1 |
| [fava-encryption-store](../../crates/fava-encryption-store/Cargo.toml) | lib 1 | library 1 | 1 |
| [fava-event-builder](../../crates/fava-event-builder/Cargo.toml) | lib 1, test 1 | doc test 1, library 1, test 2 | 4 |
| [fava-event-model](../../crates/fava-event-model/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 1 |
| [fava-event-store](../../crates/fava-event-store/Cargo.toml) | lib 1, test 2 | doc test 1, library 1, test 2 | 5 |
| [fava-events](../../crates/fava-events/Cargo.toml) | lib 1, test 1 | doc test 1, library 1, test 2 | 3 |
| [fava-feed](../../crates/fava-feed/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 8 |
| [fava-follows](../../crates/fava-follows/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 3 |
| [fava-live](../../crates/fava-live/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-nip19](../../crates/fava-nip19/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 3 |
| [fava-nip49](../../crates/fava-nip49/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-nip51](../../crates/fava-nip51/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-observations](../../crates/fava-observations/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 13 |
| [fava-primitives](../../crates/fava-primitives/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 14 |
| [fava-profile](../../crates/fava-profile/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 4 |
| [fava-publications](../../crates/fava-publications/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-relay-pools](../../crates/fava-relay-pools/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-relay](../../crates/fava-relay/Cargo.toml) | lib 1, test 2 | doc test 1, library 1, test 3 | 9 |
| [fava-routing](../../crates/fava-routing/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-scope](../../crates/fava-scope/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-signer-local](../../crates/fava-signer-local/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 5 |
| [fava-signer](../../crates/fava-signer/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 3 |
| [fava-simple-groups](../../crates/fava-simple-groups/Cargo.toml) | lib 1, test 1 | doc test 1, library 1, test 2 | 10 |
| [fava-subscriptions](../../crates/fava-subscriptions/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 1 |
| [fava-test-support](../../crates/fava-test-support/Cargo.toml) | lib 1 | library 1 | 1 |
| [fava-transport-mock](../../crates/fava-transport-mock/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 1 |
| [fava-transport-websocket](../../crates/fava-transport-websocket/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 4 |
| [fava-uniffi-bench](../../crates/fava-uniffi-bench/Cargo.toml) | staticlib 1 | library 1 | 2 |
| [fava-uniffi-macros](../../crates/fava-uniffi-macros/Cargo.toml) | proc-macro 1 | proc macro 1 | 1 |
| [fava-uniffi](../../crates/fava-uniffi/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava](../../crates/fava/Cargo.toml) | lib 1, test 3 | doc test 1, library 1, test 4 | 17 |
| [fava-publications-store-json](../../crates/publications-store/json/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [fava-publications-store-memory](../../crates/publications-store/memory/Cargo.toml) | lib 1 | doc test 1, library 1 | 1 |
| [fava-router-app](../../crates/routers/app/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 3 |
| [fava-router-fallback](../../crates/routers/fallback/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 4 |
| [fava-router-outbox](../../crates/routers/outbox/Cargo.toml) | lib 1 | doc test 1, library 1, test 1 | 2 |
| [e2e-support](../../examples/crates/e2e-support/Cargo.toml) | test 1 | test 1 | 1 |
| [event-samples](../../examples/crates/event-samples/Cargo.toml) | bin 2, lib 1 | binary 2, doc test 1, library 1, test 1 | 3 |
| [fava-groups-native](../../examples/fava-groups/crates/fava-groups-native/Cargo.toml) | staticlib 1 | — | 1 |
| [fava-repl](../../examples/fava-repl/Cargo.toml) | bin 1, custom-build 1, test 13 | binary 2, test 14 | 80 |
| [fava-showcase-native](../../examples/fava-showcase/crates/fava-showcase-native/Cargo.toml) | staticlib 1 | library 1 | 1 |
| [fava-e2e-relay-fixture](../../fixtures/nostr-rs-relay/Cargo.toml) | lib 1 | — | 1 |
| [swift-fava-native](../../fixtures/swift-fava/Cargo.toml) | staticlib 1 | library 1, static library 1 | 1 |
| [swift-pipeline-native](../../fixtures/swift-pipeline/Cargo.toml) | staticlib 1 | library 1 | 1 |

## Declared internal package dependencies

| Package | Normal | Development |
| --- | --- | --- |
| `fava-encryption-store-fs` | `fava-encryption-store`, `fava-primitives` | — |
| `fava-event-store-memory` | `fava-event-model`, `fava-event-store`, `fava-primitives` | `fava-event-builder`, `fava-test-support` |
| `fava-event-store-sqlite` | `fava-event-model`, `fava-event-store`, `fava-primitives`, `fava-uniffi`* | `fava-event-builder`, `fava-test-support` |
| `fava-cli` | — | — |
| `fava-delivery-bench` | `fava-event-builder`, `fava-event-model`, `fava-event-store`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-events`, `fava-live`, `fava-observations`, `fava-primitives`, `fava-test-support` | — |
| `fava-encryption-store` | `fava-primitives` | — |
| `fava-event-builder` | `fava-nip19`, `fava-primitives`, `fava-uniffi`* | — |
| `fava-event-model` | `fava-primitives` | `fava-event-builder`, `fava-test-support` |
| `fava-event-store` | `fava-event-model`, `fava-primitives`, `fava-uniffi`* | `fava-event-builder`, `fava-event-store-sqlite`, `fava-test-support` |
| `fava-events` | `fava-event-model`, `fava-event-store`, `fava-primitives` | `fava-event-builder`, `fava-event-store-sqlite`, `fava-test-support` |
| `fava-feed` | `fava`, `fava-live`, `fava-primitives`, `fava-uniffi`* | `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-publications`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock` |
| `fava-follows` | `fava`, `fava-event-builder`, `fava-nip51`, `fava-primitives`, `fava-uniffi`* | `fava-event-store`, `fava-event-store-memory`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock` |
| `fava-live` | — | — |
| `fava-nip19` | `fava-primitives`, `fava-uniffi`* | — |
| `fava-nip49` | — | `fava-signer-local` |
| `fava-nip51` | `fava-event-builder`, `fava-primitives` | — |
| `fava-observations` | `fava-event-model`, `fava-events`, `fava-live`, `fava-primitives` | `fava-event-builder`, `fava-event-store`, `fava-event-store-sqlite`, `fava-test-support` |
| `fava-primitives` | `fava-uniffi`* | — |
| `fava-profile` | `fava`, `fava-event-builder`, `fava-live`, `fava-primitives`, `fava-uniffi`* | `fava-event-store`, `fava-event-store-memory`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-routing`, `fava-test-support`, `fava-transport-mock` |
| `fava-publications` | `fava-event-builder`, `fava-event-model`, `fava-live`, `fava-primitives`, `fava-relay`, `fava-routing`, `fava-scope`, `fava-signer`, `fava-uniffi`* | `fava-test-support`, `fava-transport-mock` |
| `fava-relay-pools` | `fava-event-model`, `fava-live`, `fava-primitives`, `fava-relay`, `fava-uniffi`* | `fava-transport-mock` |
| `fava-relay` | `fava-event-model`, `fava-live`, `fava-primitives`, `fava-uniffi`* | `fava-test-support`, `fava-transport-mock` |
| `fava-routing` | `fava-live`, `fava-primitives` | `fava-event-builder`, `fava-test-support` |
| `fava-scope` | `fava-primitives`, `fava-signer`, `fava-uniffi`* | `fava-test-support` |
| `fava-signer-local` | `fava-nip19`, `fava-primitives`, `fava-signer`, `fava-uniffi`* | `fava-event-builder` |
| `fava-signer` | `fava-event-builder`, `fava-primitives`, `fava-uniffi`* | — |
| `fava-simple-groups` | `fava`, `fava-event-builder`, `fava-live`, `fava-nip51`, `fava-primitives`, `fava-uniffi`* | `fava-event-store`, `fava-event-store-memory`, `fava-feed`, `fava-follows`, `fava-publications-store-memory`, `fava-relay`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock` |
| `fava-subscriptions` | `fava-event-model`, `fava-live`, `fava-primitives`, `fava-relay`, `fava-routing`, `fava-scope` | `fava-test-support`, `fava-transport-mock` |
| `fava-test-support` | `fava-event-builder`, `fava-primitives`, `fava-signer`, `fava-signer-local` | — |
| `fava-transport-mock` | `fava-primitives`, `fava-relay` | `fava-event-model`, `fava-test-support` |
| `fava-transport-websocket` | `fava-primitives`, `fava-relay`, `fava-uniffi`* | `fava-event-model` |
| `fava-uniffi-bench` | `fava`, `fava-event-store`, `fava-event-store-memory`, `fava-feed`, `fava-live`, `fava-primitives`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock`, `fava-uniffi` | — |
| `fava-uniffi-macros` | — | — |
| `fava-uniffi` | `fava-live`, `fava-uniffi-macros` | — |
| `fava` | `fava-encryption-store`, `fava-event-builder`, `fava-event-model`, `fava-event-store`, `fava-events`, `fava-live`, `fava-observations`, `fava-primitives`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-routing`, `fava-scope`, `fava-signer`, `fava-subscriptions`, `fava-uniffi`* | `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-publications-store-json`, `fava-router-outbox`, `fava-signer-local`, `fava-test-support`, `fava-transport-mock` |
| `fava-publications-store-json` | `fava-publications`, `fava-uniffi`* | `fava-event-builder`, `fava-event-model`, `fava-primitives`, `fava-scope`, `fava-test-support` |
| `fava-publications-store-memory` | `fava-publications` | `fava-event-builder`, `fava-event-model`, `fava-primitives`, `fava-scope`, `fava-test-support` |
| `fava-router-app` | `fava`, `fava-live`, `fava-primitives`, `fava-routing`, `fava-uniffi`* | `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-publications-store-json`, `fava-relay`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock` |
| `fava-router-fallback` | `fava`, `fava-live`, `fava-primitives`, `fava-routing`, `fava-uniffi`* | `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-publications-store-json`, `fava-relay`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock` |
| `fava-router-outbox` | `fava`, `fava-live`, `fava-primitives`, `fava-routing`, `fava-uniffi`* | `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-publications`, `fava-publications-store-json`, `fava-relay`, `fava-relay-pools`, `fava-test-support`, `fava-transport-mock` |
| `e2e-support` | — | — |
| `event-samples` | `fava`, `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-primitives`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-signer`, `fava-signer-local`, `fava-transport-websocket` | `fava-test-support`, `fava-transport-mock` |
| `fava-groups-native` | `fava`, `fava-event-builder`, `fava-event-store-sqlite`, `fava-feed`, `fava-nip19`, `fava-primitives`, `fava-publications-store-json`, `fava-relay-pools`, `fava-signer-local`, `fava-simple-groups`, `fava-transport-websocket` | — |
| `fava-repl` | `fava`, `fava-event-builder`, `fava-event-model`, `fava-event-store`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-feed`, `fava-follows`, `fava-live`, `fava-nip19`, `fava-nip49`, `fava-primitives`, `fava-publications`, `fava-publications-store-memory`, `fava-relay`, `fava-relay-pools`, `fava-router-app`, `fava-router-fallback`, `fava-router-outbox`, `fava-signer`, `fava-signer-local`, `fava-simple-groups`, `fava-transport-websocket` | `fava-test-support`, `fava-transport-mock` |
| `fava-showcase-native` | `fava`, `fava-event-builder`, `fava-event-store-sqlite`, `fava-feed`, `fava-follows`, `fava-nip19`, `fava-primitives`, `fava-profile`, `fava-publications-store-json`, `fava-relay-pools`, `fava-router-fallback`, `fava-router-outbox`, `fava-signer-local`, `fava-transport-websocket`, `fava-uniffi` | — |
| `fava-e2e-relay-fixture` | — | — |
| `swift-fava-native` | `fava`, `fava-event-builder`, `fava-event-store-sqlite`, `fava-feed`, `fava-follows`, `fava-nip19`, `fava-primitives`, `fava-profile`, `fava-publications-store-json`, `fava-relay-pools`, `fava-router-app`, `fava-router-fallback`, `fava-router-outbox`, `fava-signer-local`, `fava-transport-websocket`, `fava-uniffi` | — |
| `swift-pipeline-native` | `fava-live`, `fava-nip19`, `fava-primitives`, `fava-uniffi` | — |

## Rust source checklist

Each list uses paths relative to the linked package directory. Parenthesized counts are
authored functions and methods in the files listed. They include tests and feature-gated
declarations. They count authored syntax, regardless of public visibility or whether a
configured build compiles that declaration. Trait defaults, associated functions, and
method implementations can increase the count without creating separate public operations.

- [fava-encryption-store-fs](../../crates/encryption-store/fs/Cargo.toml) (6 functions, 3 methods):
  `src/lib.rs`, `src/tests.rs`.
- [fava-event-store-memory](../../crates/event-store/memory/Cargo.toml) (10 functions, 6 methods):
  `src/lib.rs`.
- [fava-event-store-sqlite](../../crates/event-store/sqlite/Cargo.toml) (42 functions, 8 methods):
  `src/lib.rs`, `src/records.rs`, `src/uniffi.rs`, `src/values.rs`.
- [fava-cli](../../crates/fava-cli/Cargo.toml) (29 functions, 0 methods):
  `src/main.rs`, `src/swift.rs`, `src/swift/tests.rs`, `swift_visibility_test.rs`.
- [fava-delivery-bench](../../crates/fava-delivery-bench/Cargo.toml) (9 functions, 15 methods):
  `src/main.rs`.
- [fava-encryption-store](../../crates/fava-encryption-store/Cargo.toml) (0 functions, 2 methods):
  `src/lib.rs`.
- [fava-event-builder](../../crates/fava-event-builder/Cargo.toml) (70 functions, 29 methods):
  `src/lib.rs`, `src/tests.rs`, `src/uniffi.rs`, `tests/bdd.rs`.
- [fava-event-model](../../crates/fava-event-model/Cargo.toml) (6 functions, 2 methods):
  `src/lib.rs`.
- [fava-event-store](../../crates/fava-event-store/Cargo.toml) (28 functions, 40 methods):
  `src/lib.rs`, `src/uniffi.rs`, `tests/bdd.rs`, `tests/read_visible.rs`, `tests/support/mod.rs`.
- [fava-events](../../crates/fava-events/Cargo.toml) (63 functions, 43 methods):
  `src/lib.rs`, `src/verify.rs`, `tests/bdd.rs`.
- [fava-feed](../../crates/fava-feed/Cargo.toml) (83 functions, 108 methods):
  `src/lib.rs`, `src/sources.rs`, `src/tests.rs`, `src/tests/boundary.rs`, `src/tests/changes.rs`, `src/tests/dynamic.rs`, `src/uniffi.rs`, `src/uniffi/tests.rs`.
- [fava-follows](../../crates/fava-follows/Cargo.toml) (28 functions, 10 methods):
  `src/lib.rs`, `src/uniffi.rs`, `src/uniffi/tests.rs`.
- [fava-live](../../crates/fava-live/Cargo.toml) (58 functions, 68 methods):
  `src/derived.rs`, `src/lib.rs`.
- [fava-nip19](../../crates/fava-nip19/Cargo.toml) (35 functions, 2 methods):
  `src/lib.rs`, `src/tests.rs`, `src/uniffi.rs`.
- [fava-nip49](../../crates/fava-nip49/Cargo.toml) (29 functions, 1 methods):
  `src/lib.rs`, `src/tests.rs`.
- [fava-nip51](../../crates/fava-nip51/Cargo.toml) (29 functions, 9 methods):
  `src/lib.rs`, `src/tests.rs`.
- [fava-observations](../../crates/fava-observations/Cargo.toml) (110 functions, 108 methods):
  `src/items.rs`, `src/lib.rs`, `src/mapped.rs`, `src/routing.rs`, `src/selection.rs`, `src/tests/burst.rs`, `src/tests/ingestion.rs`, `src/tests/mapped.rs`, `src/tests/match_cost.rs`, `src/tests/mod.rs`, `src/tests/observations.rs`, `src/tests/routing.rs`, `src/tests/support.rs`.
- [fava-primitives](../../crates/fava-primitives/Cargo.toml) (94 functions, 76 methods):
  `src/coordinate.rs`, `src/error.rs`, `src/filter.rs`, `src/hex.rs`, `src/ids.rs`, `src/kind.rs`, `src/lib.rs`, `src/mapping.rs`, `src/relay_url.rs`, `src/tag.rs`, `src/tests.rs`, `src/time.rs`, `src/uniffi.rs`, `src/uniffi/tests.rs`.
- [fava-profile](../../crates/fava-profile/Cargo.toml) (33 functions, 26 methods):
  `src/lib.rs`, `src/live_tests.rs`, `src/uniffi.rs`, `src/uniffi/tests.rs`.
- [fava-publications](../../crates/fava-publications/Cargo.toml) (42 functions, 74 methods):
  `src/lib.rs`, `src/uniffi.rs`.
- [fava-relay-pools](../../crates/fava-relay-pools/Cargo.toml) (8 functions, 6 methods):
  `src/lib.rs`, `src/uniffi.rs`.
- [fava-relay](../../crates/fava-relay/Cargo.toml) (196 functions, 60 methods):
  `src/cover.rs`, `src/lib.rs`, `src/relay.rs`, `src/requests.rs`, `src/transport.rs`, `src/uniffi.rs`, `src/wire.rs`, `tests/bdd.rs`, `tests/relay.rs`.
- [fava-routing](../../crates/fava-routing/Cargo.toml) (29 functions, 43 methods):
  `src/lib.rs`, `src/tests.rs`.
- [fava-scope](../../crates/fava-scope/Cargo.toml) (14 functions, 19 methods):
  `src/lib.rs`, `src/uniffi.rs`.
- [fava-signer-local](../../crates/fava-signer-local/Cargo.toml) (39 functions, 15 methods):
  `src/lib.rs`, `src/nip04.rs`, `src/nip44.rs`, `src/tests.rs`, `src/uniffi.rs`.
- [fava-signer](../../crates/fava-signer/Cargo.toml) (18 functions, 30 methods):
  `src/lib.rs`, `src/tests.rs`, `src/uniffi.rs`.
- [fava-simple-groups](../../crates/fava-simple-groups/Cargo.toml) (74 functions, 65 methods):
  `src/composition.rs`, `src/lib.rs`, `src/list.rs`, `src/metadata.rs`, `src/reads.rs`, `src/tests.rs`, `src/tests/composition.rs`, `src/tests/reads.rs`, `src/uniffi.rs`, `tests/bdd.rs`.
- [fava-subscriptions](../../crates/fava-subscriptions/Cargo.toml) (48 functions, 21 methods):
  `src/lib.rs`.
- [fava-test-support](../../crates/fava-test-support/Cargo.toml) (1 functions, 4 methods):
  `src/lib.rs`.
- [fava-transport-mock](../../crates/fava-transport-mock/Cargo.toml) (17 functions, 46 methods):
  `src/lib.rs`.
- [fava-transport-websocket](../../crates/fava-transport-websocket/Cargo.toml) (16 functions, 20 methods):
  `src/connection.rs`, `src/connection/tests.rs`, `src/lib.rs`, `src/uniffi.rs`.
- [fava-uniffi-bench](../../crates/fava-uniffi-bench/Cargo.toml) (7 functions, 11 methods):
  `src/feed_rig.rs`, `src/lib.rs`.
- [fava-uniffi-macros](../../crates/fava-uniffi-macros/Cargo.toml) (4 functions, 0 methods):
  `src/lib.rs`.
- [fava-uniffi](../../crates/fava-uniffi/Cargo.toml) (21 functions, 5 methods):
  `src/lib.rs`, `src/tests.rs`.
- [fava](../../crates/fava/Cargo.toml) (206 functions, 211 methods):
  `src/filter.rs`, `src/filter_tests.rs`, `src/lib.rs`, `src/live_query.rs`, `src/live_query/bind.rs`, `src/live_query/compose.rs`, `src/live_query/subscription_set.rs`, `src/live_query_tests.rs`, `src/meet.rs`, `src/query_composition_tests.rs`, `src/sorted_query_tests.rs`, `src/uniffi.rs`, `src/uniffi/tests.rs`, `src/values.rs`, `tests/close_on_eose.rs`, `tests/list_change_cost.rs`, `tests/scoped_sdk.rs`.
- [fava-publications-store-json](../../crates/publications-store/json/Cargo.toml) (7 functions, 3 methods):
  `src/lib.rs`, `src/uniffi.rs`.
- [fava-publications-store-memory](../../crates/publications-store/memory/Cargo.toml) (1 functions, 2 methods):
  `src/lib.rs`.
- [fava-router-app](../../crates/routers/app/Cargo.toml) (15 functions, 9 methods):
  `src/lib.rs`, `src/tests.rs`, `src/uniffi.rs`.
- [fava-router-fallback](../../crates/routers/fallback/Cargo.toml) (16 functions, 13 methods):
  `src/lib.rs`, `src/tests.rs`, `src/uniffi.rs`, `src/uniffi/tests.rs`.
- [fava-router-outbox](../../crates/routers/outbox/Cargo.toml) (42 functions, 22 methods):
  `src/lib.rs`, `src/uniffi.rs`.
- [e2e-support](../../examples/crates/e2e-support/Cargo.toml) (6 functions, 0 methods):
  `tests/ordinary_checks.rs`.
- [event-samples](../../examples/crates/event-samples/Cargo.toml) (27 functions, 7 methods):
  `src/bin/fetch_events.rs`, `src/bin/sign_events.rs`, `src/lib.rs`.
- [fava-groups-native](../../examples/fava-groups/crates/fava-groups-native/Cargo.toml) (0 functions, 0 methods):
  `src/lib.rs`.
- [fava-repl](../../examples/fava-repl/Cargo.toml) (673 functions, 501 methods):
  `build.rs`, `modules/card.rs`, `modules/fava/mod.rs`, `modules/fava/subscription_card.rs`, `modules/fava/tag_map.rs`, `modules/fava/tests/scripts.rs`, `modules/fava/value_subscription_card.rs`, `modules/fava_event_builder/mod.rs`, `modules/fava_event_builder/tests/scenarios.rs`, `modules/fava_event_builder/tests/scripts.rs`, `modules/fava_event_store.rs`, `modules/fava_event_store_memory.rs`, `modules/fava_event_store_sqlite.rs`, `modules/fava_feed/feed_card.rs`, `modules/fava_feed/held.rs`, `modules/fava_feed/mod.rs`, `modules/fava_feed/tests/scripts.rs`, `modules/fava_follows/mod.rs`, `modules/fava_follows/tests/scripts.rs`, `modules/fava_nip19/mod.rs`, `modules/fava_nip19/tests/scenarios.rs`, `modules/fava_nip19/tests/scripts.rs`, `modules/fava_publications/mod.rs`, `modules/fava_publications/publication_card.rs`, `modules/fava_publications/tests/scripts.rs`, `modules/fava_publications_store_memory.rs`, `modules/fava_relay/mod.rs`, `modules/fava_relay/relay_cards.rs`, `modules/fava_relay/requests.rs`, `modules/fava_relay/tests/scripts.rs`, `modules/fava_relay/traffic.rs`, `modules/fava_relay_pools.rs`, `modules/fava_router_app.rs`, `modules/fava_router_fallback.rs`, `modules/fava_router_outbox/mod.rs`, `modules/fava_router_outbox/tests/scripts.rs`, `modules/fava_signer_local/mod.rs`, `modules/fava_signer_local/tests/scripts.rs`, `modules/fava_simple_groups/drafts.rs`, `modules/fava_simple_groups/group_list.rs`, `modules/fava_simple_groups/lists.rs`, `modules/fava_simple_groups/management.rs`, `modules/fava_simple_groups/mod.rs`, `modules/fava_simple_groups/queries.rs`, `modules/fava_simple_groups/replay.rs`, `modules/fava_simple_groups/tests/scripts.rs`, `modules/fava_transport_websocket.rs`, `modules/live.rs`, `modules/mod.rs`, `modules/network/card.rs`, `modules/network/mod.rs`, `modules/network/switch.rs`, `modules/network/tests/scripts.rs`, `modules/objects.rs`, `modules/presentation/mod.rs`, `modules/primitives.rs`, `modules/relay_list.rs`, `src/app.rs`, `src/collect.rs`, `src/commands.rs`, `src/complete.rs`, `src/console.rs`, `src/convert.rs`, `src/engine.rs`, `src/entry.rs`, `src/error.rs`, `src/main.rs`, `src/module.rs`, `src/query.rs`, `src/render.rs`, `src/run.rs`, `src/screen.rs`, `src/styled_text.rs`, `src/syntax.rs`, `src/value.rs`, `src/wait.rs`, `src/widget.rs`, `tests/commands.rs`, `tests/support.rs`, `tests/terminal.rs`.
- [fava-showcase-native](../../examples/fava-showcase/crates/fava-showcase-native/Cargo.toml) (0 functions, 0 methods):
  `src/lib.rs`.
- [fava-e2e-relay-fixture](../../fixtures/nostr-rs-relay/Cargo.toml) (0 functions, 0 methods):
  `src/lib.rs`.
- [swift-fava-native](../../fixtures/swift-fava/Cargo.toml) (1 functions, 0 methods):
  `src/lib.rs`.
- [swift-pipeline-native](../../fixtures/swift-pipeline/Cargo.toml) (5 functions, 2 methods):
  `src/lib.rs`.

Across the 242 files, the pinned Rust parser reported 5,180 declarations, including 2,295
functions and 1,745 methods. It identified 225 module declarations, including both
file-backed declarations and modules defined inside another file. The rows below account for
the inline modules it identified. Most are test code. The files above and the inline modules
are a source inventory. Each package review still has to establish which behavior is
reachable, what decisions are made, and what a caller relies on.

- [crates/event-store/memory/src/lib.rs:204](../../crates/event-store/memory/src/lib.rs#L204) `tests` (lines 204–419).
- [crates/event-store/sqlite/src/lib.rs:362](../../crates/event-store/sqlite/src/lib.rs#L362) `tests` (lines 362–779).
- [crates/event-store/sqlite/src/records.rs:314](../../crates/event-store/sqlite/src/records.rs#L314) `tests` (lines 314–848).
- [crates/fava-event-model/src/lib.rs:178](../../crates/fava-event-model/src/lib.rs#L178) `tests` (lines 178–205).
- [crates/fava-events/src/lib.rs:456](../../crates/fava-events/src/lib.rs#L456) `tests` (lines 456–1446).
- [crates/fava-events/src/verify.rs:36](../../crates/fava-events/src/verify.rs#L36) `tests` (lines 36–129).
- [crates/fava-follows/src/lib.rs:176](../../crates/fava-follows/src/lib.rs#L176) `tests` (lines 176–459).
- [crates/fava-follows/src/lib.rs:242](../../crates/fava-follows/src/lib.rs#L242) `tests::editing` (lines 242–458).
- [crates/fava-live/src/derived.rs:412](../../crates/fava-live/src/derived.rs#L412) `tests` (lines 412–852).
- [crates/fava-live/src/lib.rs:1137](../../crates/fava-live/src/lib.rs#L1137) `tests` (lines 1137–1702).
- [crates/fava-profile/src/lib.rs:326](../../crates/fava-profile/src/lib.rs#L326) `tests` (lines 326–568).
- [crates/fava-publications/src/lib.rs:1231](../../crates/fava-publications/src/lib.rs#L1231) `tests` (lines 1231–2921).
- [crates/fava-relay-pools/src/lib.rs:135](../../crates/fava-relay-pools/src/lib.rs#L135) `tests` (lines 135–235).
- [crates/fava-relay/src/cover.rs:221](../../crates/fava-relay/src/cover.rs#L221) `tests` (lines 221–486).
- [crates/fava-relay/src/relay.rs:1478](../../crates/fava-relay/src/relay.rs#L1478) `tests` (lines 1478–1489).
- [crates/fava-relay/src/wire.rs:232](../../crates/fava-relay/src/wire.rs#L232) `tests` (lines 232–257).
- [crates/fava-scope/src/lib.rs:237](../../crates/fava-scope/src/lib.rs#L237) `tests` (lines 237–329).
- [crates/fava-subscriptions/src/lib.rs:918](../../crates/fava-subscriptions/src/lib.rs#L918) `tests` (lines 918–2202).
- [crates/fava-transport-mock/src/lib.rs:766](../../crates/fava-transport-mock/src/lib.rs#L766) `tests` (lines 766–964).
- [crates/fava-transport-websocket/src/lib.rs:75](../../crates/fava-transport-websocket/src/lib.rs#L75) `tests` (lines 75–163).
- [crates/fava/src/lib.rs:1088](../../crates/fava/src/lib.rs#L1088) `tests` (lines 1088–1759).
- [crates/fava/src/live_query.rs:835](../../crates/fava/src/live_query.rs#L835) `lexical_tests` (lines 835–884).
- [crates/fava/src/live_query/bind.rs:307](../../crates/fava/src/live_query/bind.rs#L307) `tests` (lines 307–495).
- [crates/fava/src/meet.rs:305](../../crates/fava/src/meet.rs#L305) `tests` (lines 305–457).
- [crates/publications-store/json/src/lib.rs:72](../../crates/publications-store/json/src/lib.rs#L72) `tests` (lines 72–172).
- [crates/routers/outbox/src/lib.rs:743](../../crates/routers/outbox/src/lib.rs#L743) `tests` (lines 743–1180).
- [examples/crates/event-samples/src/lib.rs:633](../../examples/crates/event-samples/src/lib.rs#L633) `tests` (lines 633–847).
- [examples/fava-repl/modules/fava_publications/publication_card.rs:344](../../examples/fava-repl/modules/fava_publications/publication_card.rs#L344) `tests` (lines 344–371).
- [examples/fava-repl/modules/fava_relay/relay_cards.rs:566](../../examples/fava-repl/modules/fava_relay/relay_cards.rs#L566) `tests` (lines 566–594).
- [examples/fava-repl/modules/fava_relay/traffic.rs:702](../../examples/fava-repl/modules/fava_relay/traffic.rs#L702) `tests` (lines 702–1091).
- [examples/fava-repl/modules/fava_simple_groups/group_list.rs:629](../../examples/fava-repl/modules/fava_simple_groups/group_list.rs#L629) `tests` (lines 629–986).
- [examples/fava-repl/modules/mod.rs:141](../../examples/fava-repl/modules/mod.rs#L141) `tests` (lines 141–202).
- [examples/fava-repl/src/app.rs:212](../../examples/fava-repl/src/app.rs#L212) `tests` (lines 212–2935).
- [examples/fava-repl/src/commands.rs:51](../../examples/fava-repl/src/commands.rs#L51) `tests` (lines 51–77).
- [examples/fava-repl/src/complete.rs:222](../../examples/fava-repl/src/complete.rs#L222) `tests` (lines 222–316).
- [examples/fava-repl/src/console.rs:396](../../examples/fava-repl/src/console.rs#L396) `tests` (lines 396–473).
- [examples/fava-repl/src/convert.rs:533](../../examples/fava-repl/src/convert.rs#L533) `tests` (lines 533–637).
- [examples/fava-repl/src/engine.rs:1650](../../examples/fava-repl/src/engine.rs#L1650) `tests` (lines 1650–1848).
- [examples/fava-repl/src/entry.rs:405](../../examples/fava-repl/src/entry.rs#L405) `tests` (lines 405–587).
- [examples/fava-repl/src/query.rs:280](../../examples/fava-repl/src/query.rs#L280) `tests` (lines 280–305).
- [examples/fava-repl/src/render.rs:178](../../examples/fava-repl/src/render.rs#L178) `tests` (lines 178–244).
- [examples/fava-repl/src/screen.rs:1336](../../examples/fava-repl/src/screen.rs#L1336) `tests` (lines 1336–1548).
- [examples/fava-repl/src/styled_text.rs:101](../../examples/fava-repl/src/styled_text.rs#L101) `tests` (lines 101–129).
- [examples/fava-repl/src/syntax.rs:960](../../examples/fava-repl/src/syntax.rs#L960) `tests` (lines 960–1449).
- [examples/fava-repl/src/value.rs:614](../../examples/fava-repl/src/value.rs#L614) `tests` (lines 614–667).

## Swift, terminal, and build surfaces

There are 31 tracked first-party `.swift` files, four of which are Swift Package manifests.
Generated binding sources and generated Xcode projects are outside that file count. Tracked
Swift includes library callers of generated bindings as well as examples and tests.

| Surface | First-party files and role |
| --- | --- |
| Library Swift extensions (9) | [Held property](../../crates/fava/swift/HeldProperty.swift), [live property](../../crates/fava/swift/LiveProperty.swift), [live sources](../../crates/fava/swift/LiveSources.swift), [live bridge](../../crates/fava-uniffi/swift/Live.swift), [feed rows](../../crates/fava-feed/swift/FeedRows.swift), [follows](../../crates/fava-follows/swift/FavaFollows.swift), [profile](../../crates/fava-profile/swift/FavaProfile.swift), [live profile](../../crates/fava-profile/swift/LiveProfile.swift), [live group metadata](../../crates/fava-simple-groups/swift/LiveSimpleGroupMetadata.swift). |
| Binding benchmark (3) | [Package](../../crates/fava-uniffi-bench/Package.swift), [program](../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift), and [live tick extension](../../crates/fava-uniffi-bench/swift/LiveTick.swift). |
| iPhone showcase (4) | [App](../../examples/fava-showcase/ios/Sources/ShowcaseApp.swift), [tabs](../../examples/fava-showcase/ios/Sources/Tabs.swift), [scroll checks](../../examples/fava-showcase/ios/UITests/ScrollUITests.swift), and [showcase checks](../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift). The [project definition](../../examples/fava-showcase/ios/project.yml) selects Swift sources and the generated native package. |
| iPhone groups (3) | [App](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift), [group screen](../../examples/fava-groups/ios/Sources/GroupScreen.swift), and [group checks](../../examples/fava-groups/ios/UITests/FavaGroupsUITests.swift). The [project definition](../../examples/fava-groups/ios/project.yml) selects Swift sources and the generated native package. |
| Swift fixtures (9) | [fava fixture package](../../fixtures/swift-fava/Package.swift), [app flow](../../fixtures/swift-fava/Tests/SwiftFavaTests/AppFlowTests.swift), [feed rows](../../fixtures/swift-fava/Tests/SwiftFavaTests/FeedRowsTests.swift), [feed screen](../../fixtures/swift-fava/Tests/SwiftFavaTests/FeedScreen.swift), [held live values](../../fixtures/swift-fava/Tests/SwiftFavaTests/HeldLiveTests.swift), [support](../../fixtures/swift-fava/Tests/SwiftFavaTests/Support.swift), [pipeline fixture package](../../fixtures/swift-pipeline/Package.swift), [pipeline checks](../../fixtures/swift-pipeline/Tests/SwiftPipelineTests/PipelineTests.swift), and [live event extension](../../fixtures/swift-pipeline/swift/LiveEvent.swift). |
| Native relay experiment (3) | [Package](../../spikes/native-relay-contract/swift/Package.swift), [requests](../../spikes/native-relay-contract/swift/Sources/NativeRelay/RelayRequests.swift), and [scenario runner](../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift). Its reimplementation is an experiment, so differences from the Rust library are evidence about that experiment. |

- The terminal contributes 48 `.fava` scripts. They include built-in startup, module examples
  and tests, and demonstration programs. Nine tracked `.feature` files supply Rust scenario
  checks under `crates/`. They are separate from the Rust and Swift source-file counts.
  [Terminal rules](../../examples/fava-repl/BUILD.bazel) · [Scenario guide](../../docs/testing.md#bdd)
- The remaining first-party programs and build inputs include the [Bazel wrapper](../../tools/bazelw),
  [terminal launcher](../../tools/fava-repl), [worktree remover](../../tools/worktree-rm),
  [binding build rule](../../tools/uniffi.bzl), [fixture launch and checks](../../examples/crates/e2e-support/live/README.md),
  [iPhone groups verification](../../examples/fava-groups/ios/verify.py), [phone measurement parser](../../examples/fava-showcase/measure/signposts.py),
  and four Python scripts under `docs/notes/provenance/` used for documentation evidence.
- The root workspace excludes vendored `third_party/uniffi_bindgen`. The ordinary relay is an
  upstream Cargo dependency, with one first-party patch selected by Bazel. Keep the choice and
  effect of the patch and the vendored binding path in the boundary review. Keep upstream
  internals, generated bindings, dependency cache files, and generated build output outside the
  first-party source totals. [Bazel dependencies and patch](../../MODULE.bazel) ·
  [Vendored manifest](../../third_party/uniffi_bindgen/Cargo.toml)

## How the inventory was checked

These are the source and build queries used for the snapshot. Cargo's local metadata query reads
the manifests. Bazel's configured query resolves the selected build labels without compiling.

```sh
git ls-files '*.rs' '*.swift' '*.fava' '*.feature'
cargo metadata --offline --locked --format-version 1 --no-deps
cargo metadata --manifest-path fixtures/nostr-rs-relay/Cargo.toml --offline --locked --format-version 1 --no-deps
tools/bazelw query --output=xml 'kind("rust_.* rule", //crates/... + //examples/... + //fixtures/...)'
tools/bazelw cquery --output=jsonproto 'kind("rust_.* rule", //crates/... + //examples/... + //fixtures/...)'
tools/bazelw cquery --//:uniffi --output=jsonproto 'kind("rust_.* rule", //crates/... + //examples/... + //fixtures/...)'
rust-analyzer +1.90.0 symbols < crates/fava-routing/src/lib.rs
```

The package lists use metadata `packages[].manifest_path`, `targets[].kind`, and each dependency
with a local `path`. Dependency kinds are normal or development. The Bazel source check compares
the query's `srcs` labels ending in `.rs` with tracked source paths. To reproduce the configured
edge counts, collect the local labels in `deps` and `proc_macro_deps` from the configured Rust
rules. Remove the target name after the colon, discard same-directory pairs, and count each
pair once in each bucket. The test bucket uses `rust_test` and `rust_doc_test` rules. Every other
selected Rust rule goes into the non-test bucket. Count third-party edges separately, as the
tables above describe only first-party package relations.

The Rust parser's `symbols` command reads one file on standard input. The counts above run it
over every tracked first-party Rust file and count the named syntax categories. This command
sees authored syntax. It does not run macros, resolve callers, or count generated exports.
Bazel's configured queries here were run on macOS. Platform-specific runtime paths, compiler
reachability, call-site coverage, and individual review verdicts require separate evidence.
