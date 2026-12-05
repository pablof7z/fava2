# Data Model: Composable Relay Building

**Feature**: `017-relay-building` | **Date**: 2026-12-03 (updated 2026-12-05) | **Spec**: [spec.md](spec.md)

Canonical definitions of entities, constrained fields, validation rules, relationships, and state transitions across `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-events`, and `fava-relay-server`.

---

## 1. Shared Primitive & Rule Entities

### 1.1 `FilterSnapshot` (`fava-primitives`)
- **Fields**: `ids: Option<BTreeSet<EventId>>`, `authors: Option<BTreeSet<PublicKey>>`, `kinds: Option<BTreeSet<u16>>`, `since: Option<Timestamp>`, `until: Option<Timestamp>`, `limit: Option<usize>`, `generic_tags: BTreeMap<SingleLetterTag, BTreeSet<String>>`.
- **Wire Deserialization Validation Rules**:
  - Reject duplicate JSON object keys.
  - Keys starting with `'#'` MUST have exactly one ASCII letter (`a..=z` or `A..=Z`) and map to a JSON array of strings.
  - Ignore unknown non-`#` keys (such as `"search"` or custom extension fields), matching `Event::Deserialize`; supporting unknown/custom filter fields in `FilterSnapshot` can be revisited later.
  - Reject `null` optional values and negative integers.
  - Preserve empty arrays (`[]`) as `Some(BTreeSet::new())` (`matches_nothing() == true`) and `limit: 0` as `Some(0)`.

### 1.2 Wire Protocol Messages (`fava-primitives::wire`)
- **`ClientMessage`** (bidirectional encode + decode; preserves unboxed `Event` from `fava-relay`):
  - `Event(Event)` — `["EVENT", <event>]`
  - `Req { subscription_id: String, filters: Vec<FilterSnapshot> }` — requires non-empty `subscription_id` and `filters.len() >= 1`
  - `Close { subscription_id: String }` — `["CLOSE", <sub_id>]`
  - `Auth(Event)` — `["AUTH", <event>]`
- **`RelayMessage`** (bidirectional encode + decode; preserves existing field names):
  - `Event { subscription_id: String, event: Event }`
  - `Eose { subscription_id: String }`
  - `Closed { subscription_id: String, message: String }`
  - `Ok { event_id: EventId, accepted: bool, message: String }` *(clean break on `message` only: `Option<String>` -> `String`)*
  - `Notice { message: String }`
  - `Auth { challenge: String }`

### 1.3 `FilterIndex<K>` (`fava-primitives::filter_index`)
- Inverted index over `ids`, `authors`, smallest single-letter `tags`, `kinds`, and `broad`.
- Selectivity order: `filter.matches_nothing()` -> `Empty` (not indexed; incorporates `specs/009` fix) -> `Ids` -> `Authors` -> smallest `Tag` -> `Kinds` -> `Broad`.
- Uses `PreparedEvent` once per incoming event and supports both deduplicated key lookup (`matching`) and slot-preserving lookup (`matching_slots` for `fava-observations::Routing`).

### 1.4 Event Lifecycle Rules & `AdmissionOutcome` (`fava-event-model::rules`)
- **`VerifyTrust`**: `Untrusted` (default — always runs `Event::verify()`) vs. `TrustedLocal` (explicit opt-in for local client drafts).
- **`AdmissionOutcome`**:
  - `Stored` -> `OK true ""`
  - `Duplicate` -> `OK true "duplicate: already have this event"` (covers both existing regular event ID and same-ID re-submission of current replaceable/addressable event)
  - `Ephemeral` -> `OK true ""` (not persisted, broadcast live)
  - `Superseded` -> `OK false "invalid: event superseded by newer version"` (not persisted)
  - `Invalid(VerifyError)` -> `OK false "invalid: <reason>"`
  - `Deleted` -> `OK false "blocked: event was deleted"`
  - `Expired` -> `OK false "invalid: event expired"`
  - `Rejected(String)` -> `OK false "<reason>"`
  - `StorageError(String)` -> `OK false "error: <reason>"`
- **NIP-09 `deletion_targets` (`specs/010` aligned)**:
  - Kind `5` `e` tags -> `DeletionTarget::Id { id, author: event.pubkey }`.
  - Kind `5` `a` tags (`coord.public_key == event.pubkey`): replaceable kinds normalize `identifier` to `""`; addressable kinds keep `identifier`; regular/ephemeral kinds are ignored. Deduplicated.

---

## 2. Shared Storage & Client Rollback Entities (`fava-event-store`, `fava-events`)

### 2.1 `EventCache` & `CacheError` (`fava-event-store`)
- **Shared Storage Contract** (used identically by `fava-events` and `fava-relay-server`):
  - `EventCache.query`, `EventCache.latest`, `EventCache.is_deleted`, `EventCache.count` return `Result<_, CacheError>` (wrapping backend error details cleanly).
  - `EventCache.write(&self, change: &EventChange)` remains fast/fire-and-forget via `Pending` + background writer (read-your-writes visible immediately); `Write::record_ids()` and `EventStore::write`'s early-return check include `change.replaces`.
  - `EventCache.flush(&self)` blocks until all previously submitted background writes have completed (used on graceful relay shutdown).
  - `EventCache::versions` is **deleted**.
  - `EventCache.stop` and `StoreBackend.stop` drop the `restored` parameter (`stop(&self, stopped: &Event, unmark: &[DeletionTarget])`).
  - Shared helper `resolve_deletions(cache: &dyn EventCache, targets: &[DeletionTarget]) -> Result<Vec<EventId>, CacheError>` resolves NIP-09 `Id` (author-checked) and `Coordinate` (current version `<= before`) targets in one place for both `fava-events` and `fava-relay-server`.
- **Hard-Deleted Replacements**:
  - `Pending::insert`, `SqliteStoreBackend::write`, and `MemoryStoreBackend::write` hard-delete every ID in `change.replaces` as well as `change.deletes`.
  - `EventStore::query` drops replaced-version post-filtering while retaining `deleted_before` cutoff checks.
- **Backend-Side Expiration Filtering**:
  - `fava-event-store-sqlite`: adds nullable `events.expires_at` (`BLOB`, 8-byte big-endian `u64` matching `values::timestamp`, populated from NIP-40 `expiration` tag on insert); `records::query` filters `AND (expires_at IS NULL OR expires_at >= ?)` before `ORDER BY ... LIMIT ?`.
  - `fava-event-store-memory`: skips expired `Entry::Record`s before `truncate(limit)`; adds `MemoryStoreBackend::unbounded()` backed by `LruCache::unbounded()`.

### 2.2 In-Memory Displaced Backup (`fava-events::Worker`)
- **Field**: `Worker.displaced: HashMap<Coordinate, EventWithRelays>` (private to `fava-events::Worker`; zero persistence or cross-crate types).
- **State Transitions**:
  - **Capture**: When unconfirmed local draft V2 (`relays.is_empty()`) replaces confirmed V1 (`!relays.is_empty()`) and `coordinate` is not already in `displaced`, stash `(coordinate -> V1)` before `cache.write` hard-deletes V1.
  - **Drop**: On any `!superseded && !record.relays.is_empty()` arrival for `coordinate` (confirming V2 via `OK`/`REQ` echo or superseding with confirmed V3), `displaced.remove(&coordinate)`.
  - **Restore**: On `Worker::stop(V2.id)` when V2 is current and unconfirmed, `cache.stop(&v2, &unmark)` removes V2 and clears `coordinates.latest`; pop `displaced.remove(&coordinate)` (skipping if expired/deleted), re-insert V1 via `cache.write`, and emit one `EventChange { event: Some(V1), deletes: vec![V2.id], .. }`.
  - **Error Handling**: On `Err(CacheError)`, `Worker::accept` drops the event and returns `None`; `Worker::stop` aborts without deleting or emitting; `Worker::intended` skips emitting.
  - **Process restart**: Map starts empty; stopping V2 after restart clears the coordinate cleanly and lets the next relay fetch restore V1.

---

## 3. Relay Server Entities (`fava-relay-server`)

### 3.1 `RelayServer` & `RelayHandle`
- **`RelayServer` fields**:
  - `RelayServer.store: Arc<dyn EventCache>` — shared `fava-event-store` instance
  - `RelayServer.admission: Arc<tokio::sync::Mutex<()>>` — serialized admission gate keeping `EventCache` check-then-write atomic across concurrent peers
  - `RelayServer.policy: Arc<dyn RelayPolicy>` — caller-supplied policy (defaults to allow-all)
  - `RelayServer.info: Option<RelayInfo>` — optional NIP-11 metadata
  - `RelayServer.auth: Option<AuthConfig>` — optional NIP-42 config
  - `RelayServer.hub: Arc<tokio::sync::RwLock<SubscriptionHub>>` — wraps `FilterIndex<(ConnectionId, SubscriptionSlot)>`
  - `RelayServer.peer_queue_capacity: usize` — bounded per-peer outbound channel capacity (default `256`)
  - `RelayServer.max_message_size: usize` — max WebSocket frame size (default `512 KiB`)
  - `RelayServer.shutdown: CancellationToken` — graceful shutdown signal
- **`RelayHandle` fields / accessors**:
  - `RelayHandle.local_addr: SocketAddr`
  - `RelayHandle.url: RelayUrl`
  - `RelayHandle.shutdown()` — triggers `CancellationToken`, awaits active session teardown, and calls `store.flush()`

### 3.2 `PeerConnection` & `ConnectionContext`
- **`PeerConnection` fields**:
  - `PeerConnection.id: ConnectionId` (`u64`)
  - `PeerConnection.peer_addr: SocketAddr`
  - `PeerConnection.outbound: mpsc::Sender<RelayMessage>` (bounded by `RelayServer.peer_queue_capacity`)
  - `PeerConnection.challenge: Option<String>` (32-byte random hex when `RelayServer.auth` is `Some`)
  - `PeerConnection.authenticated_pubkeys: Arc<RwLock<BTreeSet<PublicKey>>>`
  - `PeerConnection.subscriptions: HashMap<String, SubscriptionSlot>`
- **`ConnectionContext` fields** (snapshot passed to `RelayPolicy`):
  - `ConnectionContext.id: ConnectionId`
  - `ConnectionContext.peer_addr: SocketAddr`
  - `ConnectionContext.challenge: Option<String>`
  - `ConnectionContext.authenticated_pubkeys: BTreeSet<PublicKey>`
- **Lifecycle** (WebSocket `Upgrade` checked before NIP-11 `Accept`):
  ```text
  Connected (TCP accepted)
    ├── HTTP GET Upgrade: websocket ──> RFC 6455 Handshake
    │     └── Active Session (send AUTH challenge if RelayServer.auth is Some)
    │           ├── Client EVENT ──> Verify -> Policy -> Rules -> EventCache::write -> OK + Live Fan-out
    │           ├── Client REQ   ──> Policy -> Register Live -> EventCache::query -> EOSE -> Drain Staged -> Live Stream
    │           ├── Client CLOSE ──> Unregister SubscriptionSlot
    │           ├── Client AUTH  ──> Verify NIP-42 -> Record pubkey -> OK (never store/broadcast)
    │           └── Disconnect / Outbound Full (slow peer) / Shutdown
    │                 └── Unregister all SubscriptionSlots -> Close Socket -> Dropped
    ├── HTTP GET Accept: application/nostr+json ──> Write NIP-11 200/404 ──> Closed
    ├── HTTP OPTIONS ──> Write 204 CORS ──> Closed
    └── Other HTTP ──> Write 426/400 ──> Closed
  ```

### 3.3 `RelaySubscription` (inside `SubscriptionHub`)
- **Fields**:
  - `RelaySubscription.key: (ConnectionId, SubscriptionSlot)`
  - `RelaySubscription.subscription_id: String` (client's `sub_id`)
  - `RelaySubscription.filters: Vec<FilterSnapshot>`
  - `RelaySubscription.phase: SubscriptionPhase`
    - `Backfilling { staged: VecDeque<Arc<Event>>, max_staged: usize }` (`max_staged` defaults to `256`; overflow closes subscription with `CLOSED "error: backfill staging limit exceeded"` rather than dropping events)
    - `Live`
- **Transitions**: Register `(conn_id, slot)` in `FilterIndex` (`Backfilling`) before backfill -> query `EventCache::query` for filters where `limit != Some(0)` (omitted limits default to `EventStore::DEFAULT_QUERY_LIMIT = 500`; skip storage altogether when all filters have `limit == Some(0)`; return `CLOSED "error: ..."` on `Err`) -> emit visible historical `EVENT`s + `EOSE` -> drain staged events skipping IDs in temporary `HashSet<EventId>` -> **drop temporary `HashSet<EventId>`** -> `Live` (zero per-event ID retention for regular or ephemeral events) -> `Closed` / `Replaced` / `Disconnected`.

### 3.4 `RelayInfo` (NIP-11) & `AuthConfig` (NIP-42)
- **`RelayInfo` fields**: `RelayInfo.name: Option<String>`, `RelayInfo.description: Option<String>`, `RelayInfo.pubkey: Option<PublicKey>`, `RelayInfo.contact: Option<String>`, `RelayInfo.supported_nips: Vec<u16>` (manual `Default` = `vec![1, 9, 11, 40]`; `RelayServerBuilder::build()` populates defaults if empty and ensures `42` is included when `AuthConfig` is configured), `RelayInfo.software: Option<String>`, `RelayInfo.version: Option<String>`, `RelayInfo.limitation: Option<serde_json::Value>`, `RelayInfo.extra: serde_json::Map<String, serde_json::Value>`.
- **`AuthConfig` fields**: `AuthConfig.relay_url: Option<RelayUrl>` (defaults to `ws://<bound_local_addr>`), `AuthConfig.freshness_window: Duration` (default `600s`). When `AuthConfig` is configured, a unique challenge is always sent on connect.
