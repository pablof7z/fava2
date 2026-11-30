# Concept: Blossom Support in Fava (`fava-blossom`)

- **Slug**: blossom-support
- **Created**: 2026-11-30
- **Authoritative spec**: `docs/specs/blossom.md` (in `blossom-support` worktree)

## Chosen Concept

A dedicated protocol crate `fava-blossom` implementing BUD-01, BUD-02, and BUD-03 client support
for both Rust and Swift/iOS consumers, keeping `fava` core completely unaware of Blossom.

- **BUD-03 media server lists (kind `10063`)**: `ServerList` wrapping `fava-nip51::List`
  (`add_server`, `remove_server`, `servers`, `Draft`, `From<&Event>`, `From<Event>`,
  `From<ServerList> for EventBuilder`), reactive reads via `fava.blossom_servers(author)`, and
  publishing through the single `fava.publish(list).start()` door.
- **BUD-01 / BUD-02 HTTP operations over `reqwest`**: reuses `reqwest` (the same external HTTP
  crate used by `fava-transport-websocket` for NIP-11) internally with no new internal Fava HTTP
  abstraction crate; kind `24242` auth events signed through `fava.sign(...)` / `Signer::sign`:
  - **Upload (`PUT /upload`)**: single target server; supports streaming from file path (chunked
    SHA-256 pass from disk, then chunked HTTP upload via `reqwest::Body::wrap`), in-memory bytes,
    or pre-hashed `AsyncRead`; progress callbacks and cancellation; returns `BlobDescriptor`.
  - **Download (`GET /<sha256>[.<ext>]`)**: ordered fallback across primary `BlossomUrl` server,
    explicit fallback servers, and lazy author kind `10063` resolution; automatic `t="get"` auth
    retry on `401`/`403` when a signer is available; chunk-by-chunk streaming with incremental
    SHA-256 verification and `DownloadChunk::Reset { server }` on mid-stream fallback; progress
    callbacks and cancellation.
  - **List (`GET /list/<pubkey>`)**: optional `since`/`until`, `401`/`403` auth retry, cancellation.
  - **Delete (`DELETE /<sha256>`)**: signed `t="delete"` + `x=<sha256>` auth, cancellation.
- **Swift / UniFFI projection**: optional `uniffi` feature, `uniffi.toml` with `package_functions`,
  and `swift/FavaBlossom.swift` providing `extension Fava` APIs, `LiveServerList: LiveSource`,
  `ServerList` editing, `AsyncThrowingStream<DownloadChunk, Error>` streaming downloads, progress
  closures, and `withTaskCancellationHandler` bridging Swift `Task` cancellation to Rust
  `CancellationToken`.

## Scope & Trade-offs

- **In scope**: BUD-01/02/03 client operations, single-server upload, multi-server download
  fallback, streaming, progress, cancellation, Rust + Swift bindings.
- **Deferred / out of scope**: blob caching (apps own caching), multi-server upload fan-out,
  server-side Blossom hosting, NIP-96 (permanently excluded), and extended BUDs (BUD-04..BUD-09).
- **Trade-off**: reusing `reqwest` internally avoids premature HTTP crate abstraction while
  sharing the exact dependency `fava-transport-websocket` already uses.
