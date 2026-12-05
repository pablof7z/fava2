# Phase 0 Research: Composable Relay Building

**Feature**: `017-relay-building` | **Date**: 2026-12-03 (updated 2026-12-05) | **Spec**: [spec.md](spec.md)

Every technical decision below resolves the architectural boundaries for `specs/017-relay-building` after reconciling the owner's 2026-12-03 simplification rulings (unify clients and relays on `fava-event-store`, hard-delete replaced rows, surface `Result` on storage reads and one-shot queries while keeping live subscriptions infallible, and delete unnecessary machinery) and 2026-12-05 rulings (ignore unknown non-`#` filter keys during `FilterSnapshot` deserialization; use a real HTTP server dependency instead of hand-rolling HTTP parsing).

---

## 1. Crate Boundary & Name for the Thin Relay-Serving Layer

- **Decision**: Add a new Rust-only crate `fava-relay-server` at `crates/fava-relay-server/` (Rust crate name `fava_relay_server`, no `uniffi` feature).
- **Rationale**:
  - Follows the repo's flat `crates/fava-<concept>/` naming convention and pairs cleanly with `fava-relay` (outbound client connection) and `fava-relay-pools` (outbound account-aware pools).
  - Isolates incoming TCP/HTTP/WebSocket listening, per-connection session state, slow-peer isolation, server-side NIP-42 `AUTH`, NIP-11 HTTP responses, and write/read policy hooks inside one dedicated owner without leaking server machinery into client crates.
  - Dependency graph of `fava-relay-server` stays minimal: `fava-primitives`, `fava-event-model`, `fava-event-store`, `tokio`, `tokio-util`, `tokio-tungstenite`, `hyper` (`server`, `http1`), `hyper-util` (`tokio`), `http`, `http-body-util`, `futures-util`, `bytes`, `getrandom`, `serde`, `serde_json`, `async-trait`. Zero dependencies on `fava`, `fava-publications`, `fava-subscriptions`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-signer`, `fava-observations`, `reqwest`, or `rusqlite`.
- **Alternatives considered**:
  - *Adding server functionality inside `fava-relay`*: Rejected because `fava-relay` is transport-agnostic on the client side and depends on `fava-signer`, `fava-event-builder`, `fava-nip19`, and `fava-live`.

---

## 2. Bidirectional NIP-01 Wire Framing & `FilterSnapshot` Deserialization

- **Decision**:
  - Implement custom `Deserialize` for `FilterSnapshot` in `fava-primitives` (`crates/fava-primitives/src/filter.rs`): supports `ids`, `authors`, `kinds`, `since`, `until`, `limit` (including `0`), and `#<letter>` generic tags via `SingleLetterTag::from_str`; preserves empty arrays as `Some(BTreeSet::new())`; ignores unknown non-`#` keys (such as `"search"` or custom extension fields, matching `Event::Deserialize`), per the owner's 2026-12-05 ruling (supporting unknown/custom filter fields in `FilterSnapshot` can be revisited later); still rejects duplicate keys, malformed `#` keys, `null` optional fields, and negative integers.
  - Move NIP-01 wire framing (`ClientMessage`, `RelayMessage`, `WireError`, bidirectional `encode_client_message`, `decode_client_message`, `encode_relay_message`, `decode_relay_message`) into **`fava-primitives::wire`** (enabling `serde_json` `features = ["raw_value"]` in `crates/fava-primitives/Cargo.toml`).
  - Have `fava-relay` re-export `ClientMessage`, `RelayMessage`, `WireError` and delegate `encode`/`decode` directly to `fava-primitives::wire`.
  - Preserve existing `crates/fava-relay/src/wire.rs` shapes (`Event` unboxed and `RelayMessage::Ok.event_id`) to avoid ~400 unrelated call-site rewrites, changing only `RelayMessage::Ok.message` from `Option<String>` to `String` (clean break per Constitution Principle V).
  - Require `REQ` decoding to contain at least one filter (`len >= 3`) and a non-empty `subscription_id`.
- **Rationale**: `crates/fava-relay/src/wire.rs` depends only on `fava-primitives` + `serde_json`. Moving it to `fava-primitives::wire` avoids a micro-crate (`fava-wire`), decouples `fava-relay-server` from `fava-relay`, and gives clients and relays one authoritative wire codec.

---

## 3. Unified Storage (`fava-event-store`), Hard-Deleted Replacements & Lightweight V1 Rollback

- **Decision**:
  - **No `RelayStore` trait, no `MemoryRelayStore`, and no second SQLite store.** `fava-relay-server` takes `Arc<dyn EventCache>` directly (constructed from `EventStore::new(SqliteStoreBackend::open(...)?)`, `EventStore::new(MemoryStoreBackend::unbounded())`, or any custom `StoreBackend`).
  - **Hard-delete replaced rows everywhere**:
    - `SqliteStoreBackend::write`, `MemoryStoreBackend::write`, and `EventStore`'s `Pending` overlay hard-delete every ID in `change.replaces` (in addition to `change.deletes`).
    - Neither `fava-events` nor `fava-relay-server` writes `superseded` older arrivals to storage.
    - **Machinery deleted**: Delete `EventCache::versions` completely (zero callers left), delete `restored: Option<&EventWithRelays>` from `EventCache::stop` and `StoreBackend::stop`, update `Write::record_ids()` and `EventStore::write` to include `change.replaces`, and remove replaced-version post-filtering from `EventStore::query` while keeping `deleted_before` cutoff checks.
    - **Shared deletion resolution**: Provide one helper `resolve_deletions(cache: &dyn EventCache, targets: &[DeletionTarget]) -> Result<Vec<EventId>, CacheError>` in `fava-event-store`, reused by both `fava-events` and `fava-relay-server` so `EventCache` deletion-target resolution is never duplicated.
  - **Lightweight in-memory V1 rollback inside `fava-events::Worker` (~25 lines)**:
    - Keep one private `displaced: HashMap<Coordinate, EventWithRelays>` inside `fava-events::Worker`.
    - When an unconfirmed local draft V2 (`relays.is_empty()`) replaces a confirmed V1 (`!relays.is_empty()`), stash `(coordinate -> V1)` before `cache.write` hard-deletes V1.
    - Drop `displaced.remove(&coordinate)` the instant any relay confirms V2 (via `OK` or `REQ` echo) or a confirmed V3 supersedes it. If unconfirmed V3 supersedes unconfirmed V2, keep the confirmed V1.
    - On `Worker::stop(V2.id)`: call `cache.stop(&event, &unmark)` (deletes V2, clears coordinate), pop `displaced.remove(&coordinate)` (filtering expiry/deletion), re-insert V1 via ordinary `cache.write`, and emit one `EventChange { event: Some(V1), deletes: vec![V2.id], .. }` to `fava-observations`. Degrades cleanly across process restart (next relay fetch restores V1).
  - **Backend-side expiration filtering before `LIMIT`**:
    - Add nullable `expires_at BLOB` column (8-byte big-endian `u64`, matching `values::timestamp` used by `created_at`, `latest_at`, and `deleted_before`) to `events` in `fava-event-store-sqlite` (clean version-1 schema update coordinated with `specs/010`, zero migrations per Constitution V) and filter `AND (expires_at IS NULL OR expires_at >= ?)` in `records::query`.
    - Filter expired records before `truncate(limit)` in `MemoryStoreBackend::read`.
  - **`EventStore::flush()` for graceful shutdown**:
    - Add `Write::Flush(mpsc::SyncSender<()>)` barrier and `EventCache::flush(&self)` / `EventStore::flush(&self)` so `RelayHandle::shutdown` drains queued SQLite writes cleanly before exit.
  - **Unbounded mode on `fava-event-store-memory`**:
    - Add `MemoryStoreBackend::unbounded()` (backed by `lru::LruCache::unbounded()`, already provided by `lru 0.19.0`) so in-memory relays and tests never silently evict events or deletion markers.
  - **Surface `Result` on storage reads & one-shot queries; keep live subscriptions infallible**:
    - Introduce `CacheError` in `fava-event-store` (analogous to `fava_publications::StoreFailure`).
    - Change `EventCache::{query, latest, is_deleted, count}` to return `Result<_, CacheError>` (matching `StoreBackend`, which already returns `Result`).
    - Propagate `Result<Vec<...>, CacheError>` through one-shot queries (`FavaEvents::query`, `FavaObservations::query`, `QueryBuilder::get`). Update the 5 non-test Rust call sites (`fava-observations`, `fava`, `fava-blossom`, `examples/fava-repl`); zero Swift/UniFFI impact (`Fava::query` is not exported to Swift).
    - Keep `FavaObservations::observe` and `Fava::subscribe` / `SubscribeBuilder::start` **infallible** (graceful empty-backfill degradation on cache read failure) so online relay streaming, background refilters, `fava-feed`, and SwiftUI `@Live`/`@Held` stay clean.
    - Fix `fava-events` worker read checks so `Err(CacheError)` is handled cleanly: `Worker::accept` drops the event and returns `None` without writing/emitting, `Worker::stop` aborts without deleting/emitting, and `Worker::intended` skips emitting. Re-export `CacheError` from `fava`; `fava-blossom::resolve_author_servers` falls through to live relay subscription on `Err(CacheError)` and `AcceptUserRelays::decide` maps `Err(CacheError)` to `None`.
  - **Simplicity-first omissions (intentionally avoided machinery)**:
    - No `before: Option<(Timestamp, EventId)>` cursor-pagination layer on `StoreBackend::read` and no adding `id` into every secondary SQLite index. Hard-deleting replaced rows + filtering `expires_at` in SQL already solves ordinary `limit` slot loss; if a per-connection `can_read_event` policy hides rows from a limited query, returning fewer than `limit` (or narrowing filters in `on_req`) is accepted per the owner's simplicity guidance, keeping `StoreBackend::read` clean and avoiding index conflicts with `specs/010`.
- **Rationale**: Eliminates an entire parallel storage trait, a second SQLite implementation, `EventCache::versions`, and `stop`'s `restored` parameter — net simpler for both clients and relays while delivering genuine single-store composability.
- **Alternatives considered**:
  - *Separate `RelayStore` trait + second SQLite implementation in `fixtures/local-relay`*: Rejected once the owner confirmed fire-and-forget writes + `flush()`, hard-deleting replaced rows, and `Result` on `EventCache` reads — keeping two SQLite Nostr stores in one workspace would duplicate schema and filter-to-SQL code for no benefit.

---

## 4. Single-Owner Event Rules & Explicit Verification Trust

- **Decision**:
  - Centralize pure, synchronous Nostr event lifecycle rules in **`fava-event-model::rules`** (which already owns `EventRank`, `CoordinateState`, `DeletionTarget`, `expired`, and depends only on `fava-primitives`):
    - `VerifyTrust::{Untrusted, TrustedLocal}` + `verify_event(event, trust) -> Result<(), VerifyError>`.
    - `deletion_targets(event) -> Vec<DeletionTarget>` incorporating `specs/010`'s replaceable `a`-tag identifier normalization, regular/ephemeral `a`-tag filtering, and deduplication.
    - `supersedes(incoming, existing)` and `check_lifecycle_gate(event, now, id_deleted, coord_state)`.
    - `AdmissionOutcome` enum (`Stored`, `Duplicate`, `Ephemeral`, `Superseded`, `Invalid(VerifyError)`, `Deleted`, `Expired`, `Rejected(String)`, `StorageError(String)`) with `ok_reply() -> (bool, String)` formatting standard NIP-01 prefixes.
  - Update **`fava-events`**:
    - Remove the implicit `arrival.relays.is_empty()` verification bypass: `FavaEvents::accept` always verifies (`VerifyTrust::Untrusted`); trusted local app drafts from `fava-publications`/`fava` explicitly use `FavaEvents::local_event_callback(&self) -> EventCallback` (and `FavaEvents::accept_local`), leaving `EventInput` untouched.
    - Delegate verification, expiry, rank comparison, and `deletion_targets` to `fava-event-model::rules`, and `resolve_deletions` to `fava-event-store`.
    - Do **not** add unused `accept_with_outcome` to `fava-events` (no caller needs it; `fava-relay-server` runs `fava-event-model::rules` directly against `EventCache` behind its serialized admission gate so write policies run before storage/broadcast).
- **Rationale**: One authoritative Nostr rule implementation shared by `fava-events` and `fava-relay-server`, zero speculative surface on `fava-events`.

---

## 5. Shared Inverted Filter Index (`FilterIndex`) & Bounded Relay Subscription Delivery

- **Decision**:
  - Extract pure `Anchor` + inverted `Index` from `crates/fava-observations/src/routing.rs` into **`fava-primitives::filter_index::FilterIndex<K>`**, incorporating **`specs/009`'s `filter.matches_nothing()` fix**.
  - Have `fava-observations::Routing` delegate its per-scope inverted index to `fava_primitives::FilterIndex`.
  - In `fava-relay-server`, `SubscriptionHub` wraps `FilterIndex<(ConnectionId, SubscriptionSlot)>`:
    - **Gap-free register-before-backfill, zero post-`EOSE` ID retention**: Register `(conn_id, slot)` in `FilterIndex` (`Backfilling`) before querying `EventCache`. Stage concurrent matching live arrivals in a small bounded queue; track backfilled IDs in a local temporary `HashSet<EventId>`; send backfill + `EOSE`; drain non-duplicate staged events; **drop the temporary `HashSet<EventId>`**. Zero per-event ID retention after `EOSE` (regular or ephemeral).
    - **Slow-peer isolation**: Bounded per-connection outbound `mpsc::channel<RelayMessage>` (default `256` frames) drained by a dedicated WebSocket writer task. Fan-out uses non-blocking `try_send`; a full queue disconnects the stalled peer cleanly without blocking ingestion or healthy peers.
- **Rationale**: Reuses `fava-observations`'s fast anchor index with zero dependency from `fava-relay-server` onto `fava-observations`, `fava-events`, `fava-live`, or `lru`.

---

## 6. Single-Port HTTP (NIP-11) + WebSocket Upgrade via `hyper` + `tokio-tungstenite`

- **Decision**:
  - Use a real HTTP/1.1 server built from crates already present in `Cargo.lock` (transitively via `reqwest 0.13.5` and `fava-transport-websocket`):
    - `hyper = { version = "1.12.0", features = ["server", "http1"] }`
    - `hyper-util = { version = "0.1.21", features = ["tokio"] }`
    - `http = "1.5.0"`
    - `http-body-util = "0.1.5"`
    - Existing workspace `tokio-tungstenite = "0.30.0"`
  - Accept TCP connections on `tokio::net::TcpListener`, wrap each stream in `hyper_util::rt::TokioIo::new(stream)`, and serve with `hyper::server::conn::http1::Builder::new().serve_connection(io, service_fn(...)).with_upgrades()`:
    - `GET` (HTTP/1.1+) with `Upgrade: websocket`, `Connection: upgrade`, `Sec-WebSocket-Version: 13`, and `Sec-WebSocket-Key` -> derive `Sec-WebSocket-Accept` via `tokio_tungstenite::tungstenite::handshake::derive_accept_key`, reply `101 Switching Protocols`, and spawn the relay session on `hyper::upgrade::on(&mut req).await` wrapped with `tokio_tungstenite::WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, Some(ws_config))` (the exact pattern in `tokio-tungstenite 0.30.0`'s `examples/server-custom-accept.rs`).
    - `GET` with `Accept` containing `application/nostr+json` -> `200 OK` + `Content-Type: application/nostr+json` + `Access-Control-Allow-Origin: *` + NIP-11 JSON body via `http_body_util::Full<bytes::Bytes>` (or `404 Not Found` if unconfigured).
    - `OPTIONS` -> `204 No Content` with CORS preflight headers.
    - Other requests -> `426 Upgrade Required`; malformed or oversized HTTP/1.1 requests are rejected natively by `hyper` (`400 Bad Request` / `431 Request Header Fields Too Large`).
- **Rationale**:
  - Directly honors the owner's 2026-12-05 ruling (`"I would rather not hand roll http support; I would rather have a new depedency instead"`).
  - Reuses the exact `hyper 1.12.0`, `hyper-util 0.1.21`, `http 1.5.0`, `http-body-util 0.1.5`, and `tokio-tungstenite 0.30.0` versions already locked in `Cargo.lock`, adding only one tiny zero-dependency crate (`httpdate 1.0.3`, required by `hyper`'s `server` feature) to `Cargo.lock` and `MODULE.bazel.lock`. Zero `MODULE.bazel` changes are required because `rules_rust`'s `crate.from_cargo` consumes `Cargo.toml` + `Cargo.lock` directly.
- **Alternatives considered**:
  - *`axum` (`0.8.9` with `ws`)*: Rejected because `axum 0.8.9`'s `ws` feature depends on `tokio-tungstenite 0.29.0`, `base64 0.22.1`, and `sha1 0.10`, duplicating `tokio-tungstenite 0.30.0`, `tungstenite 0.30.0`, `base64 0.23.1`, and `sha1 0.11.0` already in `Cargo.lock`, while pulling in `axum`, `axum-core`, `matchit`, and `mime` for routing and extractor machinery that a single-endpoint Nostr relay does not use.
  - *Hand-rolled HTTP head reader (`httparse` + `PrefixedStream`)*: Rejected by the owner on 2026-12-05 in favor of a real HTTP server dependency.

---

## 7. Server-Side NIP-42 `AUTH` Verification

- **Decision**: Generate 32-byte hex challenges via `getrandom` (already in `[workspace.dependencies]`). On `["AUTH", event]`, verify via `fava_event_model::rules::verify_event(..., Untrusted)`, require `kind == KIND_AUTH` (`22242`), matching `challenge` tag, normalized `RelayUrl` match on `relay` tag (defaulting to `ws://<bound_local_addr>` when no explicit public URL is configured), and `|created_at - now| <= freshness_window` (default ±600s). Bind verified pubkey to the connection's `authenticated_pubkeys` set and reply `OK true ""`. Never persist or broadcast kind `22242` under `AUTH` or `EVENT`.

---

## 8. Minimal In-Repo Local Relay Binary & Retiring `nostr-rs-relay`

- **Decision**:
  - Add a tiny workspace binary crate `fixtures/local-relay/` (`fava-local-relay`, ~100 lines, **zero** custom SQLite code!): simply parses CLI flags (`--listen`, `--dir`, `--name`, `--auth`), opens `EventStore::new(SqliteStoreBackend::open(...)?)` (or `MemoryStoreBackend::unbounded()` when `--dir` is omitted), starts `RelayServer`, writes `BOUND:<addr>\n` to `FAVA_E2E_READY_FIFO`, and calls `handle.shutdown().await` (which calls `store.flush()`) on `SIGINT`/`SIGTERM`.
  - Replace `//:nostr-rs-relay` with `//:local-relay` across `BUILD.bazel`, `fixtures/e2e-support/`, `examples/fava-repl/`, and `fixtures/swift-fava/README.md`, simplify `run-local-relay.sh` (dropping `config.toml` generation), and delete `fixtures/nostr-rs-relay/`, `nostr-rs-relay-post-bind.patch`, `@nostr_rs_relay_crates`, and `bazel_dep(name = "protobuf", version = "36.2")` from `MODULE.bazel`.
  - Keep specialized wire-fault scripts (`run-post-handshake-close.py`, `run-failure-endpoint.py`, `run-scripted-relay.py`, `run-publication-relay.py`, `run-auth-relay.py`) untouched.

---

## 9. Coordination with `specs/009`, `specs/010`, and `docs/specs/`

- **`specs/009`**: `FilterIndex` carries `009`'s `filter.matches_nothing()` fix in `fava-observations::routing`.
- **`specs/010`**: `fava-event-model::rules::deletion_targets` carries `010`'s replaceable `a`-tag normalization; `fava-event-store-sqlite`'s `expires_at` column and hard-deleting `replaces` layer cleanly on top of `010`'s clean version-1 SQLite schema without adding `id` to every secondary index.
- **Governance (`docs/`)**: Record all 2026-12-03 and 2026-12-05 rulings in `docs/EXPLICIT_REQUIREMENTS.md`; resolve assumption A12 in `docs/specs/product.md` and `docs/specs/boundaries.md`; resolve A14 in `docs/specs/fava.md`; add `docs/specs/relay-server.md`; update `docs/specs/event-store.md`, `docs/specs/events.md`, `docs/specs/observations.md`, `docs/specs/primitives.md`, `docs/specs/relays.md`, and `docs/specs/verification.md`.
