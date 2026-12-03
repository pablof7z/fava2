# fava-blossom

Blossom media support for fava2: managing kind `10063` media server lists (BUD-03), building
kind `24242` authorization events (BUD-01/BUD-02), and uploading, downloading with automatic
server fallback, listing, and deleting binary blobs over HTTP, in Rust and Swift.

## Requested

In time order. Entries before 2026-09-03 were said about NMP or fava v1, which fava2 replaces;
they are quoted where the direction holds here.

> it would be better if NMP ships something more idiomatic for blossom uploads -- don't you think?

2026-06-03 22:20, Claude Code session `83b5dae5-d3f4-4f4d-b12f-9d04d17c9139`.

> I don't want zaps in v1, I dont want nwc in v1 -- and I don't want NIP-96 support ever (not planned, only blossom) -- you didn't mention blossom on your list -- isnt that supported? if it is, what else did you not mention

2026-06-28 10:29, Claude Code session `22382511-5120-4553-b3b7-140fa9e55678`. NIP-96 is permanently
excluded; Blossom is the only media protocol.

> I imagine using something like nip29.publish(articleEvent) or const photo = Nip68.buildPhoto(); const blossom = Blossom.upload('./file.png'); photo.url = blossom.url;  nip29.publish(photo);

2026-07-11 09:46, Codex session `019f5007-c99a-7890-8cb3-dbafe817a501`. Pseudocode illustrating
the handoff from a Blossom upload result into an event draft.

> send a subagent to delete:
>
> * negentropy all together
> * blossom support
>
> do both of those in a git worktree and merge directly into master (no pr)

2026-08-19 08:31, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. Deleted Blossom in
fava v1 during its reset. Changed by the 2026-11-30 request below.

> Let's ensure that the spec also captures that we want stuff like a crate that is able to provide this nip02.follow(bob) or nip29.bookmark_group('groupid', ['relay1']) / nip29.bookmark_relay('relay2') and the antagonist .unfollow, .unbookmark_...() and other fucntions like that, or nip65.add_read_relay() or blossom.add_media_server('https:///...') …

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. Illustrative naming for a
Blossom media-server list edit built on the publishing primitives.

> /speckit-assess-shape blossom support in fava

2026-11-30 09:24, Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`.

> /speckit-assess-define blossom support in fava

2026-11-30 09:26, Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`. This changes the
2026-08-19 deletion: Blossom support is in scope for fava2.

An agent asked seven scoping questions covering Blossom operations, multi-server behavior, blob
caching, Swift bindings, HTTP client structure, streaming/progress/cancellation, and server
hosting. The user answered:

> 1. kind 10063 + upload/get/list/delete
> 2. upload to one serer for now. Fall-back automatically when download fails.
> 3. Apps own handling how to cache. For now.
> 4. swift too
> 5. keep internal for now; or if theres a sensible http external crate we should use we can use that in both blossom and nip11, etc
> 6. progress callbacks / cancellation, streaming of data as it comes are desired
> 7. hosting is out of scope.

2026-11-30 15:28, Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`.

> from here go ahead and go in autonomous mode all the way to building + testing it throughouly

2026-11-30 15:28, Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`.

Adjacent demands that apply:
- `fava` core knows no protocol ([Boundaries](boundaries.md), [Protocols](protocols.md)).
- Signing goes through one door (`fava.sign(...)` / `Signer::sign`, [fava-signer](signer.md));
  publishing goes through `fava.publish(...)` ([fava-publications](publications.md)); list editing
  composes on `fava-nip51` ([fava-nip51](nip51.md) A11).
- A protocol crate validates only what its protocol requires and preserves unknown tags and
  content ([Boundaries](boundaries.md)).
- A feature hangs off `fava` with one public door in both Rust and Swift
  ([Swift bindings](swift-bindings.md) A1, A2, A8, A20), and Swift async calls terminate promptly
  when their Swift task is cancelled ([Swift bindings](swift-bindings.md) A6).

## Assumptions

- A1. **Separate protocol crate and boundaries.** `fava-blossom` lives at `crates/fava-blossom`
  and depends on `fava`, `fava-event-builder`, `fava-live`, `fava-nip51`, `fava-primitives`, and
  `fava-signer` (plus `fava-uniffi` and `uniffi` behind its optional `uniffi` Cargo feature).
  `fava` core knows nothing about Blossom and adds no Blossom types, kinds, or HTTP dependencies.
- A2. **HTTP client shared via `reqwest`.** `fava-blossom` uses `reqwest` directly — the same
  external HTTP crate already used by `fava-transport-websocket` for NIP-11 — without introducing
  a new internal HTTP abstraction crate. A lazily initialized process-wide `reqwest::Client`
  (`OnceLock`) shares connection pools and TLS sessions across calls and stays internal to
  `fava-blossom`. Streaming downloads use `reqwest::Response::chunk()`; streaming uploads use
  `reqwest::Body::wrap(...)` over a custom `http_body::Body` built with `bytes` and `http-body`
  (both already in `Cargo.lock`).
- A3. **Protocol constants and value types.**
  - `KIND_SERVER_LIST: u16 = 10063` (BUD-03) and `KIND_AUTH: u16 = 24242` (BUD-01/BUD-02).
  - `ServerUrl` is a validated `http` or `https` base URL with a host, matching
    `fava_primitives::RelayUrl`'s conventions: `parse(&str) -> Result<Self, ParseError>`,
    `as_str(&self) -> &str` preserving parsed trailing-slash spelling, while equality, ordering,
    and hashing normalize the parsed URL so `https://a.example` and `https://a.example/` compare
    equal. Endpoint paths strip any trailing slash before appending `/upload`, `/<sha256>[.<ext>]`,
    or `/list/<pubkey>`.
  - `BlobHash` is a 32-byte SHA-256 digest matching `EventId`/`PublicKey`: `from_hex`, `to_hex`
    (lowercase), `from_byte_array`, `as_bytes`, `to_bytes`, and `sha256(&[u8]) -> BlobHash`.
  - `BlossomUrl` parses an `http`/`https` URL whose final path segment is `<64-hex-sha256>` with
    an optional `.<ext>` suffix (`BlossomUrl::parse(&str) -> Result<Self, ParseError>`), exposing
    `server() -> &ServerUrl`, `sha256() -> BlobHash`, `extension() -> Option<&str>`, and
    `BlossomUrl::new(server, sha256, extension)`.
  - `BlobDescriptor` represents the BUD-02 JSON blob descriptor: `url: String`,
    `sha256: BlobHash`, `size: u64`, `mime_type: Option<String>` (JSON `"type"`), and
    `uploaded: Timestamp`.
  - `TransferProgress` carries `transferred: u64` and `total: Option<u64>`.
- A4. **BUD-03 `ServerList`.** `ServerList` wraps `fava_nip51::List` on kind `10063`, implements
  `EventBuilderExt`, `Default`, `From<&Event>`, `From<Event>` (forcing kind `10063` and leaving author,
  `created_at`, id, and signature unset), and `From<ServerList> for EventBuilder`.
  - `servers(&self) -> Vec<ServerUrl>` reads valid `["server", url, ...]` tags in order, skipping
    malformed URLs and deduplicating by `ServerUrl` equality (first occurrence wins).
  - `add_server(self, url: &ServerUrl) -> Self` appends `["server", url.as_str()]` via
    `fava_nip51::List::add_item` unless an equivalent `ServerUrl` is already present.
  - `remove_server(self, url: &ServerUrl) -> Self` removes every `server` tag whose value parses
    to an equal `ServerUrl`.
  - Unrelated tags, malformed `server` tags, and content survive edits unchanged. Publishing uses
    the one door: `fava.publish(list).start()?`.
- A5. **Reactive server list read (updated 2026-12-02, [fava](fava.md) A57).** `FavaBlossom` is an
  extension trait on `Fava` (matching `fava_profile::FavaProfile` and `fava_follows::FavaFollows`).
  `fava.blossom_servers(author: PublicKey) -> LatestQuery<ServerList>` builds a lazy single-entity
  read over `Filter::new().kinds(KIND_SERVER_LIST).authors(author)` under `fava`'s routers.
  Nothing starts until `.start()`; `.start().live()` returns `Live<Option<ServerList>>` tracking
  the newest kind `10063` event by `(created_at, id)` and holds the subscription alive until the
  returned `Live` and every derived view drop. Internal `resolve_author_servers` uses
  `fava.blossom_servers(author).close_on_eose().start()`. UniFFI calls
  `fava.blossom_servers(author).start().live()` so Swift `fava.blossomServers(for:)` is unchanged.
- A6. **BUD-01/BUD-02 authorization (`kind 24242`).**
  - `AuthAction` has four variants: `Upload(BlobHash)`, `Get(BlobHash)`, `List`, and
    `Delete(BlobHash)`.
  - `auth_event(action: AuthAction, expiration: Timestamp) -> EventBuilder` builds an unsigned
    kind `24242` draft with `["t", <verb>]`, `["expiration", <secs>]`, `["x", <sha256>]` (for
    `Upload`, `Get`, and `Delete`), and a short human-readable `content` description.
  - HTTP operations default to `expiration = Timestamp::now() + 300s` (5 minutes) and sign through
    `fava.sign(draft)` (or an explicit `.with_session(session)` accepting `impl Into<Session>`,
    where `Session::Signer(signer)` signs and `Session::ReadOnly(_)` fails with
    `BlossomError::Sign(SignError::NoSigner)` only when signing is needed). The
    signed event is serialized as compact UTF-8 JSON and standard-base64 encoded into
    `Authorization: Nostr <base64>`.
  - `upload` and `delete` always send authorization. `download` and `list` attempt an
    unauthenticated `GET` first; on `401` or `403`, if a signer is available, they sign a kind
    `24242` auth event and retry that server once.
- A7. **Upload (`PUT /upload`).** Targets one `ServerUrl`. `UploadSource` supports three inputs:
  `Bytes(bytes::Bytes)`, `File(PathBuf)`, and `Reader { reader, sha256, size }` (pre-hashed
  `AsyncRead + Unpin + Send + Sync`, because BUD-02 requires `x=<sha256>` in the auth header
  before the request body is sent). For `File`, `fava-blossom` streams the file from disk in
  64 KiB chunks into `sha2::Sha256` first so large files are never buffered in RAM, signs the auth
  event, then rewinds and streams chunks over `reqwest::Body::wrap(...)` with `Content-Length`,
  optional `Content-Type`, progress callbacks, and cancellation checked between chunks. Returns
  `BlobDescriptor`.
- A8. **Download (`GET /<sha256>[.<ext>]`) with automatic fallback, streaming, and SHA-256
  verification.**
  - `DownloadTarget` accepts either a `BlobHash` or a parsed `BlossomUrl` (which contributes its
    server as the first candidate and its extension, if any).
  - Candidate servers are tried in order and deduplicated by `ServerUrl` equality (first-seen
    order): (1) the `BlossomUrl`'s server (if any), (2) explicit `.servers(...)` in caller order,
    and (3) `.author(pubkey)`'s kind `10063` servers resolved lazily only if earlier candidates
    fail or none were given. Lazy author resolution reads `fava.query` from cache first; if no
    kind `10063` event is cached, it runs a finite `fava.subscribe(...).close_on_eose()` until the
    first event arrives or backfill completes, respecting the cancellation token.
  - Every response streams chunk-by-chunk via `reqwest::Response::chunk()`, updating an
    incremental `sha2::Sha256` hasher and invoking `on_progress` as bytes arrive.
  - Before any chunk is yielded to the consumer, an HTTP error, transport error, or auth retry
    failure silently falls back to the next server. Once chunks have been yielded, a mid-stream
    transport error or an EOF SHA-256 mismatch triggers fallback to the next remaining server and
    emits `DownloadChunk::Reset { server }` before that server's chunks so the consumer discards
    partial bytes and restarts from byte 0 (progress resets to `transferred = 0`). If no server
    remains, the stream yields `Err(BlossomError::AllServersFailed(...))` before EOF so a corrupt
    blob never terminates cleanly.
  - `.bytes()` consumes `.stream()`, clears its buffer on `Reset`, and returns verified
    `bytes::Bytes`.
- A9. **List (`GET /list/<pubkey>`) and Delete (`DELETE /<sha256>`).**
  - `blossom_list` accepts optional `since: Timestamp` and `until: Timestamp` query parameters,
    retries once with `t="list"` auth on `401`/`403` when a signer is available, and parses the
    JSON array of `BlobDescriptor`.
  - `blossom_delete` signs `t="delete"` + `x=<sha256>` auth, sends `DELETE {server}/{sha256}`,
    and succeeds on any `2xx` HTTP status.
- A10. **Cancellation and progress.** Rust operations accept an optional
  `tokio_util::sync::CancellationToken` (re-exported by `fava-blossom` as `CancellationToken`).
  Cancellation is checked across signing, lazy server discovery, HTTP request dispatch, and every
  uploaded or downloaded chunk; a cancelled operation stops immediately without attempting
  remaining fallback servers and returns `BlossomError::Cancelled`. Progress callbacks are invoked
  synchronously when each chunk is sent or received with no artificial throttling or watchdog
  machinery.
- A11. **Errors and outcomes.** One `BlossomError` enum (`#[uniffi(flat_error)]` when `uniffi` is
  enabled) reports concrete outcomes without interpretive status buckets: `NoServers`,
  `Sign(SignError)`, `Cancelled`, `Transport { server, message }`,
  `Server { server, status, reason }` (reading BUD-01's `X-Reason` response header when present),
  `InvalidResponse { server, message }`, `Io(String)`, and
  `AllServersFailed(Vec<ServerFailure>)`, where `ServerFailure` pairs `server: ServerUrl` with
  `ServerFailureKind::{Transport, Http, Sign, HashMismatch}`.
- A12. **Out of scope.** Blob caching (apps own caching), multi-server upload fan-out, server-side
  Blossom hosting, NIP-96, and extended BUDs (BUD-04 mirror, BUD-05 media optimization, BUD-06
  upload preflight, BUD-07 payment required, BUD-08 `imeta`/NIP-94 generation, BUD-09 reporting).
- A13. **Swift / UniFFI projection.** Compiled behind `#[cfg(feature = "uniffi")]` with
  `crates/fava-blossom/uniffi.toml` (`omit_argument_labels = true` and `package_functions` hiding
  every `packageBlossom*` function) and `crates/fava-blossom/swift/FavaBlossom.swift` providing
  the sole public `extension Fava` door and `LiveServerList: LiveSource`.
  - `ServerUrl`, `BlobHash`, `BlossomUrl`, `ServerList`, `LiveServerList`, `TransferCancel`, and
    `BlossomDownloadStream` cross as UniFFI objects (`ServerUrl`, `BlobHash`, and `BlossomUrl`
    also `by_value!` with `Eq, Hash`); `BlobDescriptor` and `TransferProgress` cross as records;
    `DownloadTarget` and `BlossomDownloadChunk` cross as enums; `BlossomError` crosses as a flat
    error; `ProgressListener` crosses as a foreign callback trait wrapped by Swift closures.
  - Because UniFFI 0.32.2 does not propagate Swift `Task` cancellation into Rust
    ([Swift bindings](swift-bindings.md) A6), every Swift async Blossom call creates a
    `TransferCancel` (wrapping Rust `CancellationToken`) and runs inside
    `withTaskCancellationHandler { ... } onCancel: { cancel.cancel() }`. Streaming downloads expose
    `AsyncThrowingStream<BlossomDownloadChunk, Error>` backed by pull-based
    `BlossomDownloadStream.nextChunk()`, giving automatic backpressure and immediate cancellation
    both on task cancellation and when iteration ends early.
  - `ServerList` projects `new`, `fromEvent`, `servers`, `addServer`, `removeServer`, and
    `toEventBuilder` so Swift apps publish edits through `fava.publish(.builder(list.toEventBuilder())).start()`.

## Design

`fava-blossom` owns Blossom's protocol types, kind `10063` server list, kind `24242`
authorization drafts, and BUD-01/BUD-02 HTTP operations. All operations hang off `Fava` through
the `FavaBlossom` extension trait (one door in Rust and Swift), using `fava`'s existing signing,
querying, subscriptions, and publishing.

### Rust API

```rust
pub const KIND_SERVER_LIST: u16 = 10063;
pub const KIND_AUTH: u16 = 24242;

pub use tokio_util::sync::CancellationToken;

pub struct ServerUrl { /* validated http/https base URL */ }
pub struct BlobHash([u8; 32]);
pub struct BlossomUrl { /* server + sha256 + optional extension */ }

pub struct BlobDescriptor {
    pub url: String,
    pub sha256: BlobHash,
    pub size: u64,
    pub mime_type: Option<String>,
    pub uploaded: Timestamp,
}

pub struct TransferProgress {
    pub transferred: u64,
    pub total: Option<u64>,
}

pub enum AuthAction {
    Upload(BlobHash),
    Get(BlobHash),
    List,
    Delete(BlobHash),
}

pub fn auth_event(action: AuthAction, expiration: Timestamp) -> EventBuilder;

pub struct ServerList(fava_nip51::List);
impl ServerList {
    pub fn new() -> Self;
    pub fn servers(&self) -> Vec<ServerUrl>;
    pub fn add_server(self, url: &ServerUrl) -> Self;
    pub fn remove_server(self, url: &ServerUrl) -> Self;
}
impl EventBuilderExt for ServerList {}
impl From<&Event> for ServerList {}
impl From<Event> for ServerList {}
impl From<ServerList> for EventBuilder {}

pub enum UploadSource {
    Bytes(bytes::Bytes),
    File(PathBuf),
    Reader {
        reader: Box<dyn tokio::io::AsyncRead + Unpin + Send + Sync>,
        sha256: BlobHash,
        size: u64,
    },
}

pub enum DownloadTarget {
    Hash(BlobHash),
    Url(BlossomUrl),
}

pub enum DownloadChunk {
    Data(bytes::Bytes),
    Reset { server: ServerUrl },
}

pub struct DownloadStream { /* active reqwest::Response + incremental Sha256 + remaining candidates */ }
impl DownloadStream {
    pub fn sha256(&self) -> BlobHash;
    pub fn server(&self) -> &ServerUrl;
    pub fn content_type(&self) -> Option<&str>;
    pub fn content_length(&self) -> Option<u64>;
    pub async fn next(&mut self) -> Option<Result<DownloadChunk, BlossomError>>;
    pub async fn collect(self) -> Result<bytes::Bytes, BlossomError>;
}

pub trait FavaBlossom {
    fn blossom_servers(&self, author: PublicKey) -> LatestQuery<ServerList>;
    fn blossom_upload(&self, server: ServerUrl, source: impl Into<UploadSource>) -> UploadBuilder;
    fn blossom_download(&self, target: impl Into<DownloadTarget>) -> DownloadBuilder;
    fn blossom_list(&self, server: ServerUrl, pubkey: PublicKey) -> ListBuilder;
    fn blossom_delete(&self, server: ServerUrl, sha256: BlobHash) -> DeleteBuilder;
}
```

#### Rust usage

```rust
use fava_blossom::{
    BlossomUrl, CancellationToken, DownloadChunk, FavaBlossom, ServerList, ServerUrl, UploadSource,
};

// 1. Read and update kind 10063 media servers
let live_servers = fava.blossom_servers(me).start().live();
let primary = ServerUrl::parse("https://blossom.example.com")?;
let backup = ServerUrl::parse("https://cdn.example.net")?;
let list = ServerList::new().add_server(&primary).add_server(&backup);
fava.publish(list).start()?;

// 2. Stream a file upload to one server with progress & cancellation
let cancel = CancellationToken::new();
let descriptor = fava
    .blossom_upload(primary.clone(), UploadSource::file("./photo.png"))
    .content_type("image/png")
    .on_progress(|p| eprintln!("{}/{:?}", p.transferred, p.total))
    .cancel_token(cancel.clone())
    .send()
    .await?;

// 3. Stream a download with automatic fallback (URL server -> explicit fallback -> author's 10063)
let url = BlossomUrl::parse(&descriptor.url)?;
let mut stream = fava
    .blossom_download(url)
    .servers([backup])
    .author(author_pubkey)
    .on_progress(|p| eprintln!("downloaded {}", p.transferred))
    .cancel_token(cancel)
    .stream()
    .await?;

let mut buf = Vec::new();
while let Some(chunk) = stream.next().await {
    match chunk? {
        DownloadChunk::Data(bytes) => buf.extend_from_slice(&bytes),
        DownloadChunk::Reset { .. } => buf.clear(),
    }
}

// 4. List and delete blobs
let blobs = fava.blossom_list(primary.clone(), me).send().await?;
fava.blossom_delete(primary, descriptor.sha256).send().await?;
```

### Swift API

`crates/fava-blossom/swift/FavaBlossom.swift` exposes `FavaBlossom` methods directly on `Fava`,
bridging Swift `Task` cancellation to Rust's `CancellationToken`:

```swift
import Fava

// Reactive kind 10063 server list (works with @Live in SwiftUI)
let liveServers: LiveServerList = fava.blossomServers(for: authorPubkey)

// Edit and publish kind 10063 via the single publishing door
let server = try ServerUrl.parse("https://blossom.example.com")
let list = ServerList().addServer(server)
try fava.publish(.builder(list.toEventBuilder())).start()

// Upload from Data, file path, or file URL with progress and Swift Task cancellation
let descriptor = try await fava.blossomUpload(
    to: server,
    fileURL: photoURL,
    contentType: "image/jpeg",
    onProgress: { progress in
        print("\(progress.transferred) / \(progress.total ?? 0)")
    }
)

// Streaming download with automatic fallback and SHA-256 verification
let url = try BlossomUrl.parse(descriptor.url)
for try await chunk in fava.blossomDownloadStream(url: url, author: authorPubkey) {
    switch chunk {
    case .data(let bytes):
        handle.write(bytes)
    case .reset:
        try handle.truncate(atOffset: 0)
    }
}

// Or collect verified bytes directly
let data: Data = try await fava.blossomDownload(url: url, author: authorPubkey)

// List and delete
let blobs = try await fava.blossomList(on: server, pubkey: myPubkey)
try await fava.blossomDelete(on: server, sha256: descriptor.sha256)
```
