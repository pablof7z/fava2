# Implementation Plan: Per-Relay NIP-29 Group State Reads with Event Identity and Lifecycle Visibility

**Branch**: `022-simple-groups-state-reads` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/022-simple-groups-state-reads/spec.md`

## Summary

Replace `fava-simple-groups`'s group-wide `metadata` read and flattened item-set `admins`/`members` reads with one uniform per-relay lazy snapshot read model built directly on `fava::LatestQuery<T>` / `fava::LatestSubscription<T>` (`Vec<(RelayUrl, LatestQuery<T>)>` for all three NIP-29 state kinds: `39000` `SimpleGroupMetadata`, `39001` `SimpleGroupAdmins`, `39002` `SimpleGroupMembers`). Every decoded snapshot carries `event_id` and `relay_pubkey` alongside decoded NIP-29 fields/entries, cleanly distinguishing populated state, present empty state, confirmed absent state, relay refusal (`CLOSED` with reason), and disconnected/reconnecting state across both one-shot (`skip_cache().close_on_eose()`) and ongoing live modes.

For cross-platform Apple/Swift support, project subscription lifecycle and relay progress in their true owners — `fava-relay` (`Relay`, `Connection`, `ReqState`, `ReqProgress`, `TransportError`, `LiveConnection`, `LiveConnectError`, `LiveReqProgress`) and `fava-subscriptions` (`Backfill`, `RelayRequest`, `LiveBackfill`, `LiveRelayRequests`) — add a `clone` arm to `fava-uniffi`'s `live!` macro, and project lazy per-relay `SimpleGroup*Query` / `SimpleGroup*Subscription` / `LiveSimpleGroup*` types in `fava-simple-groups` with push-based `LiveSource`/`Observed` reactivity and zero polling. Update all in-repository consumers (`fava-repl`, `examples/fava-groups`, `fixtures/swift-fava`, crate READMEs, and `docs/specs/`) in the same clean break.

## Technical Context

**Language/Version**: Rust edition 2024 (`rust-version = "1.99"`); Swift 6.0 (hand-written crate Swift targets) & Swift 5 (UniFFI-generated `FavaGenerated` target via UniFFI 0.32.2).

**Primary Dependencies**: `fava`, `fava-simple-groups`, `fava-subscriptions`, `fava-relay`, `fava-live`, `fava-primitives`, `fava-event-builder`, `fava-nip51`, `fava-uniffi`, `uniffi`, `tokio`, `cucumber` (BDD tests), `fava-transport-mock` / `fava-test-support` (test fixtures), `fava-cli` (`swift` packager).

**Storage**: Existing `fava-event-store` (SQLite / in-memory LRU cache) and `fava-publications` store; no new storage schema or event-store changes.

**Testing**: Bazel (`tools/bazelw test`) for Rust unit tests, doc tests, Cucumber BDD suites, `--//:uniffi` projection tests, `//crates/fava-cli:swift_visibility`, and `fava-repl` replay/script/PTY tests; `fava-cli swift` + `swift test` (`XCTest` with `Observed` / `until`, zero polling) in `fixtures/swift-fava`; XcodeGen + iOS build verification for `examples/fava-groups`.

**Target Platform**: Cross-platform Rust (macOS/Linux daemons and CLIs such as TTS29) and Apple platforms (iOS 17+, macOS 14+ via UniFFI XCFramework / Swift Package for apps such as `infra-monitor` and `examples/fava-groups`).

**Project Type**: Modular Rust workspace library with per-crate `uniffi`-gated Swift projections, interactive REPL harness (`examples/fava-repl`), Swift test harness (`fixtures/swift-fava`), and iOS showcase app (`examples/fava-groups`).

**Performance Goals**: Zero polling on both Rust and Swift sides; push-driven main-actor wakes via `fava-uniffi`'s `LiveListener`; O(1) snapshot access per relay state read; zero relay connections or wire `REQ`s prior to explicit `.start()`.

**Constraints**: Single newest state event per `(relay, group)` per state kind (`(created_at, id)` ordering); zero NIP-11 author gating or extra signature/tag validation in `fava-simple-groups`; zero custom timeout/retry/reconciliation state machines in `fava-simple-groups`; strict `SimpleGroup*` naming (no `"Evidence"` in type names); clean break with zero backwards-compatibility shims; globally unique `.swift` filenames across crates.

**Scale/Scope**: 6 library crates updated (`fava-uniffi`, `fava-relay`, `fava-subscriptions`, `fava`, `fava-simple-groups`, plus `fava-cli` visibility test coverage via `fixtures/swift-fava`), 2 in-repo apps updated (`examples/fava-repl`, `examples/fava-groups`), 1 Swift test fixture extended (`fixtures/swift-fava`), and 2 product spec documents reconciled (`docs/specs/protocols.md`, `docs/specs/swift-bindings.md`).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

### Pre-Design Gate (Before Phase 0)

| Principle | Status | Verification |
|---|---|---|
| **I. Human Decisions Govern Behavior** | PASS | All four locked human decisions from `spec.md` govern the plan directly: (1) per-relay reads for all three state kinds with no group-wide `metadata`, (2) `event_id` and `relay_pubkey` on all three snapshots, (3) single newest event per `(relay, group)` per state kind (owner YAGNI ruling), (4) Swift/UniFFI bindings for all three reads and reactive lifecycle/progress visibility. Deferred core storage work (`fava-events` per-relay same-signer versions) stays out of scope. |
| **II. One Owner per Concern** | PASS | `fava-simple-groups` owns only NIP-29 kinds `39000`/`39001`/`39002` filters and decoders. `fava` owns `LatestQuery`/`LatestSubscription`. `fava-subscriptions` owns `Backfill` and `RelayRequest`. `fava-relay` owns `Relay`, `Connection`, `ReqState`, `ReqProgress`, and `TransportError`. Zero polling anywhere; all status updates push reactively. |
| **III. One Way to Do a Thing** | PASS | Exactly one state-read door per NIP-29 state kind (`SimpleGroup::{metadata, admins, members}`) built on `fava`'s shared `LatestQuery` primitive. Shared UniFFI projections of relay/subscription lifecycle live in `fava-relay` and `fava-subscriptions` so every Swift caller uses the exact same lifecycle types. |
| **IV. Build the Smallest Sound Design** | PASS | Reuses `fava::LatestQuery<T>` unchanged; adds only two snapshot types (`SimpleGroupAdmins`, `SimpleGroupMembers`), two fields on `SimpleGroupMetadata`, and thin UniFFI projections in their owning crates. No custom reconciliation state machines, timeouts, retries, or speculative kinds (`39003`–`39005`). |
| **V. Prefer Clean Breaks to Technical Debt** | PASS | Removes group-wide `SimpleGroup::metadata` and flattened `LiveQuery` `admins`/`members` cleanly, updating `fava-repl`, `examples/fava-groups`, tests, READMEs, and specs in the same change with zero shims or aliases. |

### Post-Design Gate (After Phase 1 Design & Contracts)

| Principle | Status | Post-Design Verification |
|---|---|---|
| **I. Human Decisions Govern Behavior** | PASS | Contracts ([rust-api.md](contracts/rust-api.md), [swift-uniffi.md](contracts/swift-uniffi.md)) and [data-model.md](data-model.md) satisfy every FR-001..FR-012 and SC-001..SC-006; all group types follow `SimpleGroup*` naming with zero `"Evidence"` names. |
| **II. One Owner per Concern** | PASS | Confirmed across concrete crate boundaries: `fava-relay` derives UniFFI directly on `Relay`, `Connection`, `ReqState`, `ReqProgress`, `TransportError` and exports `LiveConnection`/`LiveConnectError`/`LiveReqProgress` + `swift/LiveRelay.swift`; `fava-subscriptions` gains its own `uniffi` feature deriving UniFFI directly on `Backfill`, `RelayRequest` and exporting `LiveBackfill`/`LiveRelayRequests` + `swift/LiveRelayRequests.swift`; `fava-simple-groups` duplicates zero relay or subscription types and does not even need new direct Cargo dependencies beyond `fava`. |
| **III. One Way to Do a Thing** | PASS | Rust and Swift both expose one lazy per-relay read per state kind (`metadata`, `admins`, `members`) and one push-based `LiveSource`/`Observed` observation model. `SimpleGroupMetadata::from_event`, `SimpleGroupAdmins::from_event`, and `SimpleGroupMembers::from_event` share one uniform kind + non-empty `d`-tag gate and lenient decoding contract. |
| **IV. Build the Smallest Sound Design** | PASS | Carrying `relay()` directly on `SimpleGroup*Query` and `SimpleGroup*Subscription` avoids 3 redundant wrapper records in Swift; keeping the `latest_state!` UniFFI macro private inside `fava-simple-groups/src/uniffi.rs` avoids speculative public macro surface on `fava`; keeping `LiveRelayRequests` dedicated in `fava-subscriptions` avoids adding a general list arm to `fava_uniffi::live!`; `SimpleGroupMetadata` preserves derived `Ord`/`PartialOrd` with zero custom comparison logic. |
| **V. Prefer Clean Breaks to Technical Debt** | PASS | Every affected in-repo caller (`examples/fava-repl`, `examples/fava-groups`, `crates/fava-simple-groups/tests`, `README.md`, `docs/specs/protocols.md`, `docs/specs/swift-bindings.md`) is explicitly accounted for in the clean break; `LiveSimpleGroupMetadata.swift` is replaced by `LiveSimpleGroupState.swift`; zero compatibility shims exist. |

## Project Structure

### Documentation (this feature)

```text
specs/022-simple-groups-state-reads/
├── plan.md                      # This file ($speckit-plan output)
├── research.md                  # Phase 0 findings & resolved design decisions
├── data-model.md                # Phase 1 entities, decoding rules & outcome matrix
├── quickstart.md                # Phase 1 end-to-end validation guide
├── contracts/
│   ├── rust-api.md              # Rust public API & fava-repl contract
│   └── swift-uniffi.md          # UniFFI & Swift public API contract across owners
└── tasks.md                     # Phase 2 output ($speckit-tasks — not created here)
```

### Source Code (repository root)

```text
crates/
├── fava-uniffi/
│   └── src/lib.rs                           # Add `clone` arm to `fava_uniffi::live!`
├── fava-relay/
│   ├── uniffi.toml                          # NEW: omit_argument_labels = true
│   ├── src/
│   │   ├── lib.rs                           # `pub mod uniffi` behind `uniffi` feature
│   │   ├── relay.rs                         # UniFFI derives on Relay, Connection, ReqState, ReqProgress
│   │   ├── transport.rs                     # UniFFI derive on TransportError
│   │   └── uniffi.rs                        # Export Relay, TransportError, LiveConnection, LiveConnectError, LiveReqProgress
│   └── swift/
│       └── LiveRelay.swift                  # NEW: LiveSource conformances
├── fava-subscriptions/
│   ├── Cargo.toml                           # Add optional uniffi/fava-uniffi deps & `uniffi` feature
│   ├── BUILD.bazel                          # Wire `uniffi_features()`, `without_uniffi()`, `uniffi_deps()`
│   ├── uniffi.toml                          # NEW: omit_argument_labels = true
│   ├── src/
│   │   ├── lib.rs                           # `pub mod uniffi`, scaffolding, UniFFI derives on Backfill & RelayRequest
│   │   └── uniffi.rs                        # NEW: Export RelayRequest, LiveBackfill, LiveRelayRequests
│   └── swift/
│       └── LiveRelayRequests.swift          # NEW: LiveSource conformances
├── fava/
│   ├── Cargo.toml                           # Enable `fava-relay/uniffi` & `fava-subscriptions/uniffi` in `uniffi` feature
│   └── src/uniffi.rs                        # Re-export `LiveBackfill`, `LiveRelayRequests` from `fava_subscriptions::uniffi`
└── fava-simple-groups/
    ├── README.md                            # Update state-read examples for per-relay LatestQuery & snapshots
    ├── src/
    │   ├── lib.rs                           # Re-export `SimpleGroupAdmins`, `SimpleGroupMembers`
    │   ├── metadata.rs                      # Add `event_id` & `relay_pubkey` to `SimpleGroupMetadata`
    │   ├── reads.rs                         # Add `SimpleGroupAdmins`/`SimpleGroupMembers` + per-relay `LatestQuery` reads
    │   ├── uniffi.rs                        # Project full metadata, admins, members, lazy queries & subscriptions
    │   └── tests/reads.rs                   # Unit & integration tests (all 4 outcomes, one-shot & live, multi-relay, UniFFI)
    ├── swift/
    │   └── LiveSimpleGroupState.swift       # Replaces LiveSimpleGroupMetadata.swift (LiveSource for all 3)
    └── tests/
        ├── bdd.rs                           # Update BDD steps for per-relay state snapshots & lifecycle
        └── features/state_and_content.feature

examples/
├── fava-repl/
│   ├── modules/fava_simple_groups/
│   │   ├── mod.rs                           # Update metadata/admins/members REPL bindings & snapshot rendering
│   │   ├── queries.rs                       # Per-relay LatestQuery bindings for metadata, admins, members
│   │   ├── replay.rs                        # Update replay script assertions for per-relay snapshots
│   │   └── README.md                        # Update REPL usage examples
│   ├── showcase/simple-groups-content/
│   │   └── simple-groups-content.fava       # Update `$group.metadata($reader).0.query.start().live()`
│   └── tests/simple-groups-chat.py          # Update enforcing member count wait for `SimpleGroupMembers`
└── fava-groups/
    └── ios/Sources/GroupScreen.swift        # Update to `group.metadata(fava)[0].start().live()`

fixtures/
└── swift-fava/
    ├── Cargo.toml                           # Add `fava-simple-groups` with `features = ["uniffi"]`
    ├── BUILD.bazel                          # Add `//crates/fava-simple-groups:lib` to `_DEPS`
    ├── src/lib.rs                           # `pub use fava_simple_groups;`
    └── Tests/SwiftFavaTests/
        └── SimpleGroupStateTests.swift      # NEW: Push-based XCTests for metadata/admins/members & lifecycle

docs/specs/
├── protocols.md                             # Reconcile `fava-simple-groups` A9/A10/A17 & Design
└── swift-bindings.md                        # Document `fava-relay`, `fava-subscriptions`, & `fava-simple-groups` projections
```

**Structure Decision**: Keep every Rust type and its UniFFI/Swift projection inside its existing owning crate (`fava-uniffi`, `fava-relay`, `fava-subscriptions`, `fava`, `fava-simple-groups`) with zero new crates introduced. Update in-repository consumers (`examples/fava-repl`, `examples/fava-groups`), add Swift end-to-end coverage in the existing `fixtures/swift-fava` harness, and reconcile the owning product specifications in `docs/specs/`.

## Complexity Tracking

No Constitution Check violations. Every addition lives in its single owning crate, reuses `fava::LatestQuery<T>` and `fava-uniffi`'s push-listener primitives directly, and removes the superseded read paths in the same clean break.
