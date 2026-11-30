# Validate `013-blossom-cli-and-e2e-hardening`

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava-blossom:tests //crates/fava-blossom:doc \
  //crates/fava-cli:tests \
  //crates/fava:teardown \
  //examples/fava-repl:fava_router_outbox_scripts \
  //examples/fava-repl:fava_publications_scripts \
  //examples/fava-repl:fava_scripts
tools/bazelw test --config=uniffi //crates/fava-cli:swift_visibility
```

1. **`fava-blossom` upload integrity & connect timeout**:
   - Confirm `upload_rejects_mismatched_descriptor_sha256` in `crates/fava-blossom/src/tests/http_tests.rs` returns `BlossomError::InvalidResponse` when the server's `BlobDescriptor.sha256` disagrees with the uploaded payload's SHA-256.
   - Confirm `crates/fava-blossom/src/lib.rs` builds `HTTP_CLIENT` with `connect_timeout(Duration::from_secs(10))` and no overall `.timeout(...)`.
   - Confirm `//crates/fava-cli:swift_visibility` passes under `--config=uniffi`, proving the UniFFI `BlossomError` surface did not regress.
2. **`fava-cli` external `uniffi.toml` discovery & atomic staging**:
   - Confirm `crates/fava-cli/src/swift/tests.rs` covers git/registry `source` packages with `uniffi.toml`, multi-version registry dependencies without `uniffi.toml`, unreachable packages excluded, colliding `uniffi.toml` crate names rejected, and `replace_directory` preserving an existing output directory on mid-stage failure.
3. **Python fixture relays & 4 newly wired fault relays**:
   - Confirm `run-publication-relay.py` encodes `>= 126`-byte and `>= 256`-byte frames cleanly and both `run-publication-relay.py` and `run-scripted-relay.py` reply Pong (`0x8A`) to Ping (`opcode == 9`).
   - Confirm `//examples/fava-repl:fava_router_outbox_scripts` exercises `{failure_indexer}` in `routing.fava`.
   - Confirm `//examples/fava-repl:fava_publications_scripts` exercises `{silence}` (+ `{silence_receipt_socket}`), `{failure}`, and `{later}` in `publication-progress.fava` / `scripts.rs`.
4. **Cross-process `SIGKILL` durability**:
   - Confirm the `SIGKILL` E2E test in `examples/fava-repl/modules/fava_publications/tests/scripts.rs` kills child process 1 after persistence, starts child process 2 on the same `JsonPublicationStore` directory and SQLite cache, delivers the restored publication to `$accept`, reaches `is_terminal() == true`, and deletes `<id>.json`.
5. **Teardown / OS-thread + `/dev/fd` leak check**:
   - Confirm `//crates/fava:teardown` passes with backend `Drop` confirmed and open-FD delta `== 0` for plain `Fava`, and leaves the `OutboxRouter` companion test clearly marked `#[ignore]` pending Plan `006` item 1.
6. **Real-relay remote NIP-09 deletion**:
   - Confirm `//examples/fava-repl:fava_scripts` passes with external `nak` publishing a `kind: 5` deletion to `$relay` (received via an explicit `kinds: 5` subscription) and retracting the deleted note from `$sub` (`kinds: 1`).
