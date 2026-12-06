# Quickstart Validation Guide: Per-Relay NIP-29 Group State Reads

**Feature**: `022-simple-groups-state-reads`  
**Date**: 2026-12-06  
**References**: [spec.md](spec.md) · [data-model.md](data-model.md) · [contracts/rust-api.md](contracts/rust-api.md) · [contracts/swift-uniffi.md](contracts/swift-uniffi.md)

Use these validation scenarios from the repository root to verify Rust core behavior, UniFFI/Swift projections, `fava-repl`, and `examples/fava-groups` end to end.

---

## Prerequisites

- macOS with Rust toolchain matching `Cargo.toml` (`edition = "2024"`, `rust-version = "1.99"`), `tools/bazelw`, and Python 3.
- For Swift/iOS validation: full Xcode selected via `xcode-select` (needed by `fava-cli swift` for `xcodebuild -create-xcframework` and `swift test`), plus XcodeGen and an iOS Simulator for `examples/fava-groups`.

---

## 1. Rust Unit, Doc, and BDD Verification (`fava-simple-groups`, `fava`, `fava-subscriptions`, `fava-relay`, `fava-uniffi`)

Run core Rust unit tests, doc tests, and Cucumber BDD scenarios (default feature set):

```sh
tools/bazelw test \
  //crates/fava-simple-groups:all \
  //crates/fava-relay:all \
  //crates/fava-subscriptions:all \
  //crates/fava:all \
  //crates/fava-uniffi:all
```

### Expected Outcomes

- **One-shot fail-closed matrix** (US1 / SC-001, SC-002): Tests for `metadata` (`39000`), `admins` (`39001`), and `members` (`39002`) with `.skip_cache().close_on_eose()` pass all four outcomes:
  1. Populated event + `EOSE` -> `Backfill::Complete` + `Some(snapshot)` with `event_id`, `relay_pubkey`, and decoded entries (empty role cells stripped, non-empty roles ordered).
  2. Valid state event with zero valid `p` rows + `EOSE` -> `Backfill::Complete` + `Some(snapshot)` with empty `admins`/`members` and intact `event_id`/`relay_pubkey`.
  3. No state event + `EOSE` (even with stale local cache) -> `Backfill::Complete` + `None`.
  4. Relay `CLOSED <reason>` or connection failure -> `Backfill::Pending` (never `Complete`) and `ReqState::Closed(reason)` or `connect_error() == Some(...)`.
- **Laziness & multi-relay isolation** (US1-AS5, US2 / SC-004): Zero connections/requests before `.start()`; independent per-relay reads in supplied order; single-newest event per `(relay, group)` per state kind across distinct signers; deletion falls back to next-newest or `None`; `edit_metadata`, `simple_groups_on`, `simple_groups_admined_by`, `simple_groups_membered_by`, and `with_metadata` all pass.
- **Ongoing live mode** (US3 / SC-001, SC-003): Pre-EOSE catch-up, live additions/removals/empty transitions, `CLOSED` refusal without losing last-known snapshot, and disconnect/reconnect resetting `eose` to `false` while retaining last-known snapshot all pass.

---

## 2. UniFFI Rust Projection & Swift Visibility Verification

Compile and test every affected crate with `--//:uniffi` enabled, including `fava-cli`'s generated Swift visibility check:

```sh
tools/bazelw test --//:uniffi \
  //crates/fava-uniffi:tests \
  //crates/fava-relay:tests \
  //crates/fava-subscriptions:tests \
  //crates/fava:tests \
  //crates/fava-simple-groups:tests \
  //crates/fava-cli:swift_visibility
```

### Expected Outcomes

- All UniFFI projection tests pass, including stepped-relay tests covering `SimpleGroup::{metadata, admins, members}`, `SimpleGroup*Query` option chaining, `SimpleGroup*Subscription::{live, requests, backfill, close, stop}`, `RelayRequest::{relay, progress}`, `Relay::{url, connection, connect_error}`, and push wakes through `LiveListener`.
- `//crates/fava-cli:swift_visibility` passes with zero leaked `public func package*` declarations and clean Swift generation across `fava_relay`, `fava_subscriptions`, `fava`, and `fava_simple_groups`.

---

## 3. `fava-repl` Clean-Break Verification

Run `fava-repl` unit tests, replay tests, showcase scripts, and terminal E2E tests:

```sh
tools/bazelw test \
  //examples/fava-repl:tests \
  //examples/fava-repl:fava_simple_groups_scripts \
  //examples/fava-repl:simple_groups_chat_terminal
```

### Expected Outcomes

- All `fava-repl` simple-groups bindings, replay tests (`f7z` / `fiatjaf` captures), `simple-groups-content.fava`, and `simple-groups-chat.py` pass exclusively on the per-relay `LatestQuery` surface with zero legacy group-wide `metadata` or flattened `admins`/`members` paths remaining (SC-006).

---

## 4. macOS Swift Package & Push-Based XCTest Verification (`fixtures/swift-fava`)

Build `local-relay`, package `fixtures/swift-fava` into a macOS Swift package with `fava-cli swift`, and run the XCTest suite (including `SimpleGroupStateTests`) under the supervised local relay:

```sh
tools/bazelw build //:local-relay
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-fava" \
  --out "$PWD/fixtures/swift-fava/build" \
  --target aarch64-apple-darwin
relay_bin="$(tools/bazelw cquery --output=files //:local-relay)"
python3 fixtures/e2e-support/live/run-supervised.py --relay-bin "$PWD/$relay_bin" \
  -- env FAVA_RELAY_URL={relay} swift test --package-path fixtures/swift-fava
```

### Expected Outcomes

- `fava-cli swift` succeeds with zero filename collisions across `LiveRelay.swift`, `LiveRelayRequests.swift`, and `LiveSimpleGroupState.swift`.
- `SimpleGroupStateTests` passes in Swift 6 mode using `Observed(...)` and `until(...)` (zero polling), verifying:
  - Per-relay `metadata`, `admins`, and `members` reads with `eventId()`, `relayPubkey()`, and all decoded fields/entries.
  - Populated vs. present empty vs. confirmed absent vs. `CLOSED` refusal (with message) vs. disconnected/reconnecting transitions.
  - Fresh one-shot (`skipCache().closeOnEose()`) completion via `Observed(sub.backfill())` and explicit `sub.stop()`.

---

## 5. `examples/fava-groups` iOS Showcase Build Verification

Repackage `examples/fava-groups`'s native library and verify the iOS app compiles cleanly against the updated per-relay metadata binding (`group.metadata(fava)[0].start().live()`):

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/examples/fava-groups/crates/fava-groups-native" \
  --out "$PWD/examples/fava-groups/ios/build"
cd examples/fava-groups/ios
xcodegen generate
```

Then build (and optionally run against a simulator / test relay per `examples/fava-groups/README.md`) via XcodeBuildMCP or `xcodebuild`.

### Expected Outcomes

- `examples/fava-groups` builds cleanly with zero references to the removed group-wide `SimpleGroup.metadata(_:)` signature (US4-AS4, SC-006).
