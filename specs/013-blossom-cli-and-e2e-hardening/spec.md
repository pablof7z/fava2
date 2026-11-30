# Feature Specification: Blossom, `fava-cli`, and E2E Harness Hardening

- **Feature Branch**: `013-blossom-cli-and-e2e-hardening`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Input**: [NMP vs `fava2` Verified Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `013-blossom-cli-and-e2e-hardening`)

## Problem & Goal

Four distinct production and verification edges currently have concrete reliability or coverage defects confirmed by source audit:

1. **`fava-blossom` upload integrity & connect stall**:
   - `crates/fava-blossom/src/upload.rs:265-270` parses the server's `BlobDescriptor` after `PUT /upload` without checking `descriptor.sha256 == local_sha256` (unlike `crates/fava-blossom/src/download.rs:410-422`). A broken or tampering Blossom server can return a descriptor for a different blob hash and be accepted as a successful upload.
   - `crates/fava-blossom/src/lib.rs:90-94` constructs `HTTP_CLIENT` with `reqwest::Client::new()` (no `connect_timeout`), so sequential fallback in `crates/fava-blossom/src/download.rs:238-266` stalls for the OS TCP SYN timeout (~75 s on macOS/iOS) on a blackholed server before advancing to the next candidate.
2. **`fava-cli` external Swift packaging & destructive output clearing**:
   - `crates/fava-cli/src/swift.rs:180-200` (`bindgen_config`) filters `metadata.packages` by `package.source.is_none()`. Whenever an external app depends on `fava2` via git or a registry (`package.source.is_some()`), all six `fava-*` `uniffi.toml` files (`fava`, `fava-blossom`, `fava-event-builder`, `fava-follows`, `fava-profile`, `fava-simple-groups`) are silently dropped, breaking `omit_argument_labels` and `package_functions` visibility.
   - `crates/fava-cli/src/swift.rs:42-68` (`package()`) calls `std::fs::remove_dir_all(out)` before `generate()`, `swift_files()`, `create_xcframework()`, and writing `Package.swift`, destroying the last working Swift package if any step fails.
3. **`e2e-support` Python relay framing bugs & 4 unused fault relays**:
   - `examples/crates/e2e-support/live/run-publication-relay.py:92-95` writes `bytes([0x81, len(payload)]) + payload`, corrupting RFC 6455 frames of `126..=255` bytes (currently 104 bytes in `refuse` mode, 22 bytes from failure) and crashing with `ValueError` at `>= 256` bytes. Both `run-publication-relay.py:84` and `run-scripted-relay.py:93` also drop `opcode == 9` Ping frames instead of answering Pong (unlike `run-post-handshake-close.py:50-52`).
   - `examples/crates/e2e-support/live/run-supervised.py:397-409, 438-462` already spawns four fault relays (`{failure_indexer}`, `{silence}` + `{silence_receipt_socket}`, `{failure}`, `{later}`) that zero `.fava` scripts or Rust E2E tests reference.
4. **Missing real-process / real-wire E2E proofs**:
   - Cross-process `SIGKILL` durability with `fava-publications-store-json`: `crates/fava/tests/scoped_sdk.rs:581-739` only restarts in-process over `fava-transport-mock`, and `examples/fava-repl/BUILD.bazel:7-34` links only `fava-publications-store-memory`.
   - Teardown / OS-thread + `/dev/fd` leak verification: no test verifies dropping `Fava` exits the detached worker threads (`crates/fava-events/src/lib.rs:109`, `crates/fava-event-store/src/lib.rs:273`) with `/dev/fd` delta `0`.
   - Real-relay remote NIP-09 deletion E2E: `crates/fava/tests/scoped_sdk.rs:1106-1146` and `crates/fava-napplets/src/live_tests.rs:310-346` already cover remote kind-5 deletion over `fava-transport-mock`, whereas `subscriptions-subscribe.fava:51-58` and `napplets-resolve.fava:192-202` publish kind-5 locally through `$fava`; zero E2E tests publish a kind-5 deletion from an external client (`nak`) over a real relay and observe remote retraction.

This feature delivers one pragmatically small, independently landable hardening PR across `fava-blossom`, `fava-cli`, `e2e-support`, `examples/fava-repl`, and `fava` integration tests, with zero unapproved public API breaks or crate additions.

## User Scenarios & Testing

### User Story 1 — Reject Mismatched Blossom Upload Descriptors and Bound Connect Stalls (Priority: P1)

An app uploads a blob via `fava.blossom_upload(...)` or downloads via `fava.blossom_download(...)` with multiple candidate servers. If the server returns a `BlobDescriptor` whose `sha256` disagrees with the locally computed hash, `fava-blossom` rejects the upload with `BlossomError::InvalidResponse`. If a server drops TCP SYN packets during connect, `reqwest::Client` times out the connection attempt after 10 seconds without aborting large streaming transfers that have already connected.

**Why this priority**: Closes a silent data-integrity gap on uploads and a ~75 s UX stall during multi-server download fallback, without changing the UniFFI `BlossomError` enum.

**Independent Test**: Run `tools/bazelw test //crates/fava-blossom:tests` with a loopback HTTP mock server returning a mismatched `sha256` descriptor on `PUT /upload`, plus tests confirming the shared `http_client()` sets `connect_timeout` with no overall transfer timeout.

**Acceptance Scenarios**:

1. **Given** a Blossom server responding `200 OK` to `PUT /upload` with a valid JSON `BlobDescriptor` whose `sha256` differs from the uploaded payload's SHA-256, **When** `upload.send().await` completes, **Then** it returns `Err(BlossomError::InvalidResponse { server, message })` naming both expected and returned digests.
2. **Given** a Blossom server responding `200 OK` to `PUT /upload` with a matching `descriptor.sha256`, **When** `upload.send().await` completes, **Then** it returns `Ok(descriptor)` as before.
3. **Given** `fava-blossom`'s shared `http_client()`, **When** constructed, **Then** it configures `connect_timeout(Duration::from_secs(10))` and sets no whole-request `timeout(...)`, preserving streaming uploads and downloads of arbitrarily large blobs.

---

### User Story 2 — Package External `fava-*` Dependencies Safely and Atomically in `fava-cli` (Priority: P1)

An iOS/macOS app outside the `fava2` repository depends on `fava-*` crates via git or a Cargo registry and runs `fava-cli swift`. `bindgen_config` locates every `uniffi.toml` belonging to crates in the native crate's resolved dependency graph (regardless of `package.source`), handles multi-version registry crates without emitting duplicate TOML keys, and stages the Swift package in a sibling temporary directory so a mid-run failure leaves any previous output directory intact.

**Why this priority**: Without this fix, external Swift consumers silently lose `omit_argument_labels` and `package_functions` visibility, and any failed `xcodebuild` / `generate` call wipes their working Swift package.

**Independent Test**: Run `tools/bazelw test //crates/fava-cli:tests` (and `//crates/fava-cli:swift_visibility` when UniFFI is enabled) with synthetic `cargo_metadata::Metadata` fixtures covering git/registry `source`, multi-version registry dependencies, unreachable packages, colliding `uniffi.toml` crate names, and simulated mid-stage packaging failure.

**Acceptance Scenarios**:

1. **Given** a `Metadata` graph where `native` depends on `fava-blossom` via `source = Some("git+https://...")` (or `registry+https://...`) and `fava-blossom`'s manifest directory contains `uniffi.toml`, **When** `bindgen_config` runs, **Then** `[crate-roots]` includes `"fava_blossom" = "<manifest_dir>"`.
2. **Given** a `Metadata` graph containing two versions of a third-party registry crate (`foo 1.0` and `foo 2.0`) that do not carry `uniffi.toml`, **When** `bindgen_config` runs, **Then** neither is emitted and no duplicate TOML key occurs.
3. **Given** a `Metadata` graph containing a package unreachable from `native`'s resolved dependency graph that happens to carry `uniffi.toml`, **When** `bindgen_config` runs, **Then** that unreachable package is excluded.
4. **Given** two distinct reachable packages with the same normalized crate name that both contain `uniffi.toml`, **When** `bindgen_config` runs, **Then** it returns a clear error rather than emitting invalid duplicate-key TOML.
5. **Given** an existing working Swift package at `out`, **When** `package()` fails during binding generation, Swift file copying, or `create_xcframework`, **Then** `out` remains completely intact and no temporary staging directory is left behind.
6. **Given** an existing or absent `out`, **When** `package()` succeeds, **Then** `out` is atomically replaced by the completed staging directory and no temporary or backup directories remain.

---

### User Story 3 — Fix Python Relay Framing/Ping Bugs and Wire the 4 Unused Fault Relays (Priority: P2)

E2E tests under `examples/crates/e2e-support/live/` and `examples/fava-repl/` exercise real WebSocket fault scenarios — unreachable indexers, silent relays, post-handshake closes without `OK`, and late/additional relays — without broken frame headers or dropped Ping frames.

**Why this priority**: Four fault relays are already spawned on every supervisor run but tested nowhere, and `run-publication-relay.py` is 22 bytes from corrupting its own `OK` frames.

**Independent Test**: Run Python framing/Ping verification against `run-publication-relay.py` and `run-scripted-relay.py`, and run `tools/bazelw test //examples/fava-repl:fava_router_outbox_scripts //examples/fava-repl:fava_publications_scripts`.

**Acceptance Scenarios**:

1. **Given** `run-publication-relay.py` sending a JSON payload of `126..=255` bytes, `256..=65535` bytes, or `>= 65536` bytes, **When** `send_json` writes the frame, **Then** it emits valid RFC 6455 extended-length headers (`126` + 2-byte big-endian length, or `127` + 8-byte big-endian length).
2. **Given** a client sending an RFC 6455 Ping frame (`opcode == 9`) to either `run-publication-relay.py` or `run-scripted-relay.py`, **When** the relay reads the frame, **Then** it replies with an RFC 6455 Pong frame (`opcode == 10`) echoing the payload and continues reading Nostr frames without recursing.
3. **Given** the `ordinary` fixture profile (`run-supervised.py:397-409`), **When** `fava_router_outbox_scripts` runs `routing.fava`, **Then** `{failure_indexer}` is passed into the test and added to `OutboxRouter`, verifying that an unreachable indexer does not prevent a healthy `$indexer` from resolving relay lists or `$fallback` from covering authors without lists.
4. **Given** the `publication-progress` fixture profile (`run-supervised.py:438-462`), **When** `fava_publications_scripts` runs, **Then** `{silence}` (verified via `{silence_receipt_socket}`), `{failure}` (post-handshake close without `OK`), and `{later}` are all actively exercised against `FavaPublications`.

---

### User Story 4 — Add Cross-Process `SIGKILL`, Teardown/FD-Leak, and Real-Relay Remote NIP-09 Deletion Proofs (Priority: P2)

The test suite proves three real-world behaviors that mock-only or in-process tests cannot catch: surviving an abrupt `SIGKILL` with `fava-publications-store-json`, closing every file descriptor and background worker thread when `Fava` drops, and retracting an event when an external client (`nak`) publishes a NIP-09 kind-5 deletion over a real relay.

**Why this priority**: Catches OS-level durability, file-descriptor/thread leaks, and real-relay wire retraction regressions directly in CI.

**Independent Test**: Run `tools/bazelw test //crates/fava:teardown //examples/fava-repl:fava_publications_scripts //examples/fava-repl:fava_scripts`.

**Acceptance Scenarios**:

1. **Given** a real `fava-repl` child process using `fava-publications-store-json` and `fava-event-store-sqlite` that publishes an event to a silent/unreachable relay (confirmed persisted and transmitted via `{silence_receipt_socket}`), **When** the test terminates that child process with `SIGKILL` and starts a fresh `fava-repl` process on the same publication directory and SQLite cache against an accepting relay (with the same signer key bound via `log_in`), **Then** the persisted publication restores, delivers, reaches `is_terminal() == true`, and deletes its `<id>.json` file on disk.
2. **Given** a real `Fava` instance with `fava-event-store-sqlite`, `fava-publications-store-json`, `fava-transport-websocket`, active subscriptions, and parked publications against a loopback relay, **When** `Fava` and all derived handles drop, **Then** the detached worker threads (`fava-events`, `fava-event-store`) exit and the process's open descriptor count (`/dev/fd` on macOS, `/proc/self/fd` on Linux) returns to its pre-test baseline (delta `0`). An accompanying `OutboxRouter`-installed test case is included and explicitly marked blocked on Plan `006` item 1 (`OutboxRouter::Shared.fava` strong `Arc` cycle) until Plan `006` merges.
3. **Given** an active `$sub` in `examples/fava-repl/showcase/subscriptions-subscribe/subscriptions-subscribe.fava` holding an event from `$relay` and a deletion subscription on `$relay` (`kinds: 5`), **When** an external `nak` client (not `$fava`) publishes a signed NIP-09 `kind: 5` deletion targeting that event to `$relay`, **Then** `$fava` receives the deletion over the real WebSocket wire and retracts the deleted event from `$sub`.

### Edge Cases

- **`fava-blossom` upload `descriptor.sha256` check on `File` and `Reader` sources**: All three `UploadSource` variants (`Bytes`, `File`, `Reader`) compute/supply `sha256` before `PUT /upload`; the post-parse check runs once at the shared return site (`upload.rs:265-271`), covering all three uniformly.
- **`fava-cli` `out` path edge cases**: When `out` is a relative path with no explicit parent (e.g., `Utf8Path::new("FavaPackage")`), resolve parent cleanly to `"."` rather than failing on empty parent; when `out` does not exist yet, a single `rename(staging, out)` publishes it atomically without creating a backup directory.
- **Cross-filesystem / same-parent staging in `fava-cli`**: Always create the staging directory inside `out`'s parent directory (never `/tmp`), guaranteeing `std::fs::rename` stays on the same filesystem.
- **Real-relay NIP-09 deletion subscription**: Unlike `MockRelay::stray` in `scoped_sdk.rs:1122-1129`, a real `nostr-rs-relay` will NOT send `kind: 5` frames on a `REQ` filtering only `kinds: [1]`. The E2E script MUST open a real subscription matching `kinds: 5` (without auto-widening filters, preserving `fava2`'s explicit-filter rule) so the remote `nak` kind-5 reaches `fava-events` over the wire and retracts the `kinds: [1]` subscription's event.
- **Deterministic `/dev/fd` measurement**: Open-FD counting in the teardown test runs in its own `rust_test` binary (`//crates/fava:teardown`) so unrelated parallel tests in the same process cannot perturb `/dev/fd` counts.

## Requirements

### Functional Requirements

- **FR-001**: In `crates/fava-blossom/src/upload.rs:265-271`, verify `descriptor.sha256 == sha256` after decoding `BlobDescriptor`; on mismatch, return `Err(BlossomError::InvalidResponse { server, message })` without modifying the `BlossomError` enum variants.
- **FR-002**: In `crates/fava-blossom/src/lib.rs:90-94`, configure `HTTP_CLIENT` via `reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build()` with no overall `.timeout(...)`.
- **FR-003**: In `crates/fava-cli/src/swift.rs:180-200`, replace the `package.source.is_none()` filter in `bindgen_config` with resolved-dependency-graph scoping from `native`'s root package + manifest-directory `uniffi.toml` presence check + safe normalized crate-name deduplication (erroring cleanly on colliding distinct `uniffi.toml` roots).
- **FR-004**: In `crates/fava-cli/src/swift.rs:42-68`, stage all `fava-cli swift` outputs in a sibling temporary directory inside `out`'s parent and atomically swap into `out` only after `generate()`, `swift_files()`, `create_xcframework()`, and `Package.swift` succeed, cleaning up staging/backup directories on both success and error.
- **FR-005**: In `examples/crates/e2e-support/live/run-publication-relay.py:84, 92-95`, implement RFC 6455 extended-length framing (`< 126`, `< 65536`, `>= 65536`), reply Pong to `opcode == 9` Ping frames, and convert `receive_json` from recursive to iterative. In `examples/crates/e2e-support/live/run-scripted-relay.py:93`, reply Pong to `opcode == 9` Ping frames.
- **FR-006**: Wire `{failure_indexer}` (`run-supervised.py:408`) into `examples/fava-repl/modules/fava_router_outbox/tests/scripts.rs` & `showcase/routing/routing.fava`, and wire `{silence}` + `{silence_receipt_socket}`, `{failure}`, and `{later}` (`run-supervised.py:457-461`) into `examples/fava-repl/modules/fava_publications/tests/scripts.rs` & `showcase/publication-progress/publication-progress.fava`.
- **FR-007**: Link `fava-publications-store-json` into `examples/fava-repl` (or expose `JsonPublicationStore::open` in its publications module) and add a cross-process `SIGKILL` durability E2E test proving persisted publications survive abrupt kill, resume on restart, reach terminal state, and delete `<id>.json`.
- **FR-008**: Add a dedicated teardown / FD-leak integration test binary (`crates/fava/tests/teardown.rs` -> `//crates/fava:teardown`) proving dropping `Fava` (with SQLite, `JsonPublicationStore`, WebSocket transport, active subscriptions, and parked publications) exits detached worker threads and returns `/dev/fd` delta `0`, plus an explicit `#[ignore]` companion test for `OutboxRouter` awaiting Plan `006` item 1.
- **FR-009**: Extend `examples/fava-repl/showcase/subscriptions-subscribe/subscriptions-subscribe.fava` with a real-relay remote NIP-09 deletion step where external `nak` publishes a `kind: 5` deletion to `$relay`, received over a `kinds: 5` subscription, retracting the target note from the `kinds: 1` subscription.

## Success Criteria

- **SC-001**: `tools/bazelw test //crates/fava-blossom:tests //crates/fava-cli:tests //crates/fava:teardown` passes cleanly.
- **SC-002**: `tools/bazelw test //examples/fava-repl:fava_router_outbox_scripts //examples/fava-repl:fava_publications_scripts //examples/fava-repl:fava_scripts` passes cleanly with all 4 previously unused fault relays (`{failure_indexer}`, `{silence}`, `{failure}`, `{later}`), cross-process `SIGKILL` recovery, and remote `nak` NIP-09 retraction verified.
- **SC-003**: `fava-blossom`'s UniFFI `BlossomError` enum and Swift generated surface remain unchanged (`//crates/fava-cli:swift_visibility` stays green under `--config=uniffi`).
- **SC-004**: `Plan 013` lands independently of Plans `005`–`012` with a green test suite (noting explicitly the `OutboxRouter` teardown sub-test is activated when Plan `006` lands).
