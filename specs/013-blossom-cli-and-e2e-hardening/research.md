# Research & Design Decisions: Blossom, `fava-cli`, and E2E Harness Hardening

## 1. `fava-blossom`: Upload Digest Verification & Shared Client Connect Timeout

- **Upload descriptor check (`crates/fava-blossom/src/upload.rs:265-271`)**:
  - `upload.rs` already computes `sha256: BlobHash` before calling `PUT /upload` for all three `UploadSource` variants (`Bytes`, `File`, `Reader`), sends `x-sha-256: <hex>`, and parses `BlobDescriptor` from the 2xx body at lines `265-270`.
  - Unlike `download.rs:410-422` (which verifies streamed bytes against `self.planner.sha256`), `upload.rs` never checks `descriptor.sha256 == sha256`.
  - **Decision**: Verify `descriptor.sha256 == sha256` immediately after `serde_json::from_slice::<BlobDescriptor>(&body_bytes)` and return `BlossomError::InvalidResponse { server: self.server, message }` on mismatch.
  - **Why `InvalidResponse` instead of a new `BlossomError` variant**: `BlossomError` (`crates/fava-blossom/src/error.rs:11-33`) is a UniFFI `flat_error` enum projected into Swift. Reusing `InvalidResponse` keeps both Rust and Swift error surfaces unchanged while reporting expected vs actual SHA-256 digests clearly in `message`.
- **Connect timeout (`crates/fava-blossom/src/lib.rs:90-94`)**:
  - `http_client()` currently calls `reqwest::Client::new()`, leaving TCP connect timeout at the OS default (~75 s on macOS/iOS). During sequential multi-server fallback (`download.rs:238-266`), one blackholed server stalls fallback for >1 minute.
  - **Decision**: Build the shared client with `reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build().expect("...")`.
  - **Why `connect_timeout` only (NEVER overall `.timeout(...)`)**: `fava-blossom` streams arbitrarily large media files in 64 KiB chunks (`docs/specs/blossom.md` A7–A8). An overall `.timeout(...)` would abort legitimate slow uploads/downloads after a fixed duration; `connect_timeout` bounds only the TCP/TLS handshake phase.

## 2. `fava-cli`: Resolved Dependency Graph `bindgen_config` & Atomic Staging

- **`bindgen_config` (`crates/fava-cli/src/swift.rs:180-200`)**:
  - Currently filters `metadata.packages.iter().filter(|package| package.source.is_none())` with the comment *"a registry crate can appear in two versions, which would repeat a key"*.
  - Six workspace crates ship `uniffi.toml`: `fava`, `fava-blossom`, `fava-event-builder`, `fava-follows`, `fava-profile`, `fava-simple-groups`. For any external app depending on `fava2` via git or a Cargo registry, `package.source` is `Some(...)`, silently dropping all six `uniffi.toml` files (`omit_argument_labels = true` and `package_functions` visibility).
  - **Decision**:
    1. Walk `metadata.resolve` starting from `native.id` (from `metadata.root_package()` / `resolve.root`) to collect the set of reachable `PackageId`s in `native`'s resolved dependency graph.
    2. Keep only reachable packages whose manifest directory (`package.manifest_path.parent()`) contains a regular file named `uniffi.toml`.
    3. Map normalized crate name (`package.name.replace('-', "_")`) -> `manifest_dir` in a `BTreeMap` (deterministic output order). If two reachable packages with `uniffi.toml` map to the same normalized crate name with different directories, return an explicit `anyhow::bail!(...)` error rather than emitting duplicate TOML keys.
  - **Impact on existing unit test (`crates/fava-cli/src/swift/tests.rs:160-169`)**: That test currently creates `metadata(root.path())` without writing `uniffi.toml` files on disk and asserts `config.lines().count() == 5`. Update it to create `uniffi.toml` files and add explicit tests for git/registry `source`, multi-version registry crates without `uniffi.toml`, unreachable packages, and colliding `uniffi.toml` roots.
- **Atomic staging (`crates/fava-cli/src/swift.rs:42-68`)**:
  - `package()` currently deletes `out` at line 43 before running `generate()`, `swift_files()`, `create_xcframework()`, and writing `Package.swift`.
  - **Decision**: Create a sibling staging directory inside `out`'s parent directory (same filesystem so `std::fs::rename` is atomic, using a small RAII guard struct that cleans up on drop without adding a new normal Cargo dependency — `tempfile` stays dev-only). Build everything inside `staging`, then swap into `out`:
    - If `out` does not exist: `fs::rename(&staging, out)`.
    - If `out` exists: `fs::rename(out, &backup)`, then `fs::rename(&staging, out)` (rolling back `fs::rename(&backup, out)` if the second rename fails), then `fs::remove_dir_all(&backup)`.
  - Extract the directory-swap helper (`replace_directory`) so unit tests can exercise success, replacement of an existing package, and preservation of an existing package on simulated mid-stage failure without needing `xcodebuild`.

## 3. `e2e-support` Python WebSocket Relays & Unused Fault Relays

- **Framing & Ping bugs (`run-publication-relay.py:84, 92-95` & `run-scripted-relay.py:93`)**:
  - `run-publication-relay.py:94` writes `bytes([0x81, len(payload)]) + payload`. Its current `refuse` reply (`["OK", event_id, False, "refused by owned fixture"]`) is 104 bytes — 22 bytes short of emitting an invalid `126`-length frame, and `>= 256` bytes raises `ValueError`.
  - Both `run-publication-relay.py:84` and `run-scripted-relay.py:93` ignore `opcode == 9` (Ping), whereas `run-post-handshake-close.py:50-52` already replies Pong (`0x8A`). `run-publication-relay.py:85` also uses recursive `return await receive_json(reader, buffer)` instead of a loop.
  - **Decision**: Use an iterative `while True:` loop in `receive_json` in both scripts, add a shared `send_frame(writer, opcode, payload)` encoding `< 126`, `< 65536` (`126` + 2B BE), and `>= 65536` (`127` + 8B BE), use it in `send_json`, and reply `send_frame(writer, 0x8A, payload)` on `opcode == 9`.
- **Wiring the 4 unused fault relays (`run-supervised.py:397-409, 438-462`)**:
  - Verified via `rg`: `{failure_indexer}`, `{silence}` (+ `{silence_receipt_socket}`), `{failure}`, and `{later}` are spawned on every run of `ordinary` and `publication-progress` profiles yet referenced by zero `.fava` scripts or Rust E2E tests.
  - **Decision**:
    - Wire `{failure_indexer}` into `examples/fava-repl/modules/fava_router_outbox/tests/scripts.rs` & `showcase/routing/routing.fava`: add `$failure_indexer` alongside `$indexer` on `OutboxRouter` and confirm routed reads still resolve via `$indexer` and fall back cleanly to `$fallback` when no list exists.
    - Wire `{silence}`, `{silence_receipt_socket}`, `{failure}`, and `{later}` into `examples/fava-repl/modules/fava_publications/tests/scripts.rs` & `showcase/publication-progress/publication-progress.fava` (keeping existing assertions intact and adding focused steps/tests proving: `$silence` receives the wire `EVENT` via `{silence_receipt_socket}` while staying unanswered/non-terminal until stopped; `$failure` closes post-handshake without falsely recording `Accepted`; `$later` receives and accepts delivery as an additional/late relay).

## 4. Three Real-Process / Real-Wire E2E Proofs & Plan Independence

1. **Cross-process `SIGKILL` + `fava-publications-store-json` durability**:
   - Currently `crates/fava/tests/scoped_sdk.rs:581-739` restarts only in-process over `fava-transport-mock`, and `examples/fava-repl/BUILD.bazel:7-34` links only `fava-publications-store-memory`.
   - **Decision**: Add `//crates/publications-store/json:lib` (`fava-publications-store-json`) to `examples/fava-repl/BUILD.bazel` & `Cargo.toml`, expose `JsonPublicationStore::open(path)` in `examples/fava-repl/modules/fava_publications/`, and add a Rust E2E test in `examples/fava-repl/modules/fava_publications/tests/scripts.rs` that:
     1. Spawns child process 1 (`fava-repl`) with `JsonPublicationStore::open(dir)` against `publication-progress` profile (`{silence}` + `{silence_receipt_socket}`, or `{accept}` + `{silence}`), publishes an event, waits for `{silence_receipt_socket}` to confirm wire transmission (meaning `<id>.json` was persisted before delivery started), and sends `SIGKILL` to child 1.
     2. Verifies `<id>.json` still exists on disk.
     3. Spawns child process 2 (`fava-repl`) pointing at the same `JsonPublicationStore` directory, logs in with the same signer (or restores an already-signed publication against a live accepting relay / stops it), and verifies recovery, delivery to `$accept`, `is_terminal() == true`, and deletion of `<id>.json`.
   - **Independence from Plan `008`**: Waiting for `{silence_receipt_socket}` guarantees the initial `publish().start()` save finished before `SIGKILL`, so this test passes reliably even before Plan `008`'s atomic temp-file write lands, and stays a permanent regression proof once Plan `008` lands.
2. **Teardown / OS-thread + `/dev/fd` leak check**:
   - `crates/fava-events/src/lib.rs:109` and `crates/fava-event-store/src/lib.rs:273` spawn detached OS threads (`std::thread::spawn`) that exit only when all channel senders drop.
   - **Decision**: Create a dedicated integration test binary `crates/fava/tests/teardown.rs` (`//crates/fava:teardown`) so no concurrent tests in the same process open/close FDs during measurement.
     - Test 1 (active immediately): constructs `Fava` with `fava-event-store-sqlite`, `fava-publications-store-json`, and `fava-transport-websocket` against a loopback TCP listener/relay, opens a subscription, parks a publication, drops all handles, waits briefly for async/worker teardown, and asserts both backend `Drop` completion (proving worker threads exited) and open-FD count delta `== 0` (`/dev/fd` on macOS, `/proc/self/fd` on Linux).
     - Test 2 (`#[ignore = "blocked on Plan 006: OutboxRouter::Shared.fava Arc cycle"]`): repeats the exact same check with `OutboxRouter` installed. Keeping Test 2 explicitly ignored until Plan `006` lands lets Plan `013` merge independently with a green build while providing a one-line activation switch for Plan `006`.
3. **Real-relay remote NIP-09 deletion E2E**:
   - Verified in Phase 3 (`verify-4-protocols-e2e.md` §5.6): remote kind-5 deletion is already covered over `fava-transport-mock` in both `crates/fava-napplets/src/live_tests.rs:310-346` and `crates/fava/tests/scoped_sdk.rs:1106-1146`, while both live showcase scripts (`subscriptions-subscribe.fava:51-58`, `napplets-resolve.fava:192-202`) publish kind-5 locally through `$fava`.
   - **Real-relay wire nuance**: Unlike `MockRelay::stray`, real `nostr-rs-relay` delivers a `kind: 5` event only to a `REQ` whose filter matches `kind: 5`. Therefore the new step in `subscriptions-subscribe.fava` opens an explicit `$deletions = $fava.subscribe({ authors: $author, kinds: 5 }).only_on_relays($on_a).start()` alongside `$sub` (`kinds: 1`), publishes a note and then a `kind: 5` deletion via external `nak` to `$relay`, and asserts `$sub` retracts the deleted note without `$fava` ever authoring or publishing the kind-5 locally.
