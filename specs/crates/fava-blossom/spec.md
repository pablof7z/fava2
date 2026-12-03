# Feature Specification: `fava-blossom`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-blossom`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, Antigravity transcript `728f8477-45a2-4260-b006-aa7aebf65cb6`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-blossom` provides client-side Blossom media support (BUD-01, BUD-02, BUD-03) on top of `fava`, `fava-nip51`, `fava-event-builder`, `fava-live`, `fava-primitives`, and `fava-signer`, with optional UniFFI/Swift bindings (`uniffi` Cargo feature).

- **Owns**:
  - BUD-03 kind `10063` media server list editing (`ServerList`, built on `fava-nip51::List` and `EventBuilderExt`) and lazy reactive reading (`FavaBlossom::blossom_servers(&self, author) -> LatestQuery<ServerList>`).
  - BUD-01/BUD-02 kind `24242` HTTP authorization event drafting (`auth_event`, `AuthAction`) signed through `fava`'s single signing door (`fava.sign(...)` / `fava-signer`).
  - Client-side Blossom HTTP operations (`blossom_upload`, `blossom_download`, `blossom_list`, `blossom_delete`) using `reqwest` directly, with chunked streaming, incremental SHA-256 verification on download, automatic multi-server download fallback, progress callbacks, and cancellation.
- **Does NOT own**:
  - NIP-96 HTTP File Storage (permanently excluded; Blossom is the sole media protocol).
  - Local blob caching or offline upload queues (owned by apps for now).
  - Multi-server upload fan-out or server-side Blossom hosting.
  - Extended BUDs (BUD-04 mirror, BUD-05 media optimization, BUD-06 upload preflight, BUD-07 payment required, BUD-08 `imeta`/NIP-94 generation, BUD-09 reporting).
  - `fava` core protocol awareness (`fava` core has zero Blossom types, kinds, or HTTP dependencies), `fava-napplets` manifest resolution, or `fava-repl` commands/showcases (`examples/fava-repl`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-03 22:20 | `digdig` `9256/transcript^3` (`83b5dae5-d3f4-4f4d-b12f-9d04d17c9139`) | `nmp` | Requested idiomatic SDK support for Blossom uploads. |
| 2026-06-28 10:29 | `digdig` `7294/transcript^2`, `^4` (`22382511-5120-4553-b3b7-140fa9e55678`) | `nmp` | Permanently excluded NIP-96 ("not planned, only blossom"); Blossom is the sole media protocol. |
| 2026-07-11 09:46 | `digdig` `16369/transcript^606` (`019f5007-c99a-7890-8cb3-dbafe817a501`) | `nmp` | Illustrative composition: upload returns a URL that feeds into an event draft published through normal Nostr publishing. |
| 2026-08-19 08:31 | `digdig` `10794/transcript^2` (`cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`) | `nmp` | Deleted Blossom support in fava v1 during reset (**superseded 2026-11-30**). |
| 2026-08-19 20:50 | `digdig` `19589/transcript^549`, `^558` (`01a0198b-ac01-7fa8-97ba-e365c60af4b0`) | `nmp` | One door for signing, querying, and publishing; thin protocol crates compose on shared primitives with intent-named edit/antagonist pairs (e.g., `blossom.add_media_server` / remove). |
| 2026-11-30 09:24–09:26 | Antigravity `728f8477-45a2-4260-b006-aa7aebf65cb6` (raw transcript step 0 & `digdig` `49293/transcript^8`) | `fava-new` | **Supersedes 2026-08-19 deletion**: initiated Blossom support in fava2 (`/speckit-assess-shape` and `/speckit-assess-define blossom support in fava`). |
| 2026-11-30 15:28 | `digdig` `49293/transcript^20`, `^23` (`728f8477-45a2-4260-b006-aa7aebf65cb6`) | `fava-new` | Settled all 7 scope boundaries: kind `10063` + `upload`/`get`/`list`/`delete`; upload to one server for now and fall back automatically on download failure; apps own caching; Swift too; keep HTTP internal or reuse a sensible external HTTP crate; streaming, progress callbacks, and cancellation; hosting out of scope. |
| 2026-11-30 15:32 | `digdig` `49306/transcript^31` | `fava-new` | Kept `fava-napplets` Option A (read-only manifest resolution) decoupled from Blossom work landing independently. |
| 2026-11-30 16:10 | `digdig` `49293/transcript^58` | `fava-new` | Requested `fava-repl` commands and showcases for `fava-blossom` (owned by `examples/fava-repl`). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-blossom/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Read, edit, and publish kind `10063` media server lists (Priority: P1)

A caller builds or edits a BUD-03 kind `10063` `ServerList` using `fava-nip51` and `EventBuilderExt`, publishes it through `fava.publish(...)`, and observes an author's newest server list reactively through `fava.blossom_servers(author)`.

**Why this priority**: Kind `10063` server lists are the Nostr-native discovery layer for Blossom media and demonstrate `fava-blossom`'s composition on `fava-nip51`, `fava-event-builder`, `fava-live`, and `fava`'s single publish door.

**Independent Test**: Edit a `ServerList` from scratch and from an existing event with unknown tags/content, publish via `fava.publish(list).start()`, and observe reactive updates and subscription teardown via `fava.blossom_servers(author)` over `fava-transport-mock`.

**Acceptance Scenarios** (`crates/fava-blossom/tests/features/server_list.feature`):

1. **Given** an existing event by `alice` with unrelated tag `["x", "keep"]`, content `"keep-content"`, and server tag `["server", "https://a.example"]`, **When** a server list starts from that event, adds `"https://b.example"`, and removes `"https://a.example"`, **Then** finalizing produces a kind `10063` event containing only `"https://b.example"` as a server while preserving `["x", "keep"]` and `"keep-content"`. *(Maps to `FR-001`)*
2. **Given** a live `blossom_servers` view for `alice` on a relay, **When** the relay delivers a kind `10063` event with `"https://one.example"` and later a newer kind `10063` event with `"https://one.example"` and `"https://two.example"`, **Then** the live view updates to `["https://one.example"]` and then `["https://one.example", "https://two.example"]`, and dropping the view closes the relay subscription. *(Maps to `FR-001`)*
3. **Given** a logged-in `fava` session for `alice`, **When** `alice` publishes a `ServerList` containing `"https://media.example"` through `fava.publish(...)`, **Then** `fava.blossom_servers(alice)` surfaces `"https://media.example"`. *(Maps to `FR-001`)*

---

### User Story 2 - Authorize and stream uploads to one Blossom server (Priority: P1)

A caller builds kind `24242` authorization drafts signed via `fava-signer` / `fava.sign(...)` and streams a blob (from memory or a file on disk) to one Blossom server via `PUT /upload`, receiving progress updates, a `BlobDescriptor` for handoff into Nostr events, and immediate cancellation support.

**Why this priority**: Streaming single-server upload with kind `24242` authorization, progress reporting, and cancellation is the primary write path Pablo explicitly requested.

**Independent Test**: Run `auth_event` assertions and execute `fava.blossom_upload(...)` for both in-memory bytes and a multi-chunk temp file against a loopback HTTP test server verifying `PUT /upload`, kind `24242` auth signature/tags, progress callbacks, and cancellation.

**Acceptance Scenarios** (`crates/fava-blossom/tests/features/auth_and_upload.feature`):

1. **Given** a blob digest and expiration timestamp `1700000300`, **When** kind `24242` authorization drafts are built for `upload`, `get`, `list`, and `delete`, **Then** each draft has kind `24242`, the matching `t` verb tag, `["expiration", "1700000300"]`, and an `x` digest tag on `upload`, `get`, and `delete` (and no `x` tag on `list`). *(Maps to `FR-002`)*
2. **Given** a logged-in `fava` session and a loopback Blossom server, **When** `alice` uploads an in-memory payload and a multi-chunk file with progress tracking, **Then** both `PUT /upload` requests carry valid signed kind `24242` `upload` authorization matching the payload SHA-256, stream progress monotonically to completion, and return `BlobDescriptor`s with matching SHA-256 and size. *(Maps to `FR-002`, `FR-003`)*
3. **Given** a logged-in `fava` session and a stalled upload server, **When** the upload's cancellation token is cancelled mid-transfer, **Then** the upload stops promptly with `BlossomError::Cancelled`. *(Maps to `FR-003`)*

---

### User Story 3 - Stream verified downloads with automatic multi-server fallback (Priority: P1)

A caller downloads a blob by `BlobHash` or `BlossomUrl` as a stream of chunks with incremental SHA-256 verification and progress callbacks. If the initial server fails, returns corrupt bytes, or drops mid-stream, `fava-blossom` automatically falls back from the URL's server to explicit server hints and lazily to the author's kind `10063` media servers, emitting `DownloadChunk::Reset` when partial bytes were already yielded, retrying once with kind `24242` auth on `401`/`403`, and honoring cancellation immediately.

**Why this priority**: Automatic multi-server download fallback, streaming delivery, SHA-256 verification, and cancellation were explicitly emphasized by Pablo in answers #2 and #6 on 2026-11-30.

**Independent Test**: Run `fava.blossom_download(...)` against loopback HTTP test servers simulating healthy streaming, `404`/`500` failover across URL server -> explicit hints -> author kind `10063` servers, corrupted payload `Reset` recovery, all-servers-corrupt failure, `401` kind `24242` auth retry, and mid-download cancellation.

**Acceptance Scenarios** (`crates/fava-blossom/tests/features/download_fallback.feature`):

1. **Given** a loopback Blossom server serving a multi-chunk blob, **When** the caller streams the download with progress tracking, **Then** chunks arrive incrementally, progress advances monotonically to the blob size, and the reassembled bytes match the expected SHA-256 digest. *(Maps to `FR-004`, `FR-006`)*
2. **Given** a `BlossomUrl` whose server returns `404`, an explicit fallback server returning `500`, and an author whose kind `10063` list points to a healthy third server, **When** the caller downloads the blob with `.servers(...)` and `.author(alice)`, **Then** `fava-blossom` tries the URL server, then the explicit hint, then lazily resolves `alice`'s kind `10063` server and returns the verified bytes. *(Maps to `FR-004`)*
3. **Given** a primary server that serves corrupted bytes and a backup server that serves the authentic blob, **When** the caller streams the download chunk by chunk, **Then** after the primary server's chunks fail SHA-256 verification at EOF, the stream emits `DownloadChunk::Reset` for the backup server and delivers the authentic bytes cleanly. *(Maps to `FR-005`)*
4. **Given** two candidate servers that both serve corrupted bytes for the requested hash, **When** the caller collects the download, **Then** the download fails with `BlossomError::AllServersFailed` recording `HashMismatch` for both servers and never returns unverified bytes. *(Maps to `FR-005`)*
5. **Given** a Blossom server that rejects unauthenticated `GET` with `401` and accepts a valid kind `24242` `get` authorization header, **When** a logged-in `fava` session downloads the blob, **Then** `fava-blossom` sends an unauthenticated `GET` first, signs a kind `24242` `get` event through `fava`, retries once, and returns the verified blob. *(Maps to `FR-002`, `FR-004`)*
6. **Given** a primary server that stalls after sending an initial chunk and a healthy backup server, **When** the download's cancellation token is cancelled mid-stream, **Then** the stream terminates with `BlossomError::Cancelled` and never contacts the backup server. *(Maps to `FR-006`)*

---

### User Story 4 - List and delete blobs on a Blossom server (Priority: P2)

A caller lists blobs owned by a public key on a Blossom server (with optional `since`/`until` filtering and `401`/`403` auth retry) and deletes a blob by SHA-256 using signed kind `24242` authorization.

**Why this priority**: Completes the four core HTTP operations explicitly selected by Pablo (`upload/get/list/delete`).

**Independent Test**: Run `fava.blossom_list(...)` and `fava.blossom_delete(...)` against loopback HTTP servers checking query parameters, kind `24242` `list`/`delete` authorization headers, and parsed `BlobDescriptor` results.

**Acceptance Scenarios** (`crates/fava-blossom/tests/features/list_and_delete.feature`):

1. **Given** a loopback Blossom server that requires kind `24242` `list` auth on `GET /list/<pubkey>` and returns two `BlobDescriptor` entries, **When** a logged-in `fava` session calls `blossom_list` with `since` and `until` timestamps, **Then** `fava-blossom` sends the `since`/`until` query parameters, retries with signed `t="list"` auth after `401`, and returns the decoded `BlobDescriptor` list. *(Maps to `FR-002`, `FR-007`)*
2. **Given** a loopback Blossom server and a logged-in `fava` session, **When** `alice` calls `blossom_delete` for a blob hash, **Then** `fava-blossom` sends `DELETE /<sha256>` with a valid signed kind `24242` `delete` authorization event carrying `["x", <sha256>]` and succeeds on `200 OK`. *(Maps to `FR-002`, `FR-007`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Kind `10063` `ServerList` via `fava-nip51` and `EventBuilderExt`, plus reactive reads)**: `fava-blossom` MUST provide `ServerList` on kind `10063` composed over `fava-nip51::List` and `EventBuilderExt` with add/remove server edits (`add_server`, `remove_server`), preservation of unrelated tags and content, publishing through `fava.publish(...)`, and lazy reactive reading via `fava.blossom_servers(author)` (`LatestQuery<ServerList>`, started with `.start().live()`) whose subscription closes on drop.
  - Verbatim quotes:
    > "1. kind 10063 + upload/get/list/delete"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`, `docs/EXPLICIT_REQUIREMENTS.md` L3360)*
    > "Let's ensure that the spec also captures that we want stuff like a crate that is able to provide this nip02.follow(bob) or nip29.bookmark_group('groupid', ['relay1']) / nip29.bookmark_relay('relay2') and the antagonist .unfollow, .unbookmark_...() and other fucntions like that, or nip65.add_read_relay() or blossom.add_media_server('https:///...') …"
    *(2026-08-19 20:50 UTC, `digdig` `19589/transcript^549`, `docs/specs/blossom.md` L36)*

- **FR-002 (Kind `24242` authorization through `fava`'s single signing door)**: `fava-blossom` MUST construct BUD-01/BUD-02 kind `24242` authorization events (`upload`, `get`, `list`, `delete`) and sign them through `fava.sign(...)` / `fava-signer` (`Signer::sign`, or an explicit `.with_session(impl Into<Session>)` override on request builders), never rolling a separate signing path. `upload` and `delete` MUST send authorization; `download` and `list` MUST attempt unauthenticated `GET` first and retry once with signed kind `24242` auth on `401`/`403` when a signer is available.
  - Verbatim quotes:
    > "let's ensure that, just because today's it's not implemented in this way (SPECIALLY because its not implemented this way!) that the spec does gather that we want signing to go through one door instead of being something that each part has to figure out."
    *(2026-08-19 20:50 UTC, `digdig` `19589/transcript^549`)*
    > "as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing"
    *(2026-08-19 20:51 UTC, `digdig` `19589/transcript^558`)*

- **FR-003 (Single-server streaming `PUT /upload` with progress and cancellation)**: `fava.blossom_upload(server, source)` MUST upload a blob to one target Blossom server (supporting in-memory bytes, disk files streamed without buffering in RAM, and pre-hashed async readers), invoke progress callbacks as chunks stream, honor cancellation via `CancellationToken`, and return a `BlobDescriptor` whose URL can be placed in Nostr events.
  - Verbatim quotes:
    > "it would be better if NMP ships something more idiomatic for blossom uploads -- don't you think?"
    *(2026-06-03 22:20 UTC, `digdig` `9256/transcript^3`, `docs/specs/blossom.md` L12)*
    > "I imagine using something like nip29.publish(articleEvent) or const photo = Nip68.buildPhoto(); const blossom = Blossom.upload('./file.png'); photo.url = blossom.url;  nip29.publish(photo);"
    *(2026-07-11 09:46 UTC, `digdig` `16369/transcript^606`, `docs/specs/blossom.md` L21)*
    > "2. upload to one serer for now. Fall-back automatically when download fails."
    > "6. progress callbacks / cancellation, streaming of data as it comes are desired"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`, `docs/EXPLICIT_REQUIREMENTS.md` L3361, L3365)*

- **FR-004 (Streaming `GET /<sha256>[.<ext>]` download with automatic server fallback and SHA-256 verification)**: `fava.blossom_download(target)` MUST stream chunks as they arrive, verify SHA-256 incrementally against the requested hash, and automatically fall back across deduplicated candidate servers in order: (1) `BlossomUrl`'s server (if provided), (2) explicit `.servers(...)` hints, and (3) `.author(pubkey)`'s kind `10063` media servers resolved lazily only when earlier candidates fail or none were given.
  - Verbatim quotes:
    > "1. kind 10063 + upload/get/list/delete"
    > "2. upload to one serer for now. Fall-back automatically when download fails."
    > "6. progress callbacks / cancellation, streaming of data as it comes are desired"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`, `docs/EXPLICIT_REQUIREMENTS.md` L3360–3361, L3365)*

- **FR-005 (Mid-stream / hash-mismatch reset and fail-closed integrity)**: When an active download server fails mid-stream or delivers bytes whose SHA-256 digest does not match the requested `BlobHash`, `DownloadStream` MUST fall back to the next remaining server and emit `DownloadChunk::Reset { server }` if chunks were already yielded so consumers discard partial bytes; if no server delivers valid bytes, the download MUST fail with `BlossomError::AllServersFailed` before EOF.
  - Verbatim quotes:
    > "2. upload to one serer for now. Fall-back automatically when download fails."
    > "6. progress callbacks / cancellation, streaming of data as it comes are desired"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`)*

- **FR-006 (Download progress reporting and immediate cancellation)**: `fava.blossom_download(...)` MUST report streaming progress via `on_progress` (resetting to `0` on `DownloadChunk::Reset`) and MUST stop immediately with `BlossomError::Cancelled` without trying remaining fallback servers when its `CancellationToken` is cancelled.
  - Verbatim quotes:
    > "6. progress callbacks / cancellation, streaming of data as it comes are desired"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`, `docs/EXPLICIT_REQUIREMENTS.md` L3365)*

- **FR-007 (BUD-02 `GET /list/<pubkey>` and `DELETE /<sha256>`)**: `fava.blossom_list(server, pubkey)` MUST retrieve `Vec<BlobDescriptor>` with optional `since` and `until` query parameters and `401`/`403` auth retry, and `fava.blossom_delete(server, sha256)` MUST issue an authenticated `DELETE /<sha256>` request succeeding on `2xx`.
  - Verbatim quotes:
    > "1. kind 10063 + upload/get/list/delete"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`, `docs/EXPLICIT_REQUIREMENTS.md` L3360)*

- **FR-008 (Strict protocol & crate boundaries: Blossom only, zero NIP-96, decoupled from `fava` core and `fava-napplets`)**: `fava-blossom` MUST implement only Blossom (BUD-01/02/03), MUST expose zero NIP-96 APIs, MUST keep HTTP internal using `reqwest` directly, and MUST NOT introduce Blossom dependencies or types into `fava` core or `fava-napplets`.
  - Verbatim quotes:
    > "I don't want zaps in v1, I dont want nwc in v1 -- and I don't want NIP-96 support ever (not planned, only blossom) -- you didn't mention blossom on your list -- isnt that supported? if it is, what else did you not mention"
    *(2026-06-28 10:29 UTC, `digdig` `7294/transcript^2`, `docs/specs/blossom.md` L16)*
    > "5. keep internal for now; or if theres a sensible http external crate we should use we can use that in both blossom and nip11, etc"
    *(2026-11-30 15:28 UTC, `digdig` `49293/transcript^20`, `docs/EXPLICIT_REQUIREMENTS.md` L3364)*
    > "the blossom work is being done right now btw; it will land in master when its done"
    *(2026-11-30 15:32 UTC, `digdig` `49306/transcript^31`, `docs/EXPLICIT_REQUIREMENTS.md` L3717)*

### Key Entities

- **`ServerList`**: Kind `10063` media server list wrapping `fava-nip51::List` and implementing `EventBuilderExt`, `From<&Event>`, `From<Event>`, and `Into<EventBuilder>`.
- **`ServerUrl`**: Validated `http` or `https` base URL for a Blossom server.
- **`BlobHash`**: 32-byte SHA-256 digest identifying a Blossom blob.
- **`BlossomUrl`**: Parsed `<server>/<sha256>[.<ext>]` blob URL carrying server hint, digest, and optional extension.
- **`BlobDescriptor`**: BUD-02 JSON metadata (`url`, `sha256`, `size`, optional `mime_type`, `uploaded`) returned by upload and list endpoints.
- **`AuthAction`**: Kind `24242` authorization action (`Upload`, `Get`, `List`, `Delete`).
- **`DownloadStream` / `DownloadChunk`**: Chunked, incrementally SHA-256-verified download stream yielding `Data(Bytes)` and `Reset { server }`.
- **`TransferProgress`**: Streaming byte progress (`transferred`, `total`).
- **`FavaBlossom`**: Extension trait hanging all Blossom operations off `Fava` through one public door.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-blossom` or encoded in its BDD suite:

- **NIP-96 HTTP File Storage**: Permanently excluded ("I don't want NIP-96 support ever (not planned, only blossom)", 2026-06-28 `7294/transcript^2`, `^4`).
- **Coupling `fava-blossom` into `fava` core or `fava-napplets`**: `fava` core knows no Blossom kinds or HTTP client (`docs/specs/boundaries.md`); `fava-napplets` remains read-only Option A and independent (`49306/transcript^31`).
- **Multi-server upload fan-out**: Deferred ("upload to one serer for now", 2026-11-30 `49293/transcript^20`).
- **Blob caching and offline upload queues**: App-owned ("Apps own handling how to cache. For now.", 2026-11-30 `49293/transcript^20`).
- **Server-side Blossom hosting**: Out of scope ("hosting is out of scope.", 2026-11-30 `49293/transcript^20`).
- **Extended BUDs (BUD-04 mirror, BUD-05 media optimization, BUD-06 upload preflight, BUD-07 payment required, BUD-08 `imeta`/NIP-94 generation, BUD-09 reporting)**: Excluded by 2026-11-30 answer #1 ("kind 10063 + upload/get/list/delete").
- **New internal HTTP transport crate**: Not created; `fava-blossom` reuses `reqwest` directly (matching `fava-transport-websocket` for NIP-11 per answer #5).
- **`fava-repl` Blossom commands and showcases**: Requested 2026-11-30 (`49293/transcript^58`), owned by `examples/fava-repl` rather than `fava-blossom`.
- **2026-08-19 deletion of Blossom in fava v1** (`10794/transcript^2`): Superseded by Pablo's 2026-11-30 Blossom initiation (`49293/transcript^8`, `^20`, `^23`).

---

## Flagged Implementation Gaps *(Tracked in Plan `013-blossom-cli-and-e2e-hardening`)*

The following concrete defects exist in `crates/fava-blossom/src/` today, are tracked in `specs/013-blossom-cli-and-e2e-hardening/spec.md` and `plan.md`, and are intentionally **not** asserted as passing in the current BDD suite until Plan `013` lands:

1. **Missing upload `descriptor.sha256` verification (`crates/fava-blossom/src/upload.rs:265-270`)**:
   - *Current behavior*: `UploadBuilder::send` decodes the server's `BlobDescriptor` JSON and returns `Ok(descriptor)` without checking `descriptor.sha256 == local_sha256` (unlike `DownloadStream`, which verifies SHA-256 incrementally). A broken or tampering Blossom server can respond `200 OK` with a descriptor for a different blob hash and be accepted as a successful upload.
   - *Tracked fix (`013` `FR-001`)*: Verify `descriptor.sha256 == sha256` after parsing and return `Err(BlossomError::InvalidResponse { server, message })` on mismatch (preserving the existing UniFFI flat `BlossomError` enum).
2. **Missing TCP `connect_timeout` on shared `HTTP_CLIENT` (`crates/fava-blossom/src/lib.rs:90-94`)**:
   - *Current behavior*: `HTTP_CLIENT` is constructed via `reqwest::Client::new()` with no `connect_timeout`, so sequential multi-server download fallback (`crates/fava-blossom/src/download.rs:238-266`) stalls for the OS TCP SYN timeout (~75 s on macOS/iOS) on a blackholed server before advancing to the next candidate.
   - *Tracked fix (`013` `FR-002`)*: Configure `reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build()` with no overall `.timeout(...)` so large streaming uploads and downloads are never cut short once connected.

---

## Underdefined / Agent-Chosen Details *(Not in Rust BDD)*

The following implementation details exist in `crates/fava-blossom/src/` and are covered by unit tests (`crates/fava-blossom/src/tests/`) or Swift tests, **not** by Rust BDD, because they were chosen by agents rather than explicitly specified by Pablo:

1. **Default kind `24242` expiration window (300 seconds, `docs/specs/blossom.md` A6)**: Chosen as a sensible 5-minute default; Pablo did not specify an exact duration.
2. **`ServerUrl` normalization and strictness (`docs/specs/blossom.md` A3)**: Preserving trailing-slash spelling in `as_str()` while normalizing equality/hashing, and rejecting query/fragment/whitespace/multi-separator strings.
3. **Chunk size (`64 KiB`) and `collect()` preallocation cap (`1 MiB`) (`docs/specs/blossom.md` A7, `download.rs:22`)**: Internal streaming tuning parameters.
4. **BUD-01 `X-Reason` header parsing and `BlossomError` variant structure (`docs/specs/blossom.md` A11)**: Concrete error reporting chosen for Rust and flat UniFFI projection.
5. **Swift / UniFFI projection (`docs/specs/blossom.md` A13)**: Requested by Pablo ("4. swift too", `49293/transcript^20`), verified by Swift/UniFFI test targets (`BlossomTests`, `swift_visibility`) rather than the Rust Cucumber suite.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described Rust behaviors (`FR-001` through `FR-007`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-blossom/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented edge cases, excluded NIP-96/extended-BUD behaviors, or unlanded Plan `013` fixes.
- **SC-003**: `fava-blossom` retains zero NIP-96 APIs, zero coupling into `fava` core or `fava-napplets`, and zero added Cargo dependencies (`Cargo.lock` untouched).
- **SC-004**: `cargo test -p fava-blossom --test bdd`, `rustfmt --edition 2024 --check crates/fava-blossom/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-blossom --test bdd -- -D warnings` pass cleanly, and `crates/fava-blossom/BUILD.bazel` defines `rust_test(name = "bdd", ...)` matching `without_uniffi(...)`.
