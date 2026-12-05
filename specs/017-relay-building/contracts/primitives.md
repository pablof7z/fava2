# Contract: Shared Core Primitives (`fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-events`, `fava-observations`, `fava-relay`, `fava`)

**Feature**: `017-relay-building` | **Date**: 2026-12-03 (updated 2026-12-05)

Defines the unified public Rust interfaces across existing core crates so clients and relays share one authoritative wire codec, one filter index, one event-rule engine, and one storage layer (`fava-event-store`). Field constraints are canonical in [data-model.md](../data-model.md).

---

## 1. `fava-primitives`

### 1.1 `FilterSnapshot` Deserialization (`crates/fava-primitives/src/filter.rs`)

```rust
impl<'de> serde::Deserialize<'de> for FilterSnapshot { /* ... */ }
```

Enforces all wire deserialization rules in [data-model.md](../data-model.md) §1.1: ignores unknown non-`#` keys (matching `Event::Deserialize`; supporting unknown/custom filter fields can be revisited later), preserves empty arrays and `limit: 0`, and rejects duplicate keys, malformed `#` keys, `null` optional values, and negative integers.

### 1.2 Bidirectional Wire Codec (`crates/fava-primitives/src/wire.rs`)

Preserves existing `crates/fava-relay/src/wire.rs` shapes (unboxed `Event`, `Ok.event_id`), breaking only `RelayMessage::Ok.message` (`Option<String>` -> `String`):

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    Event(Event),
    Req { subscription_id: String, filters: Vec<FilterSnapshot> },
    Close { subscription_id: String },
    Auth(Event),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayMessage {
    Event { subscription_id: String, event: Event },
    Eose { subscription_id: String },
    Closed { subscription_id: String, message: String },
    Ok { event_id: EventId, accepted: bool, message: String },
    Notice { message: String },
    Auth { challenge: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    MalformedJson(String),
    NotAnArray,
    EmptyFrame,
    InvalidMessageType,
    UnknownMessageType(String),
    MissingField { message_type: &'static str, index: usize },
    InvalidField { message_type: &'static str, index: usize, detail: String },
    EmptySubscriptionId,
    EmptyFilters,
    Serialize(String),
}

pub fn encode_client_message(message: &ClientMessage) -> Result<String, WireError>;
pub fn decode_client_message(raw: &str) -> Result<ClientMessage, WireError>;
pub fn encode_relay_message(message: &RelayMessage) -> Result<String, WireError>;
pub fn decode_relay_message(raw: &str) -> Result<Option<RelayMessage>, WireError>;
```

- `fava-relay` re-exports `ClientMessage`, `RelayMessage`, `WireError` from `fava_primitives::wire` and delegates `encode`/`decode` directly to `encode_client_message`/`decode_relay_message`.

### 1.3 Inverted Filter Index (`crates/fava-primitives/src/filter_index.rs`)

```rust
#[derive(Debug, Clone)]
pub struct FilterIndex<K: Ord + Clone> { /* ... */ }

impl<K: Ord + Clone> FilterIndex<K> {
    pub fn new() -> Self;
    pub fn insert(&mut self, key: K, filters: Vec<FilterSnapshot>);
    pub fn remove(&mut self, key: &K) -> bool;
    pub fn is_empty(&self) -> bool;
    pub fn len(&self) -> usize;
    /// Deduplicated matching keys (used by `fava-relay-server`).
    pub fn matching(&self, prepared: &PreparedEvent<'_>) -> Vec<K>;
    /// Slot-preserving matches with optional key skip predicate (used by `fava-observations::Routing`
    /// to skip already-held views and preserve matched filter slot indices).
    pub fn matching_slots(
        &self,
        prepared: &PreparedEvent<'_>,
        skip: impl Fn(&K) -> bool,
    ) -> BTreeMap<K, Vec<usize>>;
}
```

- Maps `filter.matches_nothing()` to `Anchor::Empty` (incorporating `specs/009`).

---

## 2. `fava-event-model`

### 2.1 Single-Owner Event Lifecycle Rules (`crates/fava-event-model/src/rules.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyTrust {
    /// Always run full event ID and BIP-340 signature verification.
    Untrusted,
    /// Caller explicitly vouches for a local/unsigned app draft.
    TrustedLocal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionOutcome {
    Stored,
    Duplicate,
    Ephemeral,
    Superseded,
    Invalid(VerifyError),
    Deleted,
    Expired,
    Rejected(String),
    StorageError(String),
}

impl AdmissionOutcome {
    pub fn ok_reply(&self) -> (bool, String);
    pub fn is_accepted(&self) -> bool;
}

pub fn verify_event(event: &Event, trust: VerifyTrust) -> Result<(), VerifyError>;
pub fn deletion_targets(event: &Event) -> Vec<DeletionTarget>;
pub fn supersedes(incoming: &Event, existing: EventRank) -> bool;

/// Evaluates expiry, deletion markers, existing duplicate ID (regular or same-ID replaceable),
/// and replaceable/addressable superseding in one authoritative pass.
pub fn check_lifecycle_gate(
    event: &Event,
    now: Timestamp,
    exists: bool,
    id_deleted: bool,
    coordinate_state: Option<&CoordinateState>,
) -> Result<(), AdmissionOutcome>;
```

- `deletion_targets` incorporates `specs/010`'s replaceable `a`-tag identifier normalization, regular/ephemeral `a`-tag filtering, and deduplication.

---

## 3. `fava-event-store`, `fava-event-store-sqlite`, and `fava-event-store-memory`

### 3.1 `CacheError`, Fallible Reads, `flush()`, Shared `resolve_deletions`, and Deleted Version Machinery (`crates/fava-event-store/src/lib.rs`)

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheError(pub String);

impl std::fmt::Display for CacheError { /* ... */ }
impl std::error::Error for CacheError {}

pub trait StoreBackend: Send + Sync + 'static {
    type Error: std::error::Error + Send + Sync + 'static;

    /// Hard-deletes `change.deletes` AND `change.replaces`.
    fn write(&self, change: &EventChange) -> Result<(), Self::Error>;
    /// `restored` parameter removed; hard-deletes `stopped.id`, clears coordinate if current, unmarks deletions.
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error>;
    /// Excludes expired events before applying `limit`.
    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error>;
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error>;
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error>;
    fn count(&self) -> Result<u64, Self::Error>;
}

pub trait EventCache: Send + Sync + 'static {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError>;
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError>;
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError>;
    fn count(&self) -> Result<u64, CacheError>;

    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>);
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl>;
    fn write(&self, change: &EventChange);
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]);
    /// Blocks until all previously enqueued background writes have completed.
    fn flush(&self);
}

/// Resolves NIP-09 `Id` (author-verified) and `Coordinate` (current version `<= before`) targets
/// against `EventCache`. Shared by `fava-events` and `fava-relay-server`.
pub fn resolve_deletions(
    cache: &dyn EventCache,
    targets: &[DeletionTarget],
) -> Result<Vec<EventId>, CacheError>;
```

- **Removed**: `EventCache::versions` and `restored: Option<&EventWithRelays>` on `StoreBackend::stop` / `EventCache::stop`.
- **`EventStore` internal updates**: `Write::record_ids()` chains `change.replaces`; `EventStore::write` early-return guard checks `change.replaces.is_empty()`; `EventStore::query` removes replaced-row post-filtering while retaining `deleted_before` cutoff checks.
- **`fava-event-store-sqlite`**:
  - Adds nullable `events.expires_at` (`BLOB`, 8-byte big-endian `u64` via `values::timestamp`) and filters `AND (expires_at IS NULL OR expires_at >= ?)` in `records::query` before `LIMIT`.
  - Hard-deletes all IDs in `change.replaces` alongside `change.deletes`.
- **`fava-event-store-memory`**:
  - Adds `MemoryStoreBackend::unbounded()` using `LruCache::unbounded()`.
  - Hard-deletes all IDs in `change.replaces` alongside `change.deletes`; filters expired records before `truncate(limit)`.

---

## 4. `fava-events`, `fava-observations`, `fava`, and Client Callers

- **`fava-events`**:
  - `FavaEvents::accept(&self, record: EventWithRelays)` and `FavaEvents::event_callback()` ALWAYS verify (`VerifyTrust::Untrusted`) even when `record.relays.is_empty()`.
  - `FavaEvents::accept_local(&self, record: EventWithRelays)` and `FavaEvents::local_event_callback(&self) -> EventCallback` opt into `VerifyTrust::TrustedLocal`; `FavaBuilder::build` wires `publications.on_event(events.local_event_callback())` (leaving `EventInput` untouched; `fava.publish(seen)` remains safe).
  - Delegates rules to `fava_event_model::rules` and deletion lookup to `fava_event_store::resolve_deletions`; never stores `superseded` events.
  - Error policy on `Err(CacheError)`: `Worker::accept` drops the event and returns `None` without writing/emitting; `Worker::stop` aborts safely; `Worker::intended` skips emitting.
  - Private `Worker.displaced: HashMap<Coordinate, EventWithRelays>` (~25 lines) restores confirmed V1 on same-session `stop_publication(V2)` and drops V1 immediately when any relay confirms V2.
  - `FavaEvents::query(...) -> Result<Vec<EventWithRelays>, CacheError>`.
- **`fava-observations`**:
  - `FavaObservations::query(...) -> Result<Vec<Arc<Event>>, CacheError>`.
  - `FavaObservations::observe(...) -> Observation` remains **infallible** (on cache read error during backfill/refilter, degrades gracefully to empty backfill).
- **`fava` & domain callers**:
  - Re-export `CacheError` from `fava` (`pub use fava_event_store::CacheError`).
  - `QueryBuilder::get(self) -> Result<Vec<Arc<Event>>, CacheError>`.
  - `AcceptUserRelays::decide` (`crates/fava/src/auth.rs`) maps `Err(CacheError)` to `None` (fall-through).
  - `fava-blossom::resolve_author_servers` (`crates/fava-blossom/src/server_list.rs`) falls through to the live relay subscription on `Err(CacheError)`.
  - `Fava::subscribe` / `SubscribeBuilder::start` / `LiveQuery::start` / `LatestQuery::start` / `Feed::new` and all Swift/UniFFI bindings remain **infallible** (zero Swift impact).
