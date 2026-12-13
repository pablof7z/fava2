# fava-relay-server

Thin, Rust-only Nostr relay-serving library over `fava-primitives`, `fava-event-model`, and
`fava-event-store`. A developer composes `RelayServer` directly over any `EventCache`
(`fava-event-store-sqlite`, `fava-event-store-memory`, or a custom `StoreBackend`) with
Khatru-style write/read policies, server-side NIP-42 `AUTH`, and same-port NIP-11 HTTP metadata,
without any client-only services. Product-wide rules are in [Product](product.md); crate ownership
and dependency boundaries are in [Boundaries](boundaries.md); shared values, wire framing, and
`FilterIndex` are in [fava-primitives](primitives.md); shared storage is in
[fava-event-store](event-store.md); client-side ingestion and assembly are in
[fava-events](events.md) and [fava](fava.md).

## Requested

> I want fava2 to be possible to be used to also CREATE relays, similar to how khatru and other libraries -- perform some research and jot down notes into a $pad to we can $hash-out

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.

> let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.

> don't only research khatru, research other nostr libraries/frameworks that can be used to create relays

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.

- On 2026-12-03 (current session; exact UTC time unavailable), answering an agent's assessment of
  relay-building options, the user selected Option B: a thin Rust-only relay-serving crate
  (`fava-relay-server`) composed over `fava2`'s shared primitives and `fava-event-store`, targeting
  personal and custom programmable relays plus in-repo dogfooding in `fava2`'s E2E tests and REPL
  (replacing `nostr-rs-relay`), covering NIP-01, NIP-11, server-side NIP-42 `AUTH`, and write/read
  policy hooks. This settles the 2026-10-07 relay-building discussion (A1, [Product](product.md) A12).

> the fire and forget is fine; it's a small cornerstore -- there are no guarantees in life. that's fine that the relay answers with OK true meaning I accepted this event... whether its persisted or not.. its fine if its not fully guaranteed. Yes, perhaps adding a flush() would be useful for shutdown though.

2026-12-03, current session (exact UTC time unavailable). Answering whether `fava-event-store`'s
asynchronous fire-and-forget writes fit `fava-relay-server` and whether shutdown `flush()` is
useful (A3, [fava-event-store](event-store.md) A56).

> let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to

2026-12-03, current session (exact UTC time unavailable). *Adjacent* ([fava-event-store](event-store.md),
[fava-events](events.md)): replaced versions are hard-deleted on replacement so `fava-event-store`
serves clients and relays directly without retaining historical rows or scanning versions (A3).

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). *Adjacent* ([fava-event-store](event-store.md)):
storage reads return `Result<_, CacheError>`, so `fava-relay-server` answers read failures honestly
with `OK false "error: ..."` or `CLOSED "error: ..."` rather than treating them as an empty store
(A3, A4).

> 3. I would rather not hand roll http support; I would rather have a new depedency instead

2026-12-05, current session (exact UTC time unavailable). Answering an agent's proposal to hand-roll
HTTP/1.1 parsing with `httparse` instead of using a real HTTP server dependency (A2).

> 4. I would prefer to not have to allow/reject any filter -- if there's no reason to have that validation of whether the filter received something known or not, then just dont validate it. If there's something beyond too-eager, validate-things-just-in-case, then I'm ok if for now we can't support unknwon filters. But we'd need to revisit that because supporting unknown filters would be good.

2026-12-05, current session (exact UTC time unavailable). *Adjacent* ([fava-primitives](primitives.md)
A24): wire filter decoding ignores unknown non-`#` keys instead of rejecting them; supporting
unknown/custom filter fields is noted to revisit later (A9).

## Assumptions

- A1. **Thin Rust-only serving boundary over `fava-event-store` (2026-12-03).**
  `fava-relay-server` depends only on `fava-primitives`, `fava-event-model`, and
  `fava-event-store` (plus async/HTTP/WebSocket/serialization crates). It has zero dependencies on
  client-only crates (`fava`, `fava-events`, `fava-observations`, `fava-subscriptions`,
  `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-signer`), zero
  `rusqlite` dependency, and zero `uniffi` projection. `RelayServer::builder(store)` accepts any
  `Arc<dyn EventCache>` (`EventStore<SqliteStoreBackend>`, `EventStore<MemoryStoreBackend>`, or a
  caller's custom `StoreBackend`), sharing one storage contract with clients rather than inventing a
  second relay store trait. No client crate depends on `fava-relay-server`.

- A2. **Single-port HTTP/1.1 and WebSocket dispatch via `hyper` and `tokio-tungstenite`
  (2026-12-05).** Each accepted TCP connection is served by `hyper::server::conn::http1` (with
  `hyper_util::rt::TokioIo`, `http`, and `http-body-util`) so HTTP parsing, framing, and upgrade
  handling use a real HTTP server stack rather than hand-rolled parsing. Dispatch checks
  `Upgrade: websocket` before non-upgrade paths:
  1. `HTTP GET` (HTTP/1.1+) with `Upgrade: websocket`, `Connection: upgrade`,
     `Sec-WebSocket-Version: 13`, and `Sec-WebSocket-Key` answers `101 Switching Protocols` via
     `hyper::upgrade::on` + `derive_accept_key`, upgrades the socket to
     `tokio_tungstenite::WebSocketStream::from_raw_socket` with `max_message_size` applied, and
     starts the peer session.
  2. `HTTP OPTIONS` answers `204 No Content` with `Access-Control-Allow-Origin: *`,
     `Access-Control-Allow-Headers: *`, and `Access-Control-Allow-Methods: GET, OPTIONS`.
  3. `HTTP GET` with `Accept: application/nostr+json` serves the configured NIP-11 JSON document
     (`200 OK`, `Content-Type: application/nostr+json`, `Access-Control-Allow-Origin: *`), or
     `404 Not Found` with `Access-Control-Allow-Origin: *` when no `RelayInfo` is configured.
  4. All other HTTP requests receive `426 Upgrade Required` (`Upgrade: websocket`,
     `Connection: Upgrade`, `Access-Control-Allow-Origin: *`); malformed or oversized HTTP/1.1
     requests are rejected natively by `hyper`.

- A3. **NIP-01 `EVENT` admission, shared rules, deferred commit with fallible `on_stored`, fire-and-forget writes, and shutdown flush
  (2026-12-03, updated 2026-12-13).** Incoming `ClientMessage::Event(event)` frames follow one pipeline:
  1. Reject kind `22242` (`KIND_AUTH`) with `OK false "invalid: ..."` without storing or
     broadcasting.
  2. Verify event ID and BIP-340 signature via
     `fava_event_model::rules::verify_event(&event, VerifyTrust::Untrusted)`.
  3. Ephemeral events (`is_ephemeral(event.kind)`): evaluate `RelayPolicy::on_write(&ctx, &event)`
     outside `admission.lock()`, reject if expired (`OK false "invalid: ..."`), otherwise fan out
     to matching live subscriptions and reply `OK true ""` without writing to storage or calling
     `on_stored`.
  4. Stored events: acquire `RelayServer`'s admission mutex so check-then-commit is atomic across
     concurrent peers:
     - Evaluate `RelayPolicy::on_write(&ctx, &event)`; on `WriteDecision::Reject(reason)`, drop the
       mutex and reply `OK false reason`.
     - Evaluate the lifecycle gate (`prepare_stored_event`) without writing yet: read coordinate
       `latest`, existing regular ID (`query` by `id`), and `is_deleted` from `EventCache`;
       evaluate `fava_event_model::rules::check_lifecycle_gate`; resolve NIP-09 deletion targets
       via `fava_event_model::rules::deletion_targets` and `fava_event_store::resolve_deletions`;
       and compute replaced ID via `fava_event_model::rules::supersedes`. If the outcome is not
       `Stored`, skip `on_stored`, drop the mutex, and reply `RelayMessage::Ok` via
       `AdmissionOutcome::ok_reply()`.
     - When `Stored`, call `RelayPolicy::on_stored(&ctx, &event) -> Result<WriteEffects, String>`.
       On `Err(msg)`, skip committing the trigger `EventChange` and skip broadcasting, drop the
       mutex, and reply `OK false msg`.
     - On `Ok(effects)`, commit the trigger `EventChange` (hard-deleting `replaces` and `deletes`),
       apply any `effects.delete_ids` and resolved `effects.mark_deleted`, broadcast the trigger
       event via `SubscriptionHub`, and then verify (`VerifyTrust::Untrusted`, rejecting kind
       `22242`), admit (bypassing `on_write`), and broadcast each event in `effects.emit`.
     - Reply `OK true ""` (or `AdmissionOutcome::ok_reply()` for non-`Stored` outcomes:
       `duplicate:`, `invalid:`, `blocked:`, `error:`, or policy reason).
  5. Storage writes complete asynchronously in `EventStore`'s background writer; `RelayHandle::shutdown()`
     cancels accept and active connections, waits for all connection tasks to exit, and calls
     `EventCache::flush()` so queued writes reach the physical backend before returning.

- A4. **Gap-free `REQ` backfill-to-live handoff and bounded memory (2026-12-03).** `SubscriptionHub`
  indexes active subscriptions by `(ConnectionId, SubscriptionSlot)` inside
  `fava_primitives::FilterIndex`. On `ClientMessage::Req`:
  1. Evaluate `RelayPolicy::on_req(&ctx, &subscription_id, &filters)`; on `ReadDecision::Close`,
     close any prior subscription with that `subscription_id` on this connection and reply
     `CLOSED`.
  2. Register the new subscription in `Backfilling` phase before querying storage (atomically
     replacing any prior subscription with the same `subscription_id` on this connection).
  3. Query `EventCache::query` only for filters with `limit != Some(0)` (omitted per-filter limits
     default to `EventStore::DEFAULT_QUERY_LIMIT = 500`; skip storage when all filters have
     `limit == Some(0)`; return `CLOSED "error: ..."` on `Err(CacheError)`).
  4. Filter historical results with `RelayPolicy::can_read_event`, track backfilled `EventId`s in a
     temporary `HashSet<EventId>`, emit historical `EVENT`s, and send `EOSE`.
  5. Atomically drain live arrivals staged during backfill (skipping IDs already emitted during
     backfill and re-checking `can_read_event`), transition to `Live`, and drop the temporary
     `HashSet<EventId>`. Post-`EOSE` subscriptions retain zero delivered event IDs (regular or
     ephemeral), keeping memory bounded to active subscriptions across long-lived streams.
  6. Staging is capped at `DEFAULT_MAX_BACKFILL_STAGED = 256` live arrivals per backfilling
     subscription; overflow removes the subscription and sends
     `CLOSED "error: backfill staging limit exceeded"` rather than silently dropping events.
  7. Malformed JSON, unknown commands, binary WebSocket frames, or malformed filters do not crash
     the connection: bad `REQ` filters return `CLOSED` with `"invalid: ..."` when a non-empty
     subscription ID can be extracted, and other malformed frames return `NOTICE`.

- A5. **Slow-peer isolation and frame limits (2026-12-03).** Each peer connection runs split reader
  and writer tasks connected by a bounded `mpsc::channel` (`DEFAULT_PEER_QUEUE_CAPACITY = 256`,
  configurable via `RelayServerBuilder::peer_queue_capacity`, clamped to at least 1). Live fan-out
  uses non-blocking `try_send`: if a peer's outbound channel is full, the hub cancels that
  connection's disconnect token and unregisters all of its subscriptions immediately, so a stalled
  peer never stalls event ingestion, storage writes, or live delivery to healthy peers. WebSocket
  frame/message size defaults to `DEFAULT_MAX_MESSAGE_SIZE = 512 KiB` (configurable via
  `RelayServerBuilder::max_message_size`).

- A6. **Khatru-style programmable policies and protocol-agnostic write effects (2026-12-03, updated
  2026-12-13).** `RelayPolicy` provides five async/sync hooks with allow-all / no-op defaults:
  - `async fn on_write(&self, ctx: &ConnectionContext, event: &Event) -> WriteDecision`
  - `async fn on_stored(&self, ctx: &ConnectionContext, event: &Event) -> Result<WriteEffects, String>`
    (default `Ok(WriteEffects::default())`), where `WriteEffects { emit, delete_ids, mark_deleted }`
    lets stateful policies (such as `fava-relay-nip29`) emit relay-signed events and delete/tombstone
    targets without leaking protocol awareness into `fava-relay-server`
  - `async fn on_req(&self, ctx: &ConnectionContext, subscription_id: &str, filters: &[FilterSnapshot]) -> ReadDecision`
  - `fn can_read_event(&self, ctx: &ConnectionContext, event: &Event) -> bool`
  - `fn supported_nips(&self) -> &[u16]` (default `&[]`)

  `ConnectionContext` snapshots `{ id: ConnectionId, peer_addr: SocketAddr, challenge: Option<String>, authenticated_pubkeys: BTreeSet<PublicKey> }`.
  If `can_read_event` hides rows from a limited historical query, returning fewer than `limit`
  events is accepted rather than adding SQLite cursor-pagination machinery.

- A7. **Server-side NIP-42 `AUTH` (2026-12-03).** When `RelayServerBuilder::auth(AuthConfig)` is
  configured:
  - Each upgraded WebSocket connection generates a unique 32-byte lowercase hex challenge via
    `getrandom` and queues `["AUTH", challenge]` as its first outbound frame.
  - `ClientMessage::Auth(event)` validates: (1) full event ID and BIP-340 signature via
    `verify_event(&event, VerifyTrust::Untrusted)`, (2) `event.kind == KIND_AUTH` (`22242`),
    (3) a `challenge` tag matching the connection's issued challenge, (4) a `relay` tag parsing to
    the canonical `AuthConfig::relay_url` (defaulting to `ws://<bound_local_addr>`), and
    (5) `event.created_at` within `AuthConfig::freshness_window` (default `DEFAULT_AUTH_FRESHNESS_WINDOW = 600 s`).
  - Valid `AUTH` inserts `event.pubkey` into the connection's `authenticated_pubkeys` set (multiple
    pubkeys per connection are supported) and replies `OK true ""`. Invalid `AUTH` (or `AUTH` when
    disabled) replies `OK false "invalid: ..."` without modifying `authenticated_pubkeys`.
  - Kind `22242` events are never persisted to `EventCache` and never broadcast to any subscription.

- A8. **NIP-11 relay metadata (2026-12-03, updated 2026-12-13).** `RelayInfo` carries `name`,
  `description`, `pubkey`, `contact`, `supported_nips`, `software`, `version`, `limitation`, and
  flattened `extra` fields. `RelayInfo::default()` populates `supported_nips = [1, 9, 11, 40]`.
  `RelayServerBuilder::build()` fills `[1, 9, 11, 40]` if `supported_nips` is empty, appends `42`
  when `AuthConfig` is configured, extends with `self.policy.supported_nips()`, sorts, and
  deduplicates.

- A9. **Open to revisit: unknown/custom filter fields (2026-12-05).** Per the user's 2026-12-05
  ruling, `FilterSnapshot::Deserialize` ignores unknown non-`#` filter keys (such as `"search"` or
  custom extension fields) rather than rejecting them ([fava-primitives](primitives.md) A24).
  Preserving and exposing unknown/custom filter fields on `FilterSnapshot` so relays and policies
  can inspect or execute custom filter extensions is noted to revisit later.

- A10. **Scope, dogfooding, and exclusions (2026-12-03).** `fixtures/local-relay`
  (`fava-local-relay`, Bazel `//:local-relay`) is a minimal CLI wrapper over `fava-relay-server` +
  `fava-event-store-sqlite` / `fava-event-store-memory` that runs `fava2`'s E2E suites and REPL
  workflows, retiring `nostr-rs-relay` and `@protobuf` ([Verification](verification.md) A5).
  Excluded from v1: multi-tenant public-relay operations (rate-limiting/DoS engines, IP/pubkey ban
  frameworks, clustering, config-driven operator daemons, NIP-86 management API, NIP-77 negentropy
  sync), NIP-45 `COUNT`, NIP-50 full-text search, Swift/UniFFI bindings, `fava-repl` relay CLI
  commands, and Linux Bazel server triples.

## Design

`fava-relay-server` turns any `fava-event-store` `EventCache` into a single-port HTTP + WebSocket
Nostr relay without pulling in any client crate or database engine (A1, A2).

```rust
use std::sync::Arc;

use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_relay_server::{AuthConfig, RelayInfo, RelayServer};

let store = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
let info = RelayInfo {
    name: Some("my-personal-relay".into()),
    ..Default::default()
};

let handle = RelayServer::builder(store)
    .info(info)
    .auth(AuthConfig::default())
    .build()
    .bind("127.0.0.1:0")
    .await?;

let url = handle.url();
handle.shutdown().await;
```

### HTTP, WebSocket, and NIP-11

`RelayServer::bind` or `RelayServer::serve` spawns an accept loop on Tokio and serves each TCP
connection through `hyper` HTTP/1.1 with upgrade support (A2). Requests carrying
`Upgrade: websocket` take precedence over NIP-11 headers and upgrade into a `tokio-tungstenite`
`WebSocketStream` enforcing `max_message_size` (A2, A5). Non-upgrade `OPTIONS` requests answer with
CORS preflight headers (`204`), `GET` requests with `Accept: application/nostr+json` return the
pre-serialized `RelayInfo` document (`200`) or `404` if unconfigured, and other HTTP requests
receive `426 Upgrade Required` (A2, A8).

### Peer sessions, admission, and policies

Each WebSocket peer runs a reader loop and a dedicated writer task connected by a bounded outbound
channel (`peer_queue_capacity`, default `256`) (A5). When `AuthConfig` is enabled, the connection
immediately queues a unique 32-byte hex `["AUTH", challenge]` frame and validates incoming `AUTH`
messages against kind `22242`, challenge, canonical relay URL, and freshness window, recording all
verified pubkeys in `ConnectionContext::authenticated_pubkeys` while never storing or broadcasting
kind `22242` (A7).

`EVENT` frames decode through `fava-primitives::wire`, reject kind `22242`, verify ID and signature
unconditionally (`VerifyTrust::Untrusted`), handle ephemeral events in memory after `on_write`, and
serialize stored `on_write`, lifecycle preparation (`prepare_stored_event` via
`fava-event-model::rules` and `fava-event-store::resolve_deletions`), fallible `on_stored`
(`Result<WriteEffects, String>`), deferred commit (`EventCache::write` for the trigger event plus
any `delete_ids`/`mark_deleted`), trigger broadcast, and `effects.emit` admission/broadcast under
one server-wide mutex (A3, A6).
Accepted events fan out non-blockingly through `SubscriptionHub`'s `fava-primitives::FilterIndex`;
stalled peers whose outbound channel fills are cancelled and unregistered without stalling healthy
peers (A5).

`REQ` frames evaluate `RelayPolicy::on_req`, register a `(ConnectionId, SubscriptionSlot)` in
`Backfilling` phase before querying `EventCache::query` (skipping storage for `limit: 0` filters
and answering `CLOSED "error: ..."` on `Err(CacheError)`), filter historical rows through
`RelayPolicy::can_read_event`, emit `EOSE`, drain staged arrivals deduplicated against the
temporary backfill ID set, drop that set, and enter `Live` with zero post-`EOSE` event ID
retention (A4, A6). `CLOSE` and disconnects remove subscriptions immediately, and
`RelayHandle::shutdown()` closes active connections and calls `EventCache::flush()` so queued
background writes persist before exit (A3, A4).
