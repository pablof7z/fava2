# Implementation Plan: Blossom, `fava-cli`, and E2E Harness Hardening

- **Branch**: `013-blossom-cli-and-e2e-hardening`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md)

## Summary

Land one pragmatically small, independently landable hardening PR covering four areas:
1. **`fava-blossom`**: verify `descriptor.sha256 == local_sha256` after `PUT /upload` (returning `BlossomError::InvalidResponse` so UniFFI stays unchanged) and add `connect_timeout(Duration::from_secs(10))` (with no overall `.timeout(...)`) to shared `HTTP_CLIENT`.
2. **`fava-cli`**: fix `bindgen_config` (`package.source.is_none()`) by scoping to `native`'s resolved dependency graph + manifest-directory `uniffi.toml` presence with safe crate-name deduplication, and stage `package()` atomically in a sibling temporary directory before swapping into `out`.
3. **`e2e-support` & `examples/fava-repl`**: fix `>= 126`-byte WebSocket framing in `run-publication-relay.py` and `opcode == 9` Ping -> Pong handling in both `run-publication-relay.py` and `run-scripted-relay.py`; wire the 4 already-spawned fault relays (`{failure_indexer}`, `{silence}` + `{silence_receipt_socket}`, `{failure}`, `{later}`) into `routing.fava` and `publication-progress.fava` tests.
4. **Real-process / real-wire E2E proofs**: add cross-process `SIGKILL` + `fava-publications-store-json` durability E2E, a dedicated teardown / OS-thread + `/dev/fd` leak check (`//crates/fava:teardown`), and a real-relay remote `nak` NIP-09 deletion step in `subscriptions-subscribe.fava`.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99.1` (edition `2024`), Python 3 (stdlib only), Bazel via `tools/bazelw` + Cargo workspace |
| Affected crates / targets | `fava-blossom`, `fava-cli`, `fava` (new integration test target `//crates/fava:teardown`), `examples/crates/e2e-support/live`, `examples/fava-repl` (adds `fava-publications-store-json` dep) |
| New external dependencies | None (all dependencies already in workspace `Cargo.toml` / `BUILD.bazel`) |
| Documentation | `docs/specs/blossom.md` (upload digest check + 10 s connect timeout), `docs/specs/swift-bindings.md` (`bindgen_config` external deps + atomic staging), `examples/crates/e2e-support/live/README.md` (if needed) |
| Validation | `tools/bazelw test //crates/fava-blossom:tests //crates/fava-cli:tests //crates/fava:teardown //examples/fava-repl:fava_router_outbox_scripts //examples/fava-repl:fava_publications_scripts //examples/fava-repl:fava_scripts` (+ `//crates/fava-cli:swift_visibility` with `--config=uniffi`) |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Preserves all recorded product rulings (UniFFI flat `BlossomError`, streaming transfers without overall timeout, explicit `kinds: 5` subscription without automatic filter widening, `fava-publications-store-json` terminal deletion). Records new operational details (`connect_timeout = 10s`, upload descriptor digest check) as assumptions in `docs/specs/blossom.md`. |
| II. One Owner per Concern | Each fix lands strictly in its owning crate: `fava-blossom` owns Blossom HTTP verification/timeouts, `fava-cli` owns Swift packaging, `e2e-support` owns Python fixture relays, and `fava-repl` / `fava` tests verify real-wire and teardown contracts through public APIs only. |
| III. One Way to Do a Thing | Reuses existing `BlossomError::InvalidResponse`, existing `run-supervised.py` fault profiles, existing `JsonPublicationStore` in `fava-repl`, and existing `Fava` public APIs — zero special test backdoors or hooks in library crates. |
| IV. Build the Smallest Sound Design | Surgical edits with zero new crates and zero new third-party dependencies. Uses a minimal RAII staging-dir guard in `fava-cli`, a small shared `send_frame` helper in Python fixtures, and a standalone `teardown` test binary for deterministic `/dev/fd` measurement. |
| V. Prefer Clean Breaks to Technical Debt | Replaces `package.source.is_none()` and destructive `remove_dir_all(out)` outright; fixes `run-publication-relay.py` framing in place; activates the 4 dormant supervisor relays instead of adding a parallel harness. |

All five constitution principles pass.

## File-Level Implementation Changes

### 1. `crates/fava-blossom`
- `crates/fava-blossom/src/lib.rs:90-94`:
  - Define `const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);`.
  - Initialize `HTTP_CLIENT` with `reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT).build().expect("building Blossom HTTP client")`. Do NOT set `.timeout(...)`.
- `crates/fava-blossom/src/upload.rs:265-271`:
  - Bind parsed `let descriptor = serde_json::from_slice::<BlobDescriptor>(&body_bytes).map_err(...)?;`.
  - Check `if descriptor.sha256 != sha256`, returning:
    ```rust
    return Err(BlossomError::InvalidResponse {
        server: self.server,
        message: format!(
            "uploaded blob SHA-256 mismatch: expected {sha256}, server returned {}",
            descriptor.sha256
        ),
    });
    ```
  - Return `Ok(descriptor)`.
- `crates/fava-blossom/src/tests/http_tests.rs`:
  - Add test `upload_rejects_mismatched_descriptor_sha256` verifying `Err(BlossomError::InvalidResponse { .. })` when a mock server returns a valid `BlobDescriptor` with a different `sha256`.
  - Add test confirming `http_client()` initializes cleanly and large/slow chunked responses are not cut short.
- `docs/specs/blossom.md`:
  - Update A7 (`:140-147`) to note `descriptor.sha256 == local_sha256` verification returning `BlossomError::InvalidResponse`, and note the 10 s TCP `connect_timeout` (no overall transfer timeout) on the shared HTTP client.

### 2. `crates/fava-cli`
- `crates/fava-cli/src/swift.rs`:
  - **`bindgen_config(metadata: &Metadata, native: &Package) -> Result<String>`** (`:180-200`):
    - Collect `PackageId`s reachable from `native.id` via `metadata.resolve` (BFS over `resolve.nodes`).
    - Iterate reachable packages in `metadata.packages`, find `root = package.manifest_path.parent()`, and check `root.join("uniffi.toml").is_file()`.
    - Store `crate_name = package.name.replace('-', "_")` -> `root` in a `BTreeMap<String, Utf8PathBuf>`. If the same `crate_name` appears twice with different roots, `bail!` with a clear diagnostic naming both manifests.
    - Emit `[crate-roots]\n` with escaped paths in deterministic sorted order.
  - **Atomic sibling staging in `package()`** (`:42-68`):
    - Resolve `parent = out.parent().filter(|p| !p.as_str().is_empty()).unwrap_or_else(|| Utf8Path::new("."))` and `name = out.file_name().context("...")?`.
    - Create `parent` if missing; allocate a unique sibling staging directory (`StagingDir` RAII guard, e.g., `parent.join(format!(".{name}.staging.{pid}.{seq}"))`) that removes itself on `Drop` unless committed.
    - Populate `Sources/Fava`, `Sources/FavaGenerated`, `headers`, `FavaFFI.xcframework`, and `Package.swift` inside `staging.path()`.
    - Call extracted `replace_directory(staging.path(), out)?` which atomically swaps `staging` into `out` (moving existing `out` to a sibling backup first, restoring backup on rename error, and removing backup after success), then disarms `StagingDir`.
- `crates/fava-cli/src/swift/tests.rs`:
  - Update existing `the_bindgen_config_names_every_crate_root_so_a_crates_uniffi_toml_applies` (`:160-169`) to write `uniffi.toml` files in the temp fixture.
  - Add unit tests:
    - `bindgen_config_includes_git_and_registry_dependencies_with_uniffi_toml`
    - `bindgen_config_ignores_multi_version_registry_crates_without_uniffi_toml`
    - `bindgen_config_excludes_unreachable_packages`
    - `bindgen_config_rejects_colliding_uniffi_toml_crate_names`
    - `replace_directory_preserves_existing_output_on_staging_failure_and_swaps_on_success`

### 3. `examples/crates/e2e-support/live`
- `examples/crates/e2e-support/live/run-publication-relay.py`:
  - Add `send_frame(writer, opcode, payload)` encoding RFC 6455 payload lengths (`< 126`, `< 65_536` with 2-byte big-endian, `>= 65_536` with 8-byte big-endian).
  - Rewrite `send_json(writer, value)` (`:92-95`) to call `send_frame(writer, 0x81, payload)`.
  - Rewrite `receive_json(reader, writer, buffer)` (`:50-89`) to use `while True:` (non-recursive) and reply `await send_frame(writer, 0x8A, payload)` when `opcode == 9` (Ping).
- `examples/crates/e2e-support/live/run-scripted-relay.py`:
  - Add `send_frame(writer, opcode, payload)`, delegate `send_json` (`:101-110`) to it, and in `receive_json(reader, writer, buffer)` (`:66-98`) reply `await send_frame(writer, 0x8A, payload)` when `opcode == 9` (Ping).
- `examples/crates/e2e-support/live/check-supervisor-lifetime.py` (or a small companion check in `examples/crates/e2e-support/live/`):
  - Add framing/Ping verification confirming `run-publication-relay.py` handles `>= 126`-byte and `>= 256`-byte frames and both relays answer Ping with Pong.

### 4. `examples/fava-repl` (Wire 4 Fault Relays + `SIGKILL` Durability + Remote NIP-09 Deletion)
- `examples/fava-repl/modules/fava_router_outbox/tests/scripts.rs` & `examples/fava-repl/showcase/routing/routing.fava`:
  - Pass `"failure_indexer={failure_indexer}"` alongside `"relay={relay}"`, `"indexer={indexer}"`, `"fallback={fallback}"`.
  - Add `$failure_indexer` to `OutboxRouter` in `routing.fava` (verifying `$ordinary_note` still resolves through `$indexer` and `$empty_note` still resolves through `$fallback` despite the failing indexer).
- `examples/fava-repl/modules/fava_publications/tests/scripts.rs` & `examples/fava-repl/showcase/publication-progress/publication-progress.fava`:
  - Pass `"silence={silence}"`, `"silence_receipt_socket={silence_receipt_socket}"`, `"failure={failure}"`, `"later={later}"` into `publication-progress` tests.
  - Exercise:
    - `$silence` + `$silence_receipt_socket`: publish to `$silence`, verify the Unix receipt socket returns the exact event id while the publication remains non-terminal (`unanswered_relays == [$silence]`), then `stop_publication` transitions it to terminal.
    - `$failure` (post-handshake close without `OK`): publish to `[$accept, $failure]`, verify `$accept` accepts while `$failure` stays unanswered (never falsely `Accepted`), then `stop_publication`.
    - `$later`: publish to `[$accept, $later]` (or route via `$later`) and verify real-relay acceptance from `$later`.
- `examples/fava-repl/Cargo.toml`, `examples/fava-repl/BUILD.bazel`, and `examples/fava-repl/modules/fava_publications/`:
  - Add `fava-publications-store-json` (`//crates/publications-store/json:lib`) to `examples/fava-repl`.
  - Expose `JsonPublicationStore::open(dir)` in `examples/fava-repl/modules/fava_publications/mod.rs` (matching `SqliteStoreBackend::open(path)`).
  - Add a cross-process `SIGKILL` durability test in `examples/fava-repl/modules/fava_publications/tests/scripts.rs`:
    1. Spawn child `fava-repl` #1 with `JsonPublicationStore::open(pub_dir)` + `SqliteStoreBackend::open(db_path)` under the `publication-progress` fixture, publish a note to `[$accept, $silence]` (or `$silence` first, or `[$later]` stopped/restarted) — specifically: publish to `$silence` so `{silence_receipt_socket}` deterministically confirms `<id>.json` was written and sent on the wire while still non-terminal, OR publish an unsigned event (no `log_in`) to `$accept`, wait until `<id>.json` appears on disk, then `kill(child1, SIGKILL)`!
    2. Note: publishing an unsigned event (or to `[$accept]` with no signer bound yet, or waiting for `<id>.json` + `{silence_receipt_socket}`) before `SIGKILL`, then spawning child `fava-repl` #2 on the same `pub_dir` + `db_path` with `log_in($alice_signer)` and `$accept` reachable, proves end-to-end: (a) `<id>.json` survived `SIGKILL`, (b) child #2 restored it from disk, (c) signing + real-relay WebSocket delivery completed after `log_in`, (d) `is_terminal() == true`, and (e) `<id>.json` was deleted from `pub_dir`!
- `examples/fava-repl/showcase/subscriptions-subscribe/subscriptions-subscribe.fava`:
  - Right after lines `51-58` (local kind-5 deletion through `$fava`), add a remote NIP-09 deletion step:
    - Publish a new note `$remote_live` via external `nak` to `$relay` and wait for `$sub` (`kinds: 1`) to receive it.
    - Open `$deletions = $fava.subscribe({ authors: $author, kinds: 5 }).only_on_relays($on_a).start()` so real `nostr-rs-relay` delivers kind-5 frames over WebSocket.
    - Publish a `kind: 5` deletion referencing `$remote_live.id` via external `nak` to `$relay` (never through `$fava`).
    - Assert `$sub` retracts `$remote_live` live over the wire (`wait!($sub.event_count == 1)` and `$sub.events.0.id == $early.id`), then drop `$deletions`.

### 5. `crates/fava` (Teardown / OS-Thread + `/dev/fd` Leak Proof)
- `crates/fava/tests/teardown.rs` (new) + `crates/fava/BUILD.bazel` + `crates/fava/Cargo.toml`:
  - Register a dedicated `rust_test(name = "teardown", ...)` target linking `fava`, `fava-event-store`, `fava-event-store-sqlite`, `fava-publications-store-json`, `fava-transport-websocket`, `fava-router-outbox`, `fava-signer-local`, `fava-event-builder`, `fava-relay-pools`, `fava-primitives`, `tokio`.
  - Helper `open_fd_count() -> usize` counting entries in `/dev/fd` (macOS) or `/proc/self/fd` (Linux).
  - Wrapper `DropTrackingBackend<B>` around `SqliteStoreBackend` that decrements an `Arc<AtomicUsize>` / signals a channel on `Drop` (proving `fava-event-store`'s detached OS thread exited).
  - Test 1 (`dropping_fava_closes_sockets_and_exits_worker_threads`):
    - Starts a minimal loopback Tokio WebSocket listener, records baseline `open_fd_count()`, builds `Fava` with `JsonPublicationStore` + `DropTrackingBackend<SqliteStoreBackend>` + `WebSocketTransport::new()`, opens a live subscription, starts a parked publication (unsigned or targeting the loopback listener), verifies socket connected, drops every handle (`subscription`, `publication`, `fava`), waits with bounded timeout for backend `Drop` signal and open-FD count to return to `<= baseline` (delta `0`).
  - Test 2 (`#[ignore = "blocked on Plan 006: OutboxRouter::Shared.fava strong Arc cycle"]` `dropping_fava_with_outbox_router_closes_sockets_and_exits_worker_threads`):
    - Same proof with `OutboxRouter::build([])` installed; ready to un-ignore the moment Plan `006` merges.

## Risks & Mitigations

- **Risk**: `open_fd_count()` flakiness if Tokio's runtime or parallel Rust tests open/close sockets concurrently.
  - **Mitigation**: Run `teardown.rs` in its own dedicated test binary (`//crates/fava:teardown`) with single-threaded or isolated per-test Tokio runtimes created *inside* the test (so the runtime's own epoll/kqueue FD is also outside or accounted for before baseline measurement: measure baseline *inside* `#[tokio::test]` after runtime startup, and drop all `Fava` handles before measuring post-drop FDs).
- **Risk**: `SIGKILL` durability test racing between `publish().start()` returning and `<id>.json` flush, or relying on Plan `008`'s atomic write.
  - **Mitigation**: `FavaPublications::publish` writes `<id>.json` synchronously before returning `PublicationId`; polling for `<id>.json` (or awaiting `{silence_receipt_socket}` receipt) before `SIGKILL` ensures the file is written cleanly before the abrupt kill, making the test deterministic and independent of Plan `008`.
- **Risk**: `routing.fava` or `publication-progress.fava` timing sensitivity when adding `$failure_indexer` / `$silence` / `$failure`.
  - **Mitigation**: Assert only deterministic outcomes (receipt socket confirms wire arrival on `$silence`; `$accept` accepts while `$failure` stays unanswered; `$ordinary_note` arrives from `$relay` via `$indexer` while `$failure_indexer` is configured) with no fixed sleeps.
