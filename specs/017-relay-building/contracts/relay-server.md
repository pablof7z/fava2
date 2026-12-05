# Contract: Thin Relay-Serving Crate (`fava-relay-server`)

**Feature**: `017-relay-building` | **Date**: 2026-12-03 (updated 2026-12-05)

Defines the public Rust API and wire/HTTP protocol contract for the new `fava-relay-server` crate (`crates/fava-relay-server/`, Rust-only, no `uniffi`).

`fava-relay-server` composes directly over `fava-event-store`'s `EventCache` (e.g., `EventStore::new(SqliteStoreBackend::open(...)?)`, `EventStore::new(MemoryStoreBackend::unbounded())`, or any custom `StoreBackend`) — zero duplicate storage traits and zero `rusqlite` dependency.

---

## 1. Caller-Supplied Policies (`RelayPolicy`) & Connection Context

```rust
pub type ConnectionId = u64;

#[derive(Debug, Clone)]
pub struct ConnectionContext {
    pub id: ConnectionId,
    pub peer_addr: SocketAddr,
    pub challenge: Option<String>,
    pub authenticated_pubkeys: BTreeSet<PublicKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteDecision {
    Accept,
    /// Machine-readable NIP-01 reason prefix (e.g., "blocked: ...", "auth-required: ...", "restricted: ...").
    Reject(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadDecision {
    Allow,
    /// Sent as `CLOSED` reason (e.g., "auth-required: ...", "restricted: ...").
    Close(String),
}

#[async_trait::async_trait]
pub trait RelayPolicy: Send + Sync + 'static {
    /// Called after signature verification and kind-22242 exclusion, before storage/broadcast.
    async fn on_write(&self, ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        WriteDecision::Accept
    }

    /// Called when a peer opens or replaces a `REQ` subscription, before backfill.
    async fn on_req(
        &self,
        ctx: &ConnectionContext,
        subscription_id: &str,
        filters: &[FilterSnapshot],
    ) -> ReadDecision {
        ReadDecision::Allow
    }

    /// Called for each candidate event during historical backfill and live delivery.
    /// Returning `false` omits the event for this connection without leaking it.
    fn can_read_event(&self, ctx: &ConnectionContext, event: &Event) -> bool {
        true
    }
}
```

---

## 2. NIP-11 Metadata (`RelayInfo`) & NIP-42 Server Auth (`AuthConfig`)

```rust
#[derive(Debug, Clone, Serialize)]
pub struct RelayInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pubkey: Option<PublicKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    pub supported_nips: Vec<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limitation: Option<serde_json::Value>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Manual `Default`: sets `supported_nips: vec![1, 9, 11, 40]`, all optional fields `None`, `extra` empty.
/// `RelayServerBuilder::build()` fills `[1, 9, 11, 40]` if `supported_nips` is empty and appends `42`
/// (deduplicated and sorted) whenever `AuthConfig` is configured.
impl Default for RelayInfo { /* ... */ }

#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// Canonical relay URL validated against kind 22242 `relay` tag.
    /// When `None`, defaults to `ws://<bound_local_addr>`.
    pub relay_url: Option<RelayUrl>,
    /// Allowed clock skew around current time (default: 600s / ±10 min).
    pub freshness_window: Duration,
}

impl Default for AuthConfig { /* relay_url: None, freshness_window: 600s */ }
```

---

## 3. `RelayServer` Builder & Lifecycle

```rust
pub struct RelayServerBuilder { /* ... */ }
pub struct RelayServer { /* ... */ }
pub struct RelayHandle { /* ... */ }

impl RelayServer {
    /// Accepts any `fava-event-store` `EventCache` (e.g., `EventStore<SqliteStoreBackend>`,
    /// `EventStore<MemoryStoreBackend>`, or a custom `StoreBackend`).
    pub fn builder(store: Arc<dyn EventCache>) -> RelayServerBuilder;
}

impl RelayServerBuilder {
    pub fn policy(self, policy: impl RelayPolicy) -> Self;
    pub fn info(self, info: RelayInfo) -> Self;
    pub fn auth(self, config: AuthConfig) -> Self;
    /// Bounded outbound message queue per peer connection for slow-peer isolation (default: 256).
    pub fn peer_queue_capacity(self, capacity: usize) -> Self;
    /// Maximum WebSocket message size passed to `tokio-tungstenite` (default: 512 KiB).
    pub fn max_message_size(self, bytes: usize) -> Self;
    pub fn build(self) -> RelayServer;
}

impl RelayServer {
    /// Bind to `addr` (supports `127.0.0.1:0` for ephemeral test ports) and start serving.
    pub async fn bind(self, addr: impl tokio::net::ToSocketAddrs) -> std::io::Result<RelayHandle>;

    /// Serve over an already-bound `TcpListener`. Must be called inside a Tokio runtime.
    pub fn serve(self, listener: tokio::net::TcpListener) -> std::io::Result<RelayHandle>;
}

impl RelayHandle {
    pub fn local_addr(&self) -> SocketAddr;
    pub fn url(&self) -> RelayUrl;
    /// Closes active connections, waits for session tasks, and calls `store.flush()`.
    pub async fn shutdown(self);
}
```

---

## 4. Wire & HTTP Behavioral Contract

HTTP/1.1 framing, header parsing, responses, and connection upgrades are handled by `hyper` (`server`, `http1`) + `hyper-util` (`TokioIo`) + `http` + `http-body-util`, handing upgraded streams to `tokio_tungstenite::WebSocketStream::from_raw_socket` (with `derive_accept_key` and configured `max_message_size`).

HTTP dispatch precedence: **WebSocket `Upgrade: websocket` is checked before NIP-11 `Accept: application/nostr+json`**.

| Incoming Request | Relay Response / Behavior |
| --- | --- |
| `HTTP GET` (HTTP/1.1+) with `Upgrade: websocket`, `Connection: upgrade`, `Sec-WebSocket-Version: 13`, and `Sec-WebSocket-Key` | RFC 6455 `101 Switching Protocols` via `hyper::upgrade::on` -> `WebSocketStream::from_raw_socket`; starts session; sends `["AUTH", challenge]` when `AuthConfig` is configured |
| `HTTP GET` with `Accept: application/nostr+json` | `200 OK`, `Content-Type: application/nostr+json`, `Access-Control-Allow-Origin: *`, NIP-11 JSON body (or `404 Not Found` if `RelayInfo` is unconfigured) |
| `HTTP OPTIONS` | `204 No Content`, `Access-Control-Allow-Origin: *`, `Access-Control-Allow-Headers: *`, `Access-Control-Allow-Methods: GET, OPTIONS` |
| Other HTTP / malformed / oversized headers | `426 Upgrade Required` for non-upgrade/non-NIP-11 requests; malformed or oversized HTTP/1.1 requests rejected natively by `hyper` (`400 Bad Request` / `431 Request Header Fields Too Large`) |
| `["EVENT", event]` | Reject kind `22242` -> `OK false "invalid: ..."`; verify ID+sig (`fava-event-model::rules`) -> `on_write` policy -> under `RelayServer.admission` mutex: check existing ID (`EventCache::query` by `id` for regular events; `state.latest.id == event.id` for replaceable) + `is_deleted` + `latest` -> `check_lifecycle_gate` (`OK false "error:..."` on read `Err`) -> `fava_event_store::resolve_deletions` -> `EventCache::write` (hard-deleting `replaces` and `deletes`, skipping ephemeral/superseded/duplicate) -> `OK` -> `FilterIndex` live fan-out |
| `["REQ", sub_id, f1, ...]` | Validate filters -> `on_req` policy (`CLOSED` on reject) -> replace any prior `sub_id` on this conn -> register in `FilterIndex` (`Backfilling`, `max_staged = 256`; overflow closes subscription with `CLOSED "error: backfill staging limit exceeded"`) -> query `EventCache::query` only for filters with `limit != Some(0)` (omitted per-filter `limit` defaults to `500`; skip storage when all filters have `limit == Some(0)`; `CLOSED "error: ..."` on read `Err`; filter via `can_read_event`) -> emit `EVENT`s + `EOSE` -> drain staged live events skipping backfilled IDs -> drop temporary dedup set -> `Live` |
| `["CLOSE", sub_id]` | Remove `(conn_id, slot)` from `FilterIndex` and connection map |
| `["AUTH", event]` | Verify ID+sig, kind `22242`, `challenge` tag, normalized `relay` tag URL, freshness window -> on pass add `event.pubkey` to `authenticated_pubkeys` and send `OK true ""`; on fail send `OK false "invalid: ..."`; NEVER store or broadcast |
| Malformed JSON / unknown command / invalid filter | Send `["NOTICE", ...]` (or `["CLOSED", sub_id, "invalid: ..."]` for bad `REQ` filters); keep connection alive |
| Slow peer (outbound channel full) | Do not block ingestion or other peers; disconnect slow peer cleanly and unregister its subscriptions |
