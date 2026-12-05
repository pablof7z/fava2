# Contract: In-Repo Local Relay Binary (`fixtures/local-relay`)

**Feature**: `017-relay-building` | **Date**: 2026-12-03

Defines the tiny local relay CLI binary (~100 lines, zero custom database code) that wires `fava-relay-server` directly onto `fava-event-store-sqlite` (or `fava-event-store-memory`), replacing the external patched `nostr-rs-relay` v0.8.12 binary across `fixtures/e2e-support`, `examples/fava-repl`, and `fixtures/swift-fava`.

---

## 1. CLI & Environment Contract

```text
fava-local-relay [OPTIONS]

Options:
  --listen <ADDR>     TCP bind address (default: 127.0.0.1:0)
  --dir <PATH>        Directory for `fava-event-store-sqlite` DB (uses `MemoryStoreBackend::unbounded()` if omitted)
  --name <STRING>     Optional NIP-11 relay name (default: "fava-local-relay")
  --auth              Enable server-side NIP-42 AUTH challenges on connect
```

- **Storage**: Directly constructs `Arc::new(EventStore::new(SqliteStoreBackend::open(dir.join("events.sqlite"))?))` (or `MemoryStoreBackend::unbounded()`) and passes it to `RelayServer::builder(store)`. Zero duplicated SQLite schema or query code.
- **Readiness FIFO (`FAVA_E2E_READY_FIFO`)**:
  - When `FAVA_E2E_READY_FIFO` is set, after `RelayServer::bind` succeeds, writes `BOUND:<ip>:<port>\n` to the FIFO and closes it.
  - On bind or store-open error, writes `ERROR:<message>\n` to the FIFO and exits non-zero.
  - Drop-in compatible with `fixtures/e2e-support/live/run-local-relay.sh`, `run-supervised.py`, `examples/fava-repl/commands/relays/ordinary.fava`, and `fixtures/swift-fava/README.md`.
- **Signals**: Handles `SIGINT` and `SIGTERM` by calling `RelayHandle::shutdown().await` (which calls `store.flush()` before exiting `0`).

## 2. Build Graph Removals

- **`BUILD.bazel`**: Replace `alias(name = "nostr-rs-relay", ...)` and `exports_files(["nostr-rs-relay-post-bind.patch"])` with `alias(name = "local-relay", actual = "//fixtures/local-relay:fava-local-relay", visibility = ["//visibility:public"])`.
- **`MODULE.bazel`**: Remove `bazel_dep(name = "protobuf", version = "36.2")`, `crate.annotation(crate = "nostr-rs-relay", ...)`, `crate.from_cargo(name = "nostr_rs_relay_crates", ...)`, and `"nostr_rs_relay_crates"` from `use_repo`.
- **Deleted files**: `nostr-rs-relay-post-bind.patch` and `fixtures/nostr-rs-relay/`.
- **Updated callers**: `fixtures/e2e-support/BUILD.bazel`, `fixtures/e2e-support/live/BUILD.bazel`, `fixtures/e2e-support/live/run-local-relay.sh` (drops `config.toml` generation), `examples/fava-repl/BUILD.bazel`, `fixtures/swift-fava/README.md`, `docs/specs/swift-bindings.md`, and `docs/specs/verification.md`.
- **Retained fault-injection scripts**: `run-post-handshake-close.py`, `run-failure-endpoint.py`, `run-scripted-relay.py`, `run-publication-relay.py`, `run-auth-relay.py`, and `run-blossom-server.py` remain untouched.
